use crate::engine::shared_client;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;

const REPO_SLUG: &str = "muhammedasadn/mediaconverter-desktop";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/muhammedasadn/mediaconverter-desktop/releases/latest";
const ALLOWED_RELEASE_DOWNLOAD_PREFIX: &str =
    "https://github.com/muhammedasadn/mediaconverter-desktop/releases/download/";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_notes: String,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateProgress {
    pub percent: f64,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct GitHubAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    is_stable: bool,
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, has_pre) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some(SemVer {
        major,
        minor,
        patch,
        is_stable: !has_pre,
    })
}

pub(crate) fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub(crate) fn sanitize_asset_name(name: &str) -> Result<String, String> {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid installer asset filename".to_string())?;
    if base.is_empty()
        || base == "."
        || base == ".."
        || base.contains(['/', '\\', '\0'])
        || base.contains("..")
    {
        return Err("Unsafe installer filename rejected".to_string());
    }
    Ok(base.to_string())
}

pub(crate) fn validate_update_url(url: &str) -> Result<(), String> {
    if !url.starts_with(ALLOWED_RELEASE_DOWNLOAD_PREFIX) {
        return Err(format!(
            "Update URL must point to {REPO_SLUG} GitHub Releases"
        ));
    }
    Ok(())
}

pub(crate) fn select_release_asset<'a>(
    assets: &'a [GitHubAsset],
    os: &str,
    arch: &str,
) -> Option<&'a GitHubAsset> {
    match os {
        "windows" => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
            })
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))
            }),
        "macos" => {
            let prefer_arm = arch == "aarch64";
            assets
                .iter()
                .find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".dmg")
                        && if prefer_arm {
                            lower.contains("aarch64") || lower.contains("arm64")
                        } else {
                            lower.contains("x64") || lower.contains("x86_64")
                        }
                })
                .or_else(|| {
                    assets
                        .iter()
                        .find(|a| a.name.to_ascii_lowercase().ends_with(".dmg"))
                })
        }
        "linux" => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(".appimage"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".deb"))
            }),
        _ => None,
    }
}

pub async fn check_for_update() -> Result<AppUpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = shared_client()?;
    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed to reach GitHub Releases: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub Releases returned HTTP {}",
            resp.status().as_u16()
        ));
    }

    let body = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read release metadata: {e}"))?;
    let release: GitHubRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid GitHub Release payload: {e}"))?;

    if release.draft || release.prerelease {
        return Ok(AppUpdateInfo {
            current_version: current.clone(),
            latest_version: current,
            has_update: false,
            release_notes: String::new(),
            release_url: format!("https://github.com/{REPO_SLUG}/releases"),
            asset_name: None,
            download_url: None,
            asset_size: None,
        });
    }

    let latest_clean = release.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let has_update = is_newer_version(&latest_clean, &current);
    let chosen = select_release_asset(
        &release.assets,
        std::env::consts::OS,
        std::env::consts::ARCH,
    );

    Ok(AppUpdateInfo {
        current_version: current,
        latest_version: latest_clean,
        has_update,
        release_notes: release.body.unwrap_or_default().trim().to_string(),
        release_url: release.html_url,
        asset_name: chosen.map(|a| a.name.clone()),
        download_url: chosen.map(|a| a.browser_download_url.clone()),
        asset_size: chosen.map(|a| a.size),
    })
}

fn updates_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Failed to locate app data dir: {e}"))?;
    let dir = base.join("updates");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create updates directory: {e}"))?;
    Ok(dir)
}

