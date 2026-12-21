use crate::downloader::{DownloadProgressEvent, DownloadRequest};
use crate::engine::{
    configure_command, find_binary, shared_client, validate_browser_cookie_source,
    validate_proxy_url,
};
use crate::probe::ProbeEntry;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Semaphore;

const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
const MAX_CONCURRENT_IMAGES: usize = 4;
const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const IMAGE_ONLY_MARKERS: &[&str] = &[
    "there is no video in this post",
    "no video formats found",
    "no video could be found",
    "no media found",
    "unable to extract video",
    "no downloadable media",
];

fn extract_host_and_path(url: &str) -> Option<(String, String)> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_port
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let path = path_and_query
        .split(['?', '#'])
        .next()
        .unwrap_or("/")
        .to_string();
    Some((host, path))
}

pub fn extract_shortcode(url: &str) -> Option<String> {
    let (host, path) = extract_host_and_path(url)?;
    let valid_host = matches!(
        host.as_str(),
        "instagram.com" | "www.instagram.com" | "m.instagram.com" | "instagr.am" | "www.instagr.am"
    );
    if !valid_host {
        return None;
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let (kind, code) = if segs.len() >= 2 && matches!(segs[0], "p" | "reel" | "reels" | "tv") {
        (segs[0], segs[1])
    } else if segs.len() >= 3 && matches!(segs[1], "p" | "reel" | "reels" | "tv") {
        (segs[1], segs[2])
    } else {
        return None;
    };
    if kind.is_empty()
        || code.len() < 5
        || code.len() > 30
        || !code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some(code.to_string())
}

pub fn is_instagram_post_url(url: &str) -> bool {
    extract_shortcode(url).is_some()
}

pub fn is_image_only_error(url: &str, err: &str) -> bool {
    if !is_instagram_post_url(url) {
        return false;
    }
    let lower = err.to_ascii_lowercase();
    IMAGE_ONLY_MARKERS.iter().any(|m| lower.contains(m))
}

pub fn is_allowed_cdn_url(url: &str) -> bool {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return false;
    }
    let Some((host, _)) = extract_host_and_path(trimmed) else {
        return false;
    };
    matches!(
        host.as_str(),
        "cdninstagram.com" | "fbcdn.net" | "instagram.com" | "www.instagram.com"
    ) || host.ends_with(".cdninstagram.com")
        || host.ends_with(".fbcdn.net")
        || host.ends_with(".instagram.com")
}

fn unescape_html(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#x2F;", "/")
        .replace("&#x3D;", "=")
}

fn unescape_url(raw: &str) -> String {
    let json_fixed = raw
        .replace("\\/", "/")
        .replace("\\u0026", "&")
        .replace("\\u002F", "/")
        .replace("\\u003d", "=")
        .replace("\\u003D", "=");
    unescape_html(&json_fixed).trim().to_string()
}

fn push_unique(out: &mut Vec<String>, candidate: String) {
    if is_allowed_cdn_url(&candidate) && !out.iter().any(|u| u == &candidate) {
        out.push(candidate);
    }
}

fn extract_json_object_after<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let idx = html.find(marker)?;
    let rest = &html[idx + marker.len()..];
    let rel_start = rest.find('{')?;
    let bytes = rest.as_bytes();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    for (offset, &b) in bytes[rel_start..].iter().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if b == b'\\' && in_string {
            escape = true;
            continue;
        }
        if b == b'"' {
            in_string = !in_string;
            continue;
        }
        if !in_string {
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[rel_start..=rel_start + offset]);
                }
            }
        }
    }
    None
}

fn pick_largest_display_url(node: &serde_json::Value) -> Option<String> {
    if let Some(resources) = node.get("display_resources").and_then(|v| v.as_array()) {
        let best = resources
            .iter()
            .filter_map(|r| {
                let src = r.get("src").and_then(|v| v.as_str())?;
                let w = r.get("config_width").and_then(|v| v.as_u64()).unwrap_or(0);
                Some((w, unescape_url(src)))
            })
            .max_by_key(|(w, _)| *w)
            .map(|(_, url)| url);
        if best.is_some() {
            return best;
        }
    }
    node.get("display_url")
        .and_then(|v| v.as_str())
        .map(unescape_url)
}

