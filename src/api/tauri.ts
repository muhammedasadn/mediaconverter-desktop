import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";
import type {
  ConvertProgressEvent,
  ConvertRequest,
  DownloadProgressEvent,
  DownloadRequest,
  EngineInstallProgress,
  EngineStatus,
  ProbeEntry,
} from "../types";

export const api = {
  getEngineStatus: () => invoke<EngineStatus>("get_engine_status"),
  installYtdlpEngine: () => invoke<string>("install_ytdlp_engine"),
  installFfmpegEngine: () => invoke<string>("install_ffmpeg_engine"),
  defaultDownloadDir: () => invoke<string>("default_download_dir"),
  clearProbeCache: () => invoke<void>("clear_probe_cache"),

  probeMedia: (
    query: string,
    proxyUrl: string,
    browserCookies: string,
    forceRefresh = false,
  ) =>
    invoke<ProbeEntry[]>("probe_media", {
      query,
      proxyUrl,
      browserCookies,
      forceRefresh,
    }),

  startDownload: (request: DownloadRequest) =>
    invoke<void>("start_download_task", { request }),

  cancelDownload: (id: string) =>
    invoke<boolean>("cancel_download_task", { id }),

  convertFile: (request: ConvertRequest) =>
    invoke<string>("convert_media_file", { request }),

  pickFolder: async (): Promise<string | null> => {
    const picked = await open({ directory: true, multiple: false });
    return typeof picked === "string" ? picked : null;
  },

  pickMediaFile: async (): Promise<string | null> => {
    const picked = await open({
      multiple: false,
      filters: [
        {
          name: "Media Files",
          extensions: ["mp4", "mkv", "mov", "webm", "avi", "mp3", "m4a", "wav", "flac", "opus"],
        },
      ],
    });
    return typeof picked === "string" ? picked : null;
  },

  openSavedFile: (path: string) => openPath(path),
  revealInFolder: (path: string) => revealItemInDir(path),

  onDownloadProgress: (cb: (event: DownloadProgressEvent) => void): Promise<UnlistenFn> =>
    listen<DownloadProgressEvent>("download-progress", (e) => cb(e.payload)),

  onConvertProgress: (cb: (event: ConvertProgressEvent) => void): Promise<UnlistenFn> =>
    listen<ConvertProgressEvent>("convert-progress", (e) => cb(e.payload)),

  onEngineInstallProgress: (cb: (event: EngineInstallProgress) => void): Promise<UnlistenFn> =>
    listen<EngineInstallProgress>("engine-install-progress", (e) => cb(e.payload)),
};