pub async fn download_and_install_update(
    app: &AppHandle,
    download_url: &str,
    asset_name: &str,
) -> Result<String, String> {
    validate_update_url(download_url)?;
    let safe_name = sanitize_asset_name(asset_name)?;
    let dest = updates_dir(app)?.join(&safe_name);

    let _ = app.emit(
        "app-update-progress",
        AppUpdateProgress {
            percent: 2.0,
            status: format!("Connecting to download {safe_name}..."),
        },
    );

    let client = shared_client()?;
    let mut resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| format!("Update download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Update server returned HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&dest)
        .await
        .map_err(|e| format!("Cannot write update installer: {e}"))?;

    let mut done: u64 = 0;
    let mut last_emit = Instant::now() - Duration::from_secs(1);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Update stream interrupted: {e}"))?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| format!("Write error saving update: {e}"))?;
        done += chunk.len() as u64;

        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let pct = if total > 0 {
                (done as f64 / total as f64) * 95.0
            } else {
                25.0
            };
            let _ = app.emit(
                "app-update-progress",
                AppUpdateProgress {
                    percent: pct,
                    status: format!("Downloading {safe_name}..."),
                },
            );
        }
    }

    file.flush()
        .await
        .map_err(|e| format!("Failed to flush update installer: {e}"))?;
    drop(file);

    let meta = std::fs::metadata(&dest)
        .map_err(|e| format!("Downloaded installer missing: {e}"))?;
    if meta.len() == 0 {
        let _ = std::fs::remove_file(&dest);
        return Err("Downloaded installer is empty".to_string());
    }

    let _ = app.emit(
        "app-update-progress",
        AppUpdateProgress {
            percent: 100.0,
            status: "Launching installer...".to_string(),
        },
    );

    launch_installer(&dest)?;
    Ok(dest.to_string_lossy().to_string())
}

fn launch_installer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut cmd = if lower.ends_with(".msi") {
            let mut c = Command::new("msiexec");
            c.arg("/i").arg(path);
            c
        } else {
            Command::new(path)
        };
        cmd.spawn()
            .map_err(|e| format!("Failed to launch Windows installer: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open macOS installer: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let lower = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if lower.ends_with(".appimage") {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
            Command::new(path)
                .spawn()
                .map_err(|e| format!("Failed to launch AppImage: {e}"))?;
        } else {
            Command::new("xdg-open")
                .arg(path)
                .spawn()
                .map_err(|e| format!("Failed to open Linux package: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> GitHubAsset {
        GitHubAsset {
            name: name.to_string(),
            browser_download_url: format!("{ALLOWED_RELEASE_DOWNLOAD_PREFIX}v1.2.0/{name}"),
            size: 1024,
        }
    }

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_newer_version("1.2.0", "1.1.0"));
        assert!(is_newer_version("v1.2.1", "1.2.0"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(is_newer_version("1.2.0", "1.2.0-rc1"));
        assert!(!is_newer_version("1.1.0", "1.1.0"));
        assert!(!is_newer_version("1.0.9", "1.1.0"));
    }

    #[test]
    fn picks_expected_installer_per_os() {
        let assets = vec![
            asset("Media.Converter_1.2.0_x64-setup.exe"),
            asset("Media.Converter_1.2.0_amd64.AppImage"),
            asset("Media.Converter_1.2.0_amd64.deb"),
            asset("Media.Converter_1.2.0_aarch64.dmg"),
            asset("Media.Converter_1.2.0_x64.dmg"),
        ];

        assert_eq!(
            select_release_asset(&assets, "windows", "x86_64").map(|a| a.name.as_str()),
            Some("Media.Converter_1.2.0_x64-setup.exe")
        );
        assert_eq!(
            select_release_asset(&assets, "linux", "x86_64").map(|a| a.name.as_str()),
            Some("Media.Converter_1.2.0_amd64.AppImage")
        );
        assert_eq!(
            select_release_asset(&assets, "macos", "aarch64").map(|a| a.name.as_str()),
            Some("Media.Converter_1.2.0_aarch64.dmg")
        );
    }

    #[test]
    fn validates_download_urls_and_filenames() {
        assert!(validate_update_url(
            "https://github.com/muhammedasadn/mediaconverter-desktop/releases/download/v1.2.0/setup.exe"
        )
        .is_ok());
        assert!(validate_update_url("https://evil.example.com/setup.exe").is_err());
        assert!(sanitize_asset_name("Media.Converter_1.2.0_x64-setup.exe").is_ok());
        assert!(sanitize_asset_name("..").is_err());
    }
}
