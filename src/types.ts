export interface EngineStatus {
  ytdlpInstalled: boolean;
  ytdlpVersion: string | null;
  ytdlpPath: string | null;
  ffmpegInstalled: boolean;
  ffmpegVersion: string | null;
  ffmpegPath: string | null;
  binDir: string;
}

export interface EngineInstallProgress {
  engine: string;
  percent: number;
  status: string;
}

export interface MediaFormatItem {
  formatId: string;
  label: string;
  ext: string;
  height: number;
  fps: number;
  vcodec: string;
  acodec: string;
  filesizeBytes: number;
  hasVideo: boolean;
  hasAudio: boolean;
}

export interface ProbeEntry {
  url: string;
  title: string;
  uploader: string;
  thumbnail: string | null;
  durationSeconds: number;
  formats: MediaFormatItem[];
  mediaType?: "video" | "image" | "carousel";
  imageUrls?: string[];
}

export interface DownloadRequest {
  id: string;
  url: string;
  outputDir: string;
  formatId: string;
  audioOnly: boolean;
  audioFormat: string;
  embedMetadata: boolean;
  embedThumbnail: boolean;
  sponsorBlock: boolean;
  trimRange: string;
  proxyUrl: string;
  browserCookies: string;
  imageUrls?: string[];
}

export interface DownloadProgressEvent {
  id: string;
  percent: number;
  speed: string;
  eta: string;
  status: string;
  filePath: string | null;
  error: string | null;
}

export interface QueueItem {
  id: string;
  url: string;
  title: string;
  uploader: string;
  thumbnail: string | null;
  formatLabel: string;
  percent: number;
  speed: string;
  eta: string;
  status: "downloading" | "processing" | "completed" | "failed";
  filePath: string | null;
  error: string | null;
  createdAt: number;
}

export interface ConvertRequest {
  id: string;
  inputPath: string;
  outputDir: string;
  targetFormat: string;
  bitrate: string;
  trimStart: string;
  trimEnd: string;
}

export interface ConvertProgressEvent {
  id: string;
  percent: number;
  status: string;
  outputPath: string | null;
  error: string | null;
}

export interface AppUpdateInfo {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseNotes: string;
  releaseUrl: string;
  assetName: string | null;
  downloadUrl: string | null;
  assetSize: number | null;
}

export interface AppUpdateProgress {
  percent: number;
  status: string;
}

export interface DesktopSettings {
  outputDir: string;
  audioFormat: "mp3" | "m4a" | "opus" | "flac" | "wav";
  embedMetadata: boolean;
  embedThumbnail: boolean;
  sponsorBlock: boolean;
  proxyUrl: string;
  browserCookies: "" | "chrome" | "edge" | "firefox" | "brave" | "opera" | "vivaldi";
}
