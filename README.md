<div align="center">

<img src="src-tauri/icons/icon.png" alt="Media Converter Desktop Icon" width="88" />

# Media Converter Desktop

**A lightweight, ultra-fast cross-platform desktop media downloader & 100% offline FFmpeg converter built with Tauri v2, Rust, React, and TypeScript.**

[![CI](https://img.shields.io/github/actions/workflow/status/muhammedasadn/mediaconverter-desktop/ci.yml?style=for-the-badge&label=CI)](.github/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/muhammedasadn/mediaconverter-desktop?style=for-the-badge&color=FF9800)](.github/workflows/release.yml)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux%20%7C%20macOS-2563EB?style=for-the-badge)](#platforms--installers)
[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue?style=for-the-badge)](LICENSE)

</div>

---

## Features

- **Ultra-Light Native Shell (Tauri v2 + Rust):** ~10 MB installer with native OS WebView and asynchronous `tokio` subprocess orchestration (`CREATE_NO_WINDOW` on Windows — no flashing terminals).
- **1,500+ Video & Audio Sites (`yt-dlp`):** Paste URLs or search YouTube directly, choose exact video/audio qualities, trim ranges, SponsorBlock removal, metadata/cover embedding, HTTP/SOCKS5 proxy, and browser cookie reuse.
- **10-Minute In-Memory Probe Cache:** Repeat metadata lookups return instantaneously from Rust memory (`HashMap` + TTL).
- **100% Offline Local Converter (`FFmpeg`):** Convert local videos and audio files into `MP3`, `M4A`, `OPUS`, `FLAC`, `WAV`, or `MP4` with live progress tracking and trim timestamps — zero internet needed.
- **Built-In `yt-dlp` Installer:** Automatically detects `yt-dlp` / `ffmpeg` on `PATH` or downloads the official verified `yt-dlp` binary cleanly into your user app-data `bin/` directory in one click.

## Architecture

```mermaid
flowchart LR
    UI["React 19 + Tailwind v4 Glass UI"] -->|Tauri IPC| CMD["src-tauri (Rust + tokio)"]
    CMD -->|"LRU TTL Cache + --dump-single-json"| PROBE["probe.rs (yt-dlp)"]
    CMD -->|"Streaming stdout/stderr + taskkill"| DL["downloader.rs (yt-dlp + FFmpeg)"]
    CMD -->|"Offline -progress pipe:1"| CONV["converter.rs (FFmpeg)"]
    CMD -->|"One-click binary install + PATH lookup"| ENG["engine.rs (AppLocalData/bin)"]
```

## Platforms & Installers

Automated GitHub Actions releases package native installers when pushing a `v*` tag:
- **Windows:** NSIS `.exe` / `.msi`
- **Linux:** `.AppImage` / `.deb`
- **macOS:** Universal `.dmg` (Apple Silicon + Intel)

## Local Development

### Prerequisites
- Node.js 20+
- Rust (`rustup`) + platform Tauri dependencies (`WebView2` on Windows, `webkit2gtk-4.1` on Linux)

### Commands
```powershell
npm install
npm run typecheck
npm test
npm run build
npx tauri dev
```

## License

Licensed under the [GNU General Public License v3.0 or later](LICENSE). Companion desktop edition to [mediaconverter (Android)](https://github.com/muhammedasadn/mediaconverter).
