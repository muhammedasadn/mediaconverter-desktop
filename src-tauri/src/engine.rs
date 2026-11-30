use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Manager};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub ytdlp_installed: bool,
    pub ytdlp_version: Option<String>,
    pub ytdlp_path: Option<String>,
    pub ffmpeg_installed: bool,
    pub ffmpeg_version: Option<String>,
    pub ffmpeg_path: Option<String>,
    pub bin_dir: String,
}

#[cfg(target_os = "windows")]
pub fn configure_command(cmd: &mut Command) {
    // CREATE_NO_WINDOW prevents flashing console windows on Windows GUI runs.
    cmd.creation_flags(0x08000000);
}

#[cfg(not(target_os = "windows"))]
pub fn configure_command(_cmd: &mut Command) {}

pub fn bin_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Failed to resolve app data dir: {e}"))?;
    let dir = base.join("bin");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create bin dir: {e}"))?;
    Ok(dir)
}

fn exe_name(base: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

pub fn find_binary(app: &AppHandle, name: &str) -> Option<PathBuf> {
    if let Ok(dir) = bin_dir(app) {
        let local = dir.join(exe_name(name));
        if local.is_file() {
            return Some(local);
        }
    }
    let target = exe_name(name);
    if let Some(paths) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&paths) {
            let candidate = p.join(&target);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

async fn read_version(path: &Path, flag: &str) -> Option<String> {
    let mut cmd = Command::new(path);
    configure_command(&mut cmd);
    cmd.arg(flag)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = cmd.output().await.ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn get_status(app: &AppHandle) -> Result<EngineStatus, String> {
    let bdir = bin_dir(app)?;
    let ytdlp = find_binary(app, "yt-dlp");
    let ffmpeg = find_binary(app, "ffmpeg");

    let (yt_ver, ff_ver) = tokio::join!(
        async {
            match ytdlp.as_deref() {
                Some(p) => read_version(p, "--version").await,
                None => None,
            }
        },
        async {
            match ffmpeg.as_deref() {
                Some(p) => read_version(p, "-version").await,
                None => None,
            }
        }
    );

    Ok(EngineStatus {
        ytdlp_installed: ytdlp.is_some(),
        ytdlp_version: yt_ver,
        ytdlp_path: ytdlp.map(|p| p.to_string_lossy().to_string()),
        ffmpeg_installed: ffmpeg.is_some(),
        ffmpeg_version: ff_ver,
        ffmpeg_path: ffmpeg.map(|p| p.to_string_lossy().to_string()),
        bin_dir: bdir.to_string_lossy().to_string(),
    })
}

pub async fn download_ytdlp(app: &AppHandle) -> Result<String, String> {
    let dir = bin_dir(app)?;
    let url = if cfg!(target_os = "windows") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux"
    };

    let dest = dir.join(exe_name("yt-dlp"));
    let tmp = dir.join(format!("{}.part", exe_name("yt-dlp")));

    let client = reqwest::Client::builder()
        .user_agent("MediaConverter-Desktop/1.0")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach GitHub: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let mut file = tokio::fs::File::create(&tmp)
        .await
        .map_err(|e| format!("Cannot write binary: {e}"))?;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Download interrupted: {e}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Write error: {e}"))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("Flush error: {e}"))?;
    drop(file);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to chmod yt-dlp: {e}"))?;
    }

    std::fs::rename(&tmp, &dest).map_err(|e| format!("Failed to finalize yt-dlp: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}

pub fn validate_http_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains('\0') {
            return Err("Invalid control characters in URL".to_string());
        }
        return Ok(());
    }
    Err("Only http:// and https:// URLs are supported".to_string())
}

pub fn validate_proxy_url(proxy: &str) -> Result<(), String> {
    let trimmed = proxy.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let allowed = ["http://", "https://", "socks4://", "socks5://"];
    if allowed.iter().any(|p| trimmed.starts_with(p)) && !trimmed.contains('\0') {
        Ok(())
    } else {
        Err("Proxy URL must start with http://, https://, socks4://, or socks5://".to_string())
    }
}

pub fn validate_browser_cookie_source(browser: &str) -> Option<&'static str> {
    match browser.trim().to_ascii_lowercase().as_str() {
        "chrome" => Some("chrome"),
        "edge" => Some("edge"),
        "firefox" => Some("firefox"),
        "brave" => Some("brave"),
        "opera" => Some("opera"),
        "vivaldi" => Some("vivaldi"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{validate_browser_cookie_source, validate_http_url, validate_proxy_url};

    #[test]
    fn validates_urls_strictly() {
        assert!(validate_http_url("https://youtu.be/abc").is_ok());
        assert!(validate_http_url("http://example.com/v.mp4").is_ok());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("https://x.com/a\n--exec").is_err());
    }

    #[test]
    fn validates_proxies_and_browsers() {
        assert!(validate_proxy_url("").is_ok());
        assert!(validate_proxy_url("socks5://127.0.0.1:1080").is_ok());
        assert!(validate_proxy_url("ftp://127.0.0.1:21").is_err());
        assert_eq!(validate_browser_cookie_source("Chrome"), Some("chrome"));
        assert_eq!(validate_browser_cookie_source("unknown"), None);
    }
}
