use crate::engine::{
    configure_command, find_binary, validate_browser_cookie_source, validate_http_url,
    validate_proxy_url,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tokio::process::Command;
use tokio::sync::Mutex;

const CACHE_TTL: Duration = Duration::from_secs(600);
const CACHE_MAX: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormatItem {
    pub format_id: String,
    pub label: String,
    pub ext: String,
    pub height: u32,
    pub fps: f64,
    pub vcodec: String,
    pub acodec: String,
    pub filesize_bytes: u64,
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeEntry {
    pub url: String,
    pub title: String,
    pub uploader: String,
    pub thumbnail: Option<String>,
    pub duration_seconds: u64,
    pub formats: Vec<MediaFormatItem>,
    pub media_type: String,
    pub image_urls: Vec<String>,
}

fn cache() -> &'static Mutex<HashMap<String, (Instant, Vec<ProbeEntry>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Vec<ProbeEntry>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub async fn clear_cache() {
    cache().lock().await.clear();
}

pub async fn probe_input(
    app: &AppHandle,
    query_or_url: &str,
    proxy_url: &str,
    browser_cookies: &str,
    force_refresh: bool,
) -> Result<Vec<ProbeEntry>, String> {
    let trimmed = query_or_url.trim();
    if trimmed.is_empty() {
        return Err("Enter a media URL or search keywords".to_string());
    }
    validate_proxy_url(proxy_url)?;

    let is_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    if is_url {
        validate_http_url(trimmed)?;
    }
    let target = if is_url {
        trimmed.to_string()
    } else {
        format!("ytsearch12:{trimmed}")
    };

    if !force_refresh {
        let mut guard = cache().lock().await;
        if let Some((at, entries)) = guard.get(&target) {
            if at.elapsed() < CACHE_TTL {
                return Ok(entries.clone());
            }
            guard.remove(&target);
        }
    }

    let ytdlp = find_binary(app, "yt-dlp").ok_or_else(|| {
        "yt-dlp binary is not installed yet. Click Install Engine in Settings.".to_string()
    })?;

    let mut cmd = Command::new(ytdlp);
    configure_command(&mut cmd);
    cmd.args([
        "--no-warnings",
        "--skip-download",
        "--dump-single-json",
        "--flat-playlist",
        "--no-check-formats",
        "--ignore-errors",
        "--compat-options",
        "manifest-filesize-approx",
        "--socket-timeout",
        "8",
        "-R",
        "2",
    ]);

    let is_collection = is_url
        && (trimmed.contains("list=")
            || trimmed.contains("/playlist")
            || trimmed.contains("/channel/")
            || trimmed.contains("/@"));
    if is_url && !is_collection {
        cmd.arg("--no-playlist");
    }

    if !proxy_url.trim().is_empty() {
        cmd.args(["--proxy", proxy_url.trim()]);
    }
    if let Some(browser) = validate_browser_cookie_source(browser_cookies) {
        cmd.args(["--cookies-from-browser", browser]);
    }
    cmd.args(["--", &target]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to start yt-dlp: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if is_url && crate::instagram::is_image_only_error(trimmed, &err) {
            let ig_results =
                crate::instagram::probe_instagram(app, trimmed, proxy_url, browser_cookies).await?;
            let mut guard = cache().lock().await;
            if guard.len() >= CACHE_MAX {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, (t, _))| *t)
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest_key);
                }
            }
            guard.insert(target, (Instant::now(), ig_results.clone()));
            return Ok(ig_results);
        }
        return Err(if err.is_empty() {
            "Could not extract media metadata".to_string()
        } else {
            err
        });
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let root: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid metadata response: {e}"))?;

    let results = parse_root(trimmed, &root);
    if results.is_empty() {
        return Err("No downloadable media found for this input".to_string());
    }

    let mut guard = cache().lock().await;
    if guard.len() >= CACHE_MAX {
        if let Some(oldest_key) = guard
            .iter()
            .min_by_key(|(_, (t, _))| *t)
            .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        }
    }
    guard.insert(target, (Instant::now(), results.clone()));
    Ok(results)
}

fn parse_root(fallback_url: &str, root: &serde_json::Value) -> Vec<ProbeEntry> {
    if let Some(entries) = root.get("entries").and_then(|v| v.as_array()) {
        return entries
            .iter()
            .filter_map(|item| parse_single(fallback_url, item))
            .collect();
    }
    parse_single(fallback_url, root).into_iter().collect()
}

fn parse_single(fallback_url: &str, obj: &serde_json::Value) -> Option<ProbeEntry> {
    let url = obj
        .get("webpage_url")
        .or_else(|| obj.get("url"))
        .and_then(|v| v.as_str())
        .map(|s| {
            if s.starts_with("http") {
                s.to_string()
            } else {
                format!("https://www.youtube.com/watch?v={s}")
            }
        })
        .unwrap_or_else(|| fallback_url.to_string());

    let title = obj
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled")
        .trim()
        .to_string();

    if matches!(
        title.as_str(),
        "[Private video]" | "[Deleted video]" | "[Unavailable video]"
    ) {
        return None;
    }

    let uploader = obj
        .get("uploader")
        .or_else(|| obj.get("channel"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let thumbnail = obj
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            obj.get("thumbnails")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.last())
                .and_then(|t| t.get("url"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        });

    let duration_seconds = obj
        .get("duration")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0) as u64;

    let mut formats = Vec::new();
    if let Some(arr) = obj.get("formats").and_then(|v| v.as_array()) {
        for f in arr {
            let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");
            let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none");
            let has_video = vcodec != "none" && !vcodec.is_empty();
            let has_audio = acodec != "none" && !acodec.is_empty();
            if !has_video && !has_audio {
                continue;
            }
            let format_id = f
                .get("format_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if format_id.is_empty() {
                continue;
            }
            let ext = f
                .get("ext")
                .and_then(|v| v.as_str())
                .unwrap_or("mp4")
                .to_string();
            let height = f.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let fps = f.get("fps").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let filesize_bytes = f
                .get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);

            let label = if has_video {
                format!(
                    "{}p · {} {}",
                    height,
                    ext.to_uppercase(),
                    vcodec.split('.').next().unwrap_or("")
                )
            } else {
                let abr = f.get("abr").and_then(|v| v.as_f64()).unwrap_or(0.0);
                format!("Audio · {} · {:.0} kbps", ext.to_uppercase(), abr)
            };

            formats.push(MediaFormatItem {
                format_id,
                label,
                ext,
                height,
                fps,
                vcodec: vcodec.to_string(),
                acodec: acodec.to_string(),
                filesize_bytes,
                has_video,
                has_audio,
            });
        }
    }

    formats.sort_by(|a, b| {
        b.has_video
            .cmp(&a.has_video)
            .then_with(|| b.height.cmp(&a.height))
            .then_with(|| b.filesize_bytes.cmp(&a.filesize_bytes))
    });

    Some(ProbeEntry {
        url,
        title,
        uploader,
        thumbnail,
        duration_seconds,
        formats,
        media_type: "video".to_string(),
        image_urls: Vec::new(),
    })
}
