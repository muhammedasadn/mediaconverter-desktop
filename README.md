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
- **Built-In `yt-dlp` & `FFmpeg` Installers:** Automatically detects `yt-dlp` / `ffmpeg` on `PATH` or downloads verified binaries into user app-data `bin/` in one click.
- **In-App Auto-Updater (GitHub Releases):** Automatically checks GitHub Releases on launch (and on demand in Settings), shows a "What's New" banner whenever a developer publishes a new tagged version, downloads the OS-matched installer, and launches it in-app.

## Architecture

```mermaid
flowchart LR
    UI["React 19 + Tailwind v4 Glass UI"] -->|Tauri IPC| CMD["src-tauri (Rust + tokio)"]
    CMD -->|"LRU TTL Cache + --dump-single-json"| PROBE["probe.rs (yt-dlp)"]
    CMD -->|"Streaming stdout/stderr + taskkill"| DL["downloader.rs (yt-dlp + FFmpeg)"]
    CMD -->|"Offline -progress pipe:1"| CONV["converter.rs (FFmpeg)"]
    CMD -->|"One-click binary install + PATH lookup"| ENG["engine.rs (AppLocalData/bin)"]
    CMD -->|"GitHub Releases Check & Installer"| UPD["updater.rs (AppLocalData/updates)"]
```

## How Developer Updates Reach Users

When new features are committed, bump the version (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`) and push a `v*` tag:

```bash
git tag v1.2.0
git push origin main --tags
```

GitHub Actions builds the new installers (`release.yml`) and publishes the GitHub Release. Existing Desktop and Android installations detect the release automatically on launch and offer an in-app 1-click update.

For code signing setup (removing Windows SmartScreen / macOS Gatekeeper prompts), see [SIGNING.md](SIGNING.md).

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