fn extract_attr_value(tag: &str, attr: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let key = format!("{attr}=");
    let pos = lower.find(&key)?;
    let after = &tag[pos + key.len()..];
    let quote = after.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &after[1..];
    let end = inner.find(quote)?;
    Some(inner[..end].to_string())
}

fn find_meta_content(html: &str, property: &str) -> Option<String> {
    let mut cursor = html;
    let lower_prop = property.to_ascii_lowercase();
    while let Some(start) = cursor.to_ascii_lowercase().find("<meta") {
        let rest = &cursor[start..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        let prop = extract_attr_value(tag, "property")
            .or_else(|| extract_attr_value(tag, "name"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if prop == lower_prop {
            if let Some(val) = extract_attr_value(tag, "content") {
                return Some(unescape_html(&val).trim().to_string());
            }
        }
        cursor = &rest[end + 1..];
    }
    None
}

fn find_tag_text_by_class(html: &str, class_marker: &str) -> Option<String> {
    let idx = html.find(class_marker)?;
    let rest = &html[idx..];
    let open_end = rest.find('>')?;
    let inner = &rest[open_end + 1..];
    let close_start = inner.find('<')?;
    let text = unescape_html(&inner[..close_start]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn scan_display_urls(html: &str, out: &mut Vec<String>) {
    let marker = "\"display_url\"";
    let mut cursor = html;
    while let Some(idx) = cursor.find(marker) {
        let after_key = &cursor[idx + marker.len()..];
        let Some(colon) = after_key.find(':') else {
            break;
        };
        let after_colon = after_key[colon + 1..].trim_start();
        if let Some(quoted) = after_colon.strip_prefix('"') {
            let bytes = quoted.as_bytes();
            let mut escape = false;
            let mut end = None;
            for (i, &b) in bytes.iter().enumerate() {
                if escape {
                    escape = false;
                    continue;
                }
                if b == b'\\' {
                    escape = true;
                    continue;
                }
                if b == b'"' {
                    end = Some(i);
                    break;
                }
            }
            if let Some(end_idx) = end {
                let raw = &quoted[..end_idx];
                let cleaned = unescape_url(raw);
                if !cleaned.contains("s150x150") && !cleaned.contains("p150x150") {
                    push_unique(out, cleaned);
                }
                cursor = &quoted[end_idx + 1..];
                continue;
            }
        }
        cursor = after_key;
    }
}

fn scan_embedded_media_images(html: &str, out: &mut Vec<String>) {
    let mut cursor = html;
    let marker = "EmbeddedMediaImage";
    while let Some(idx) = cursor.find(marker) {
        let rest = &cursor[idx..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=end];
        if let Some(src) = extract_attr_value(tag, "src") {
            push_unique(out, unescape_url(&src));
        }
        cursor = &rest[end + 1..];
    }
}

pub fn parse_html(post_url: &str, shortcode: &str, html: &str) -> Option<ProbeEntry> {
    let mut images = Vec::new();
    let mut author = String::new();

    if let Some(json_str) = extract_json_object_after(html, "\"shortcode_media\":") {
        if let Ok(media) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(owner) = media
                .get("owner")
                .and_then(|o| o.get("username"))
                .and_then(|v| v.as_str())
            {
                author = owner.trim().to_string();
            }
            if let Some(edges) = media
                .get("edge_sidecar_to_children")
                .and_then(|s| s.get("edges"))
                .and_then(|e| e.as_array())
            {
                for edge in edges {
                    let Some(node) = edge.get("node") else {
                        continue;
                    };
                    if node.get("is_video").and_then(|v| v.as_bool()).unwrap_or(false) {
                        continue;
                    }
                    if let Some(url) = pick_largest_display_url(node) {
                        push_unique(&mut images, url);
                    }
                }
            } else if !media.get("is_video").and_then(|v| v.as_bool()).unwrap_or(false) {
                if let Some(url) = pick_largest_display_url(&media) {
                    push_unique(&mut images, url);
                }
            }
        }
    }

    if images.is_empty() {
        scan_display_urls(html, &mut images);
    }
    if images.is_empty() {
        scan_embedded_media_images(html, &mut images);
    }
    if images.is_empty() {
        if let Some(og) = find_meta_content(html, "og:image") {
            push_unique(&mut images, unescape_url(&og));
        }
    }

    if images.is_empty() {
        return None;
    }

    if author.is_empty() {
        author = find_tag_text_by_class(html, "UsernameText").unwrap_or_default();
    }

    let desc = find_meta_content(html, "og:description").unwrap_or_default();
    let title = find_meta_content(html, "og:title")
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let trimmed = desc.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.chars().take(120).collect())
            }
        })
        .unwrap_or_else(|| format!("Instagram post {shortcode}"));

    let media_type = if images.len() > 1 {
        "carousel".to_string()
    } else {
        "image".to_string()
    };

    let thumbnail = images.first().cloned();
    let _ = post_url;
    let canonical = format!("https://www.instagram.com/p/{shortcode}/");

    Some(ProbeEntry {
        url: canonical,
        title,
        uploader: author,
        thumbnail,
        duration_seconds: 0,
        formats: Vec::new(),
        media_type,
        image_urls: images,
    })
}

