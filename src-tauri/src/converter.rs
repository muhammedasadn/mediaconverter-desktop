use crate::engine::{configure_command, find_binary};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertRequest {
    pub id: String,
    pub input_path: String,
    pub output_dir: String,
    pub target_format: String,
    pub bitrate: String,
    pub trim_start: String,
    pub trim_end: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertProgressEvent {
    pub id: String,
    pub percent: f64,
    pub status: String,
    pub output_path: Option<String>,
    pub error: Option<String>,
}

pub async fn convert_local(app: AppHandle, req: ConvertRequest) -> Result<String, String> {
    let input = PathBuf::from(req.input_path.trim());
    if !input.is_file() {
        return Err("Selected input file does not exist".to_string());
    }

    let ffmpeg = find_binary(&app, "ffmpeg").ok_or_else(|| {
        "FFmpeg is not installed on PATH or in app bin directory.".to_string()
    })?;

    let out_dir = if req.output_dir.trim().is_empty() {
        input.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else {
        PathBuf::from(req.output_dir.trim())
    };
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Cannot create output directory: {e}"))?;

    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("converted");
    let ext = match req.target_format.trim().to_ascii_lowercase().as_str() {
        "mp3" | "m4a" | "opus" | "flac" | "wav" | "mp4" => {
            req.target_format.trim().to_ascii_lowercase()
        }
        _ => "mp3".to_string(),
    };
    let output_file = unique_output_path(&out_dir, stem, &ext);

    let duration_us = probe_duration_us(&app, &input).await.unwrap_or(0);

    let mut cmd = Command::new(ffmpeg);
    configure_command(&mut cmd);
    cmd.arg("-y");
    if !req.trim_start.trim().is_empty() {
        cmd.args(["-ss", req.trim_start.trim()]);
    }
    if !req.trim_end.trim().is_empty() {
        cmd.args(["-to", req.trim_end.trim()]);
    }
    cmd.arg("-i").arg(&input);
    cmd.args(["-threads", "0", "-progress", "pipe:1", "-nostats"]);

    let bitrate = match req.bitrate.trim() {
        "128k" | "192k" | "256k" | "320k" => req.bitrate.trim(),
        _ => "192k",
    };

    match ext.as_str() {
        "mp3" => {
            cmd.args(["-vn", "-c:a", "libmp3lame", "-b:a", bitrate]);
        }
        "m4a" => {
            cmd.args(["-vn", "-c:a", "aac", "-b:a", bitrate, "-movflags", "+faststart"]);
        }
        "opus" => {
            cmd.args(["-vn", "-c:a", "libopus", "-b:a", bitrate]);
        }
        "flac" => {
            cmd.args(["-vn", "-c:a", "flac"]);
        }
        "wav" => {
            cmd.args(["-vn", "-c:a", "pcm_s16le"]);
        }
        "mp4" => {
            cmd.args(["-c:v", "libx264", "-preset", "fast", "-crf", "22", "-c:a", "aac", "-movflags", "+faststart"]);
        }
        _ => {}
    }

    cmd.arg(&output_file);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start FFmpeg: {e}"))?;

    let stdout = child.stdout.take();
    let app_clone = app.clone();
    let id_clone = req.id.clone();

    let out_task = tokio::spawn(async move {
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if let Some(raw_us) = line.strip_prefix("out_time_us=") {
                    if duration_us > 0 {
                        if let Ok(cur) = raw_us.trim().parse::<u64>() {
                            let pct = ((cur as f64 / duration_us as f64) * 100.0).clamp(0.0, 99.0);
                            let _ = app_clone.emit(
                                "convert-progress",
                                ConvertProgressEvent {
                                    id: id_clone.clone(),
                                    percent: pct,
                                    status: "converting".to_string(),
                                    output_path: None,
                                    error: None,
                                },
                            );
                        }
                    }
                }
            }
        }
    });

    let status = child.wait().await.map_err(|e| format!("FFmpeg wait error: {e}"))?;
    let _ = out_task.await;

    if status.success() {
        let out_str = output_file.to_string_lossy().to_string();
        let _ = app.emit(
            "convert-progress",
            ConvertProgressEvent {
                id: req.id,
                percent: 100.0,
                status: "completed".to_string(),
                output_path: Some(out_str.clone()),
                error: None,
            },
        );
        Ok(out_str)
    } else {
        let msg = "FFmpeg conversion failed. Check format or trim timestamps.".to_string();
        let _ = app.emit(
            "convert-progress",
            ConvertProgressEvent {
                id: req.id,
                percent: 0.0,
                status: "failed".to_string(),
                output_path: None,
                error: Some(msg.clone()),
            },
        );
        Err(msg)
    }
}

async fn probe_duration_us(app: &AppHandle, input: &Path) -> Option<u64> {
    let ffprobe = find_binary(app, "ffprobe")?;
    let mut cmd = Command::new(ffprobe);
    configure_command(&mut cmd);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(input)
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let output = cmd.output().await.ok()?;
    let secs: f64 = String::from_utf8_lossy(&output.stdout).trim().parse().ok()?;
    Some((secs * 1_000_000.0).max(0.0) as u64)
}

fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}_converted.{ext}"));
    let mut idx = 1u32;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}_converted_{idx}.{ext}"));
        idx += 1;
    }
    candidate
}
