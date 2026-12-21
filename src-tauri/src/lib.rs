mod converter;
mod downloader;
mod engine;
mod instagram;
mod probe;
mod updater;

use converter::ConvertRequest;
use downloader::DownloadRequest;
use engine::EngineStatus;
use probe::ProbeEntry;
use tauri::{AppHandle, Manager};
use updater::AppUpdateInfo;

#[tauri::command]
async fn get_engine_status(app: AppHandle) -> Result<EngineStatus, String> {
    engine::get_status(&app).await
}

#[tauri::command]
async fn install_ytdlp_engine(app: AppHandle) -> Result<String, String> {
    engine::download_ytdlp(&app).await
}

#[tauri::command]
async fn install_ffmpeg_engine(app: AppHandle) -> Result<String, String> {
    engine::download_ffmpeg(&app).await
}

#[tauri::command]
async fn probe_media(
    app: AppHandle,
    query: String,
    proxy_url: String,
    browser_cookies: String,
    force_refresh: bool,
) -> Result<Vec<ProbeEntry>, String> {
    probe::probe_input(&app, &query, &proxy_url, &browser_cookies, force_refresh).await
}

#[tauri::command]
async fn clear_probe_cache() -> Result<(), String> {
    probe::clear_cache().await;
    Ok(())
}

#[tauri::command]
async fn start_download_task(app: AppHandle, request: DownloadRequest) -> Result<(), String> {
    downloader::start_download(app, request).await
}

#[tauri::command]
async fn cancel_download_task(id: String) -> Result<bool, String> {
    downloader::cancel_download(&id).await
}

#[tauri::command]
async fn convert_media_file(app: AppHandle, request: ConvertRequest) -> Result<String, String> {
    converter::convert_local(app, request).await
}

#[tauri::command]
fn default_download_dir(app: AppHandle) -> Result<String, String> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|e| format!("Failed to locate Downloads folder: {e}"))?
        .join("MediaConverter");
    let _ = std::fs::create_dir_all(&dir);
    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
async fn check_app_update() -> Result<AppUpdateInfo, String> {
    updater::check_for_update().await
}

#[tauri::command]
async fn install_app_update(
    app: AppHandle,
    download_url: String,
    asset_name: String,
) -> Result<String, String> {
    updater::download_and_install_update(&app, &download_url, &asset_name).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            get_engine_status,
            install_ytdlp_engine,
            install_ffmpeg_engine,
            probe_media,
            clear_probe_cache,
            start_download_task,
            cancel_download_task,
            convert_media_file,
            default_download_dir,
            check_app_update,
            install_app_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Media Converter Desktop");
}