fn client_for_proxy(proxy_url: &str) -> Result<reqwest::Client, String> {
    let trimmed = proxy_url.trim();
    if trimmed.is_empty() {
        return Ok(shared_client()?.clone());
    }
    let proxy = reqwest::Proxy::all(trimmed).map_err(|e| format!("Invalid proxy URL: {e}"))?;
    reqwest::Client::builder()
        .proxy(proxy)
        .user_agent(BROWSER_UA)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

async fn fetch_html(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let resp = client
        .get(url)
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .send()
        .await
        .map_err(|e| format!("Failed to reach Instagram: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Instagram returned HTTP {}", resp.status().as_u16()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read Instagram page: {e}"))?;
    let capped = &bytes[..bytes.len().min(MAX_HTML_BYTES)];
    Ok(String::from_utf8_lossy(capped).to_string())
}

async fn probe_with_gallery_dl(
    app: &AppHandle,
    url: &str,
    shortcode: &str,
    proxy_url: &str,
    browser_cookies: &str,
) -> Result<Vec<ProbeEntry>, String> {
    let gdl = find_binary(app, "gallery-dl")
        .ok_or_else(|| "gallery-dl not installed".to_string())?;
    let mut cmd = Command::new(gdl);
    configure_command(&mut cmd);
    cmd.args(["--dump-json", "--no-download"]);
    if !proxy_url.trim().is_empty() {
        cmd.args(["--proxy", proxy_url.trim()]);
    }
    if let Some(browser) = validate_browser_cookie_source(browser_cookies) {
        cmd.args(["--cookies-from-browser", browser]);
    }
    cmd.args(["--", url]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to run gallery-dl: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let root: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid gallery-dl JSON: {e}"))?;
    let messages = root
        .as_array()
        .ok_or_else(|| "Unexpected gallery-dl output".to_string())?;

    let mut images = Vec::new();
    let mut title = String::new();
    let mut uploader = String::new();
    for msg in messages {
        let Some(arr) = msg.as_array() else {
            continue;
        };
        if arr.first().and_then(|v| v.as_i64()) != Some(3) {
            continue;
        }
        let Some(img_url) = arr.get(1).and_then(|v| v.as_str()) else {
            continue;
        };
        let meta = arr.get(2);
        let ext = meta
            .and_then(|m| m.get("extension"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "mp4" | "mov" | "webm" | "m4v" | "mkv") {
            continue;
        }
        push_unique(&mut images, img_url.to_string());
        if title.is_empty() {
            title = meta
                .and_then(|m| m.get("description").or_else(|| m.get("title")))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .chars()
                .take(120)
                .collect();
        }
        if uploader.is_empty() {
            uploader = meta
                .and_then(|m| m.get("username").or_else(|| m.get("fullname")))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
        }
    }

    if images.is_empty() {
        return Err("No images found in Instagram post".to_string());
    }

    let media_type = if images.len() > 1 {
        "carousel".to_string()
    } else {
        "image".to_string()
    };

    Ok(vec![ProbeEntry {
        url: format!("https://www.instagram.com/p/{shortcode}/"),
        title: if title.is_empty() {
            format!("Instagram post {shortcode}")
        } else {
            title
        },
        uploader,
        thumbnail: images.first().cloned(),
        duration_seconds: 0,
        formats: Vec::new(),
        media_type,
        image_urls: images,
    }])
}

pub async fn probe_instagram(
    app: &AppHandle,
    url: &str,
    proxy_url: &str,
    browser_cookies: &str,
) -> Result<Vec<ProbeEntry>, String> {
    validate_proxy_url(proxy_url)?;
    let shortcode =
        extract_shortcode(url).ok_or_else(|| "Not a valid Instagram post URL".to_string())?;
    let client = client_for_proxy(proxy_url)?;

    let endpoints = [
        format!("https://www.instagram.com/p/{shortcode}/embed/captioned/"),
        format!("https://www.instagram.com/p/{shortcode}/"),
    ];

    for endpoint in endpoints {
        if let Ok(html) = fetch_html(&client, &endpoint).await {
            if let Some(entry) = parse_html(url, &shortcode, &html) {
                return Ok(vec![entry]);
            }
        }
    }

    if let Ok(entries) =
        probe_with_gallery_dl(app, url, &shortcode, proxy_url, browser_cookies).await
    {
        return Ok(entries);
    }

    Err("Could not read Instagram photo post. If it is private or login-gated, install gallery-dl and select a signed-in browser in Settings.".to_string())
}

fn detect_image_ext(url: &str, content_type: Option<&str>) -> &'static str {
    if let Some(ct) = content_type {
        let lower = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        match lower.as_str() {
            "image/png" => return "png",
            "image/webp" => return "webp",
            "image/gif" => return "gif",
            "image/avif" => return "avif",
            "image/jpeg" | "image/jpg" => return "jpg",
            _ => {}
        }
    }
    let path = extract_host_and_path(url)
        .map(|(_, p)| p.to_ascii_lowercase())
        .unwrap_or_default();
    if path.ends_with(".png") {
        "png"
    } else if path.ends_with(".webp") {
        "webp"
    } else if path.ends_with(".gif") {
        "gif"
    } else if path.ends_with(".avif") {
        "avif"
    } else {
        "jpg"
    }
}

fn sanitize_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "instagram".to_string()
    } else {
        cleaned
    }
}

async fn save_single_image(
    client: &reqwest::Client,
    img_url: &str,
    out_dir: &Path,
    stem: &str,
    index: usize,
    total_count: usize,
) -> Result<PathBuf, String> {
    if !is_allowed_cdn_url(img_url) {
        return Err("Blocked disallowed image host".to_string());
    }
    let mut resp = client
        .get(img_url)
        .header("User-Agent", BROWSER_UA)
        .header("Referer", "https://www.instagram.com/")
        .send()
        .await
        .map_err(|e| format!("Image download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Image server returned HTTP {}", resp.status().as_u16()));
    }

    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    if let Some(ref content_type) = ct {
        if !content_type.to_ascii_lowercase().starts_with("image/") {
            return Err(format!("Unexpected content type: {content_type}"));
        }
    }

    let ext = detect_image_ext(img_url, ct.as_deref());
    let file_name = if total_count > 1 {
        format!("{stem}_{:02}.{ext}", index + 1)
    } else {
        format!("{stem}.{ext}")
    };
    let final_path = out_dir.join(&file_name);
    let part_path = out_dir.join(format!("{file_name}.part"));

    let mut file = tokio::fs::File::create(&part_path)
        .await
        .map_err(|e| format!("Cannot create image file: {e}"))?;

    let mut bytes_written: u64 = 0;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Image stream interrupted: {e}"))?
    {
        bytes_written += chunk.len() as u64;
        if bytes_written > MAX_IMAGE_BYTES {
            drop(file);
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err("Image exceeded 25 MB safety limit".to_string());
        }
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Image write error: {e}"))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("Image flush error: {e}"))?;
    drop(file);

    tokio::fs::rename(&part_path, &final_path)
        .await
        .map_err(|e| format!("Failed to finalize image file: {e}"))?;

    Ok(final_path)
}

pub async fn download_images(app: AppHandle, req: &DownloadRequest) -> Result<(), String> {
    validate_proxy_url(&req.proxy_url)?;
    let out_dir = PathBuf::from(req.output_dir.trim());
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Cannot access output directory: {e}"))?;

    let urls: Vec<String> = req
        .image_urls
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if urls.is_empty() {
        return Err("No Instagram image URLs provided".to_string());
    }
    if let Some(bad) = urls.iter().find(|u| !is_allowed_cdn_url(u)) {
        return Err(format!("Blocked disallowed image URL: {bad}"));
    }

    let client = client_for_proxy(&req.proxy_url)?;
    let stem = extract_shortcode(&req.url)
        .map(|code| format!("instagram_{code}"))
        .unwrap_or_else(|| sanitize_stem("instagram"));

    let total = urls.len();
    let done = Arc::new(AtomicUsize::new(0));
    let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_IMAGES));
    let mut handles = Vec::with_capacity(total);

    for (idx, img_url) in urls.into_iter().enumerate() {
        let permit = sem
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| format!("Semaphore error: {e}"))?;
        let client_c = client.clone();
        let out_dir_c = out_dir.clone();
        let stem_c = stem.clone();
        let done_c = done.clone();
        let app_c = app.clone();
        let id_c = req.id.clone();

        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let saved = save_single_image(&client_c, &img_url, &out_dir_c, &stem_c, idx, total).await?;
            let count = done_c.fetch_add(1, Ordering::SeqCst) + 1;
            let pct = (count as f64 / total as f64) * 100.0;
            let _ = app_c.emit(
                "download-progress",
                DownloadProgressEvent {
                    id: id_c,
                    percent: pct.min(99.0),
                    speed: format!("{count}/{total} photos"),
                    eta: String::new(),
                    status: "downloading".to_string(),
                    file_path: None,
                    error: None,
                },
            );
            Ok::<PathBuf, String>(saved)
        }));
    }

    let mut first_saved: Option<PathBuf> = None;
    let mut first_err: Option<String> = None;

    for h in handles {
        match h.await {
            Ok(Ok(path)) => {
                if first_saved.is_none() {
                    first_saved = Some(path);
                }
            }
            Ok(Err(e)) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(format!("Task panicked: {e}"));
                }
            }
        }
    }

    if let Some(err) = first_err {
        let _ = app.emit(
            "download-progress",
            DownloadProgressEvent {
                id: req.id.clone(),
                percent: 0.0,
                speed: String::new(),
                eta: String::new(),
                status: "failed".to_string(),
                file_path: None,
                error: Some(err.clone()),
            },
        );
        return Err(err);
    }

    let _ = app.emit(
        "download-progress",
        DownloadProgressEvent {
            id: req.id.clone(),
            percent: 100.0,
            speed: format!("{total}/{total} photos"),
            eta: String::new(),
            status: "completed".to_string(),
            file_path: first_saved.map(|p| p.to_string_lossy().to_string()),
            error: None,
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_instagram_shortcodes_cleanly() {
        assert_eq!(
            extract_shortcode("https://www.instagram.com/p/DC123AbC_xy/?img_index=2"),
            Some("DC123AbC_xy".to_string())
        );
        assert_eq!(
            extract_shortcode("https://instagram.com/creator/reel/Reel999_A/"),
            Some("Reel999_A".to_string())
        );
        assert_eq!(
            extract_shortcode("https://instagr.am/p/Short88/"),
            Some("Short88".to_string())
        );
        assert_eq!(extract_shortcode("https://youtu.be/abc12345"), None);
        assert_eq!(extract_shortcode("file:///etc/passwd"), None);
    }

    #[test]
    fn enforces_instagram_cdn_host_allowlist() {
        assert!(is_allowed_cdn_url(
            "https://scontent.cdninstagram.com/v/t51/photo.jpg"
        ));
        assert!(is_allowed_cdn_url(
            "https://instagram.fdel1-1.fna.fbcdn.net/v/photo.webp"
        ));
        assert!(!is_allowed_cdn_url(
            "http://scontent.cdninstagram.com/v/t51/photo.jpg"
        ));
        assert!(!is_allowed_cdn_url("https://evil.example.com/photo.jpg"));
        assert!(!is_allowed_cdn_url("https://127.0.0.1/photo.jpg"));
    }

    #[test]
    fn parses_carousel_json_and_og_image_with_unescaping() {
        let html = r#"
            <html><head><meta property="og:title" content="Test Carousel"/></head>
            <body><script>{"shortcode_media":{"is_video":false,"owner":{"username":"artist"},"edge_sidecar_to_children":{"edges":[
              {"node":{"is_video":false,"display_url":"https:\/\/scontent.cdninstagram.com\/one.jpg?a=1\u0026b=2"}},
              {"node":{"is_video":true,"display_url":"https:\/\/scontent.cdninstagram.com\/vid_cover.jpg"}},
              {"node":{"is_video":false,"display_url":"https:\/\/scontent.fna.fbcdn.net\/two.webp?x=1&amp;y=2"}}
            ]}}}</script></body></html>
        "#;
        let entry = parse_html("https://www.instagram.com/p/DC123AbC_xy/", "DC123AbC_xy", html)
            .expect("should parse carousel");
        assert_eq!(entry.media_type, "carousel");
        assert_eq!(entry.uploader, "artist");
        assert_eq!(entry.image_urls.len(), 2);
        assert_eq!(
            entry.image_urls[0],
            "https://scontent.cdninstagram.com/one.jpg?a=1&b=2"
        );
        assert_eq!(
            entry.image_urls[1],
            "https://scontent.fna.fbcdn.net/two.webp?x=1&y=2"
        );

        let single_html = r#"
            <html><head>
            <meta property="og:image" content="https://scontent.cdninstagram.com/solo.jpg?s=1&amp;e=2"/>
            <meta property="og:description" content="Single photo post"/>
            </head></html>
        "#;
        let solo = parse_html("https://www.instagram.com/p/Solo123/", "Solo123", single_html)
            .expect("should parse og:image");
        assert_eq!(solo.media_type, "image");
        assert_eq!(solo.image_urls.len(), 1);
        assert_eq!(
            solo.image_urls[0],
            "https://scontent.cdninstagram.com/solo.jpg?s=1&e=2"
        );
    }

    #[test]
    fn identifies_image_only_ytdlp_errors() {
        assert!(is_image_only_error(
            "https://www.instagram.com/p/DC123AbC_xy/",
            "ERROR: [Instagram] DC123AbC_xy: There is no video in this post"
        ));
        assert!(!is_image_only_error(
            "https://www.youtube.com/watch?v=abc",
            "ERROR: There is no video in this post"
        ));
    }
}
