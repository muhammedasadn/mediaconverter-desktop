use crate::engine::{
    configure_command, find_binary, validate_browser_cookie_source, validate_http_url,
    validate_proxy_url,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub id: String,
    pub url: String,
    pub output_dir: String,
    pub format_id: String,
    pub audio_only: bool,
    pub audio_format: String,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub sponsor_block: bool,
    pub trim_range: String,
    pub proxy_url: String,
    pub browser_cookies: String,
    #[serde(default)]
    pub image_urls: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub id: String,
    pub percent: f64,
    pub speed: String,
    pub eta: String,
    pub status: String,
    pub file_path: Option<String>,
    pub error: Option<String>,
}

fn active_pids() -> &'static Mutex<HashMap<String, u32>> {
    static PIDS: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();
    PIDS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub async fn cancel_download(id: &str) -> Result<bool, String> {
    let pid = active_pids().lock().await.remove(id);
    if let Some(pid) = pid {
        kill_pid(pid).await;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(target_os = "windows")]
async fn kill_pid(pid: u32) {
    let mut cmd = Command::new("taskkill");
    configure_command(&mut cmd);
    let _ = cmd
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

#[cfg(not(target_os = "windows"))]
async fn kill_pid(pid: u32) {
    let _ = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

pub async fn start_download(app: AppHandle, req: DownloadRequest) -> Result<(), String> {
    validate_http_url(&req.url)?;
    validate_proxy_url(&req.proxy_url)?;

    if !req.image_urls.is_empty() {
        return crate::instagram::download_images(app, &req).await;
    }

    let ytdlp = find_binary(&app, "yt-dlp")
        .ok_or_else(|| "yt-dlp binary is missing. Install engine in Settings.".to_string())?;
    let ffmpeg = find_binary(&app, "ffmpeg");

    let out_dir = PathBuf::from(req.output_dir.trim());
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Cannot access output directory: {e}"))?;

    let mut cmd = Command::new(ytdlp);
    configure_command(&mut cmd);

    cmd.args([
        "--newline",
        "--progress",
        "--no-playlist",
        "--no-warnings",
        "--restrict-filenames",
        "--concurrent-fragments",
        "8",
        "--retries",
        "5",
        "--fragment-retries",
        "5",
        "--buffer-size",
        "16K",
        "--socket-timeout",
        "15",
        "--no-mtime",
        "--print",
        "after_move:filepath",
        "-o",
        "%(title).120s.%(ext)s",
    ]);
    cmd.arg("-P").arg(&out_dir);

    let has_ffmpeg = ffmpeg.is_some();
    if let Some(ff) = ffmpeg.as_deref() {
        let dir = ff.parent().unwrap_or(ff);
        cmd.arg("--ffmpeg-location").arg(dir);
    }

    if req.audio_only {
        let fmt = match req.audio_format.trim().to_ascii_lowercase().as_str() {
            "mp3" | "m4a" | "opus" | "flac" | "wav" => req.audio_format.trim().to_ascii_lowercase(),
            _ => "mp3".to_string(),
        };
        if has_ffmpeg {
            cmd.args(["-x", "--audio-format", &fmt, "--audio-quality", "0"]);
        } else if fmt == "m4a" {
            cmd.args(["-f", "ba[ext=m4a]/ba/b"]);
        } else {
            return Err("FFmpeg is required for audio transcoding. Click Install FFmpeg in Settings or Sidebar.".to_string());
        }
    } else if !req.format_id.trim().is_empty() && req.format_id != "best" {
        if has_ffmpeg {
            let selector = format!("{}+bestaudio/best", req.format_id.trim());
            cmd.args(["-f", &selector, "--merge-output-format", "mp4"]);
        } else {
            // Without FFmpeg, fall back cleanly to pre-muxed video+audio instead of crashing in postprocessing.
            let selector = format!("{}[acodec!=none]/b[ext=mp4]/b", req.format_id.trim());
            cmd.args(["-f", &selector]);
        }
    } else if has_ffmpeg {
        cmd.args(["-f", "bv*+ba/b", "--merge-output-format", "mp4"]);
    } else {
        cmd.args(["-f", "b[ext=mp4]/b"]);
    }

    if has_ffmpeg && req.embed_metadata {
        cmd.arg("--embed-metadata");
    }
    if has_ffmpeg && req.embed_thumbnail && !matches!(req.audio_format.as_str(), "wav" | "opus") {
        cmd.arg("--embed-thumbnail");
    }
    if has_ffmpeg && req.sponsor_block {
        cmd.args(["--sponsorblock-remove", "sponsor,selfpromo"]);
    }
    if !req.trim_range.trim().is_empty() {
        if !has_ffmpeg {
            return Err("FFmpeg is required for trimming downloads. Click Install FFmpeg first.".to_string());
        }
        cmd.args(["--download-sections", req.trim_range.trim()]);
    }
    if !req.proxy_url.trim().is_empty() {
        cmd.args(["--proxy", req.proxy_url.trim()]);
    }
    if let Some(browser) = validate_browser_cookie_source(&req.browser_cookies) {
        cmd.args(["--cookies-from-browser", browser]);
    }

    cmd.args(["--", &req.url]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn yt-dlp: {e}"))?;

    if let Some(pid) = child.id() {
        active_pids().lock().await.insert(req.id.clone(), pid);
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let id_clone = req.id.clone();
    let app_clone = app.clone();
    let out_task = tokio::spawn(async move {
        let mut saved_path: Option<String> = None;
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out).lines();
            let mut last_emit = Instant::now() - Duration::from_secs(1);
            while let Ok(Some(line)) = reader.next_line().await {
                if let Some((pct, speed, eta)) = parse_progress(&line) {
                    if last_emit.elapsed() >= Duration::from_millis(150) || pct >= 99.5 {
                        last_emit = Instant::now();
                        let _ = app_clone.emit(
                            "download-progress",
                            DownloadProgressEvent {
                                id: id_clone.clone(),
                                percent: pct,
                                speed,
                                eta,
                                status: "downloading".to_string(),
                                file_path: None,
                                error: None,
                            },
                        );
                    }
                } else if line.contains("[Merger]") || line.contains("[ExtractAudio]") {
                    let _ = app_clone.emit(
                        "download-progress",
                        DownloadProgressEvent {
                            id: id_clone.clone(),
                            percent: 98.0,
                            speed: String::new(),
                            eta: String::new(),
                            status: "processing".to_string(),
                            file_path: None,
                            error: None,
                        },
                    );
                } else if !line.starts_with('[') && !line.trim().is_empty() {
                    saved_path = Some(line.trim().to_string());
                }
            }
        }
        saved_path
    });

    let err_task = tokio::spawn(async move {
        let mut last_err = String::new();
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if !line.trim().is_empty() {
                    last_err = line.trim().to_string();
                }
            }
        }
        last_err
    });

    let status = child.wait().await.map_err(|e| format!("Wait error: {e}"))?;
    active_pids().lock().await.remove(&req.id);

    let saved_path = out_task.await.unwrap_or(None);
    let err_line = err_task.await.unwrap_or_default();

    if status.success() {
        let _ = app.emit(
            "download-progress",
            DownloadProgressEvent {
                id: req.id,
                percent: 100.0,
                speed: String::new(),
                eta: String::new(),
                status: "completed".to_string(),
                file_path: saved_path,
                error: None,
            },
        );
        Ok(())
    } else {
        let msg = if err_line.is_empty() {
            "Download stopped or failed".to_string()
        } else {
            err_line
        };
        let _ = app.emit(
            "download-progress",
            DownloadProgressEvent {
                id: req.id,
                percent: 0.0,
                speed: String::new(),
                eta: String::new(),
                status: "failed".to_string(),
                file_path: None,
                error: Some(msg.clone()),
            },
        );
        Err(msg)
    }
}

fn parse_progress(line: &str) -> Option<(f64, String, String)> {
    if !line.contains("[download]") || !line.contains('%') {
        return None;
    }
    let pct_end = line.find('%')?;
    let pct_start = line[..pct_end].rfind(' ')? + 1;
    let pct = line[pct_start..pct_end].trim().parse::<f64>().ok()?;

    let speed = line
        .split(" at ")
        .nth(1)
        .and_then(|s| s.split(" ETA ").next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    let eta = line
        .split(" ETA ")
        .nth(1)
        .map(|s| s.split_whitespace().next().unwrap_or("").to_string())
        .unwrap_or_default();

    Some((pct.clamp(0.0, 100.0), speed, eta))
}

#[cfg(test)]
mod tests {
    use super::parse_progress;

    #[test]
    fn parses_ytdlp_progress_line() {
        let parsed = parse_progress("[download]  45.2% of   50.00MiB at    3.20MiB/s ETA 00:08");
        assert_eq!(
            parsed,
            Some((45.2, "3.20MiB/s".to_string(), "00:08".to_string()))
        );
    }

    #[test]
    fn ignores_non_progress_lines() {
        assert_eq!(parse_progress("[Merger] Merging formats into mp4"), None);
    }
}
