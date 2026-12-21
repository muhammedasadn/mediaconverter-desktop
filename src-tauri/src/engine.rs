use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInstallProgress {
    pub engine: String,
    pub percent: f64,
    pub status: String,
}

pub(crate) fn shared_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c);
    }
    let built = reqwest::Client::builder()
        .user_agent("MediaConverter-Desktop/1.3")
        .connect_timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(4)
        .tcp_nodelay(true)
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    let _ = CLIENT.set(built);
    Ok(CLIENT.get().expect("client initialized"))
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

fn extra_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&local).join("Microsoft").join("WinGet").join("Links"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            dirs.push(PathBuf::from(profile).join("scoop").join("shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/bin"));
    }
    dirs
}

pub fn find_binary(app: &AppHandle, name: &str) -> Option<PathBuf> {
    let target = exe_name(name);
    if let Ok(dir) = bin_dir(app) {
        let local = dir.join(&target);
        if local.is_file() {
            return Some(local);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&paths) {
            let candidate = p.join(&target);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for dir in extra_search_dirs() {
        let candidate = dir.join(&target);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

async fn read_version(path: &Path, flag: &str) -> Option<String> {
    let mut cmd = Command::new(path);
    configure_command(&mut cmd);
    cmd.arg(flag).stdout(Stdio::piped()).stderr(Stdio::null());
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

async fn download_to_path(
    app: &AppHandle,
    engine_name: &str,
    url: &str,
    dest: &Path,
) -> Result<(), String> {
    let client = shared_client()?;
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to reach download server: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| format!("Cannot create file: {e}"))?;

    let mut done: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Download interrupted: {e}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Write error: {e}"))?;
        done += chunk.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(150) {
            last_emit = Instant::now();
            let pct = if total > 0 {
                (done as f64 / total as f64) * 90.0
            } else {
                10.0
            };
            let _ = app.emit(
                "engine-install-progress",
                EngineInstallProgress {
                    engine: engine_name.to_string(),
                    percent: pct,
                    status: format!("Downloading {engine_name}..."),
                },
            );
        }
    }
    file.flush()
        .await
        .map_err(|e| format!("Flush error: {e}"))?;
    Ok(())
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

    download_to_path(app, "yt-dlp", url, &tmp).await?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to chmod yt-dlp: {e}"))?;
    }

    std::fs::rename(&tmp, &dest).map_err(|e| format!("Failed to finalize yt-dlp: {e}"))?;
    let _ = app.emit(
        "engine-install-progress",
        EngineInstallProgress {
            engine: "yt-dlp".to_string(),
            percent: 100.0,
            status: "yt-dlp ready".to_string(),
        },
    );
    Ok(dest.to_string_lossy().to_string())
}

pub async fn download_ffmpeg(app: &AppHandle) -> Result<String, String> {
    let dir = bin_dir(app)?;
    let dest_ffmpeg = dir.join(exe_name("ffmpeg"));

    #[cfg(target_os = "windows")]
    {
        let archive = dir.join("ffmpeg-win64.zip.part");
        let url = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
        download_to_path(app, "ffmpeg", url, &archive).await?;

        let _ = app.emit(
            "engine-install-progress",
            EngineInstallProgress {
                engine: "ffmpeg".to_string(),
                percent: 93.0,
                status: "Extracting FFmpeg & FFprobe...".to_string(),
            },
        );

        let arch_clone = archive.clone();
        let dir_clone = dir.clone();
        tokio::task::spawn_blocking(move || extract_ffmpeg_zip(&arch_clone, &dir_clone))
            .await
            .map_err(|e| format!("Extract task error: {e}"))??;
        let _ = std::fs::remove_file(&archive);
    }

    #[cfg(target_os = "linux")]
    {
        let archive = dir.join("ffmpeg-linux64.tar.xz.part");
        let url = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";
        download_to_path(app, "ffmpeg", url, &archive).await?;

        let _ = app.emit(
            "engine-install-progress",
            EngineInstallProgress {
                engine: "ffmpeg".to_string(),
                percent: 93.0,
                status: "Extracting FFmpeg & FFprobe...".to_string(),
            },
        );

        let status = Command::new("tar")
            .arg("-xJf")
            .arg(&archive)
            .arg("-C")
            .arg(&dir)
            .args(["--strip-components=2", "--wildcards", "*/bin/ffmpeg", "*/bin/ffprobe"])
            .status()
            .await
            .map_err(|e| format!("tar extract error: {e}"))?;
        let _ = std::fs::remove_file(&archive);
        if !status.success() {
            return Err("Failed to extract FFmpeg archive cleanly".to_string());
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (&dir, &dest_ffmpeg);
        return Err("On macOS, install FFmpeg via Homebrew (`brew install ffmpeg`) and click Refresh.".to_string());
    }

    if !dest_ffmpeg.is_file() {
        return Err("FFmpeg binary not found after extraction".to_string());
    }

    let _ = app.emit(
        "engine-install-progress",
        EngineInstallProgress {
            engine: "ffmpeg".to_string(),
            percent: 100.0,
            status: "FFmpeg ready".to_string(),
        },
    );

    Ok(dest_ffmpeg.to_string_lossy().to_string())
}

#[cfg(target_os = "windows")]
fn extract_ffmpeg_zip(archive_path: &Path, out_dir: &Path) -> Result<(), String> {
    let file =
        std::fs::File::open(archive_path).map_err(|e| format!("Open zip failed: {e}"))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;

    let mut extracted = 0u8;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("Zip read error: {e}"))?;
        let name = entry.name().replace('\\', "/");
        let file_name = if name.ends_with("/bin/ffmpeg.exe") {
            "ffmpeg.exe"
        } else if name.ends_with("/bin/ffprobe.exe") {
            "ffprobe.exe"
        } else {
            continue;
        };

        let tmp = out_dir.join(format!("{file_name}.part"));
        let target = out_dir.join(file_name);
        {
            let mut out = std::fs::File::create(&tmp)
                .map_err(|e| format!("Create {file_name} failed: {e}"))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| format!("Extract {file_name} failed: {e}"))?;
        }
        let _ = std::fs::rename(&tmp, &target);
        extracted += 1;
        if extracted >= 2 {
            break;
        }
    }
    if extracted == 0 {
        return Err("ffmpeg.exe not found inside downloaded archive".to_string());
    }
    Ok(())
}

pub fn validate_http_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "Only http:// and https:// URLs are supported".to_string())?;
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Invalid whitespace or control characters in URL".to_string());
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err("URL must include a hostname".to_string());
    }
    Ok(())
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
