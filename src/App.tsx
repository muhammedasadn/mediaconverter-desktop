import { useEffect, useMemo, useState } from "react";
import {
  ArrowUpCircle,
  AudioWaveform,
  CheckCircle2,
  Cpu,
  Download,
  ExternalLink,
  FolderOpen,
  HardDrive,
  Loader2,
  Play,
  RefreshCw,
  Scissors,
  Search,
  Settings,
  ShieldCheck,
  Sparkles,
  Trash2,
  Video,
  X,
  XCircle,
} from "lucide-react";
import { api } from "./api/tauri";
import type {
  AppUpdateInfo,
  AppUpdateProgress,
  DesktopSettings,
  EngineStatus,
  ProbeEntry,
  QueueItem,
} from "./types";
import {
  formatBytes,
  formatDuration,
  formatReleaseHighlights,
  formatTrimRange,
  isValidMediaInput,
} from "./utils/format";

type Tab = "download" | "queue" | "converter" | "settings";

const SETTINGS_KEY = "mc_desktop_settings_v1";
const HISTORY_KEY = "mc_desktop_history_v1";

const DEFAULT_SETTINGS: DesktopSettings = {
  outputDir: "",
  audioFormat: "mp3",
  embedMetadata: true,
  embedThumbnail: true,
  sponsorBlock: false,
  proxyUrl: "",
  browserCookies: "",
};

function loadSettings(): DesktopSettings {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    return raw ? { ...DEFAULT_SETTINGS, ...JSON.parse(raw) } : DEFAULT_SETTINGS;
  } catch {
    return DEFAULT_SETTINGS;
  }
}

function loadHistory(): QueueItem[] {
  try {
    const raw = localStorage.getItem(HISTORY_KEY);
    return raw ? JSON.parse(raw) : [];
  } catch {
    return [];
  }
}

export default function App() {
  const [tab, setTab] = useState<Tab>("download");
  const [settings, setSettings] = useState<DesktopSettings>(loadSettings);
  const [engine, setEngine] = useState<EngineStatus | null>(null);
  const [installingEngine, setInstallingEngine] = useState(false);
  const [installingFfmpeg, setInstallingFfmpeg] = useState(false);
  const [engineProgress, setEngineProgress] = useState<{ engine: string; percent: number; status: string } | null>(null);
  const [appUpdate, setAppUpdate] = useState<AppUpdateInfo | null>(null);
  const [checkingAppUpdate, setCheckingAppUpdate] = useState(false);
  const [installingAppUpdate, setInstallingAppUpdate] = useState(false);
  const [appUpdateProgress, setAppUpdateProgress] = useState<AppUpdateProgress | null>(null);
  const [dismissUpdateBanner, setDismissUpdateBanner] = useState(false);
  const [showUpdateNotes, setShowUpdateNotes] = useState(false);

  const [query, setQuery] = useState("");
  const [probing, setProbing] = useState(false);
  const [probeError, setProbeError] = useState<string | null>(null);
  const [results, setResults] = useState<ProbeEntry[]>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [selectedFormatId, setSelectedFormatId] = useState("best");
  const [audioOnly, setAudioOnly] = useState(false);
  const [trimStart, setTrimStart] = useState("");
  const [trimEnd, setTrimEnd] = useState("");

  const [queue, setQueue] = useState<QueueItem[]>(loadHistory);

  // Offline Converter state
  const [convInput, setConvInput] = useState("");
  const [convTarget, setConvTarget] = useState<"mp3" | "m4a" | "opus" | "flac" | "wav" | "mp4">("mp3");
  const [convBitrate, setConvBitrate] = useState<"128k" | "192k" | "256k" | "320k">("192k");
  const [convTrimStart, setConvTrimStart] = useState("");
  const [convTrimEnd, setConvTrimEnd] = useState("");
  const [converting, setConverting] = useState(false);
  const [convPercent, setConvPercent] = useState(0);
  const [convOutput, setConvOutput] = useState<string | null>(null);
  const [convError, setConvError] = useState<string | null>(null);

  const [toast, setToast] = useState<string | null>(null);

  const selectedEntry = results[selectedIndex] ?? null;
  const isImagePost = (selectedEntry?.imageUrls?.length ?? 0) > 0;

  useEffect(() => {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  }, [settings]);

  useEffect(() => {
    localStorage.setItem(HISTORY_KEY, JSON.stringify(queue.slice(0, 80)));
  }, [queue]);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const [engineRes, updateRes] = await Promise.allSettled([
          api.getEngineStatus(),
          api.checkAppUpdate(),
        ]);
        if (active && engineRes.status === "fulfilled") {
          setEngine(engineRes.value);
        }
        if (active && updateRes.status === "fulfilled") {
          setAppUpdate(updateRes.value);
        }
        if (!settings.outputDir) {
          const def = await api.defaultDownloadDir();
          if (active && def) setSettings((s) => ({ ...s, outputDir: def }));
        }
      } catch {
        // Running inside pure browser preview outside Tauri shell
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let unlistenDownload: (() => void) | undefined;
    let unlistenConvert: (() => void) | undefined;
    let unlistenEngine: (() => void) | undefined;
    let unlistenAppUpdate: (() => void) | undefined;
    (async () => {
      try {
        unlistenDownload = await api.onDownloadProgress((ev) => {
          setQueue((prev) =>
            prev.map((item) =>
              item.id === ev.id
                ? {
                    ...item,
                    percent: ev.percent,
                    speed: ev.speed,
                    eta: ev.eta,
                    status:
                      ev.status === "completed"
                        ? "completed"
                        : ev.status === "failed"
                          ? "failed"
                          : ev.status === "processing"
                            ? "processing"
                            : "downloading",
                    filePath: ev.filePath ?? item.filePath,
                    error: ev.error,
                  }
                : item,
            ),
          );
        });
        unlistenConvert = await api.onConvertProgress((ev) => {
          setConvPercent(ev.percent);
          if (ev.status === "completed" && ev.outputPath) {
            setConvOutput(ev.outputPath);
          } else if (ev.status === "failed" && ev.error) {
            setConvError(ev.error);
          }
        });
        unlistenEngine = await api.onEngineInstallProgress((ev) => {
          setEngineProgress(ev.percent >= 100 ? null : ev);
        });
        unlistenAppUpdate = await api.onAppUpdateProgress((ev) => {
          setAppUpdateProgress(ev.percent >= 100 ? null : ev);
        });
      } catch {
        // Ignored outside Tauri
      }
    })();
    return () => {
      unlistenDownload?.();
      unlistenConvert?.();
      unlistenEngine?.();
      unlistenAppUpdate?.();
    };
  }, []);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3200);
  };

  const refreshEngine = async () => {
    const status = await api.getEngineStatus();
    setEngine(status);
  };

  const handleInstallEngine = async () => {
    setInstallingEngine(true);
    try {
      await api.installYtdlpEngine();
      await refreshEngine();
      showToast("yt-dlp engine installed cleanly");
    } catch (e) {
      showToast(String(e));
    } finally {
      setInstallingEngine(false);
      setEngineProgress(null);
    }
  };

  const handleInstallFfmpeg = async () => {
    setInstallingFfmpeg(true);
    try {
      await api.installFfmpegEngine();
      await refreshEngine();
      showToast("FFmpeg & FFprobe installed cleanly");
    } catch (e) {
      showToast(String(e));
    } finally {
      setInstallingFfmpeg(false);
      setEngineProgress(null);
    }
  };

  const handleCheckAppUpdate = async () => {
    setCheckingAppUpdate(true);
    try {
      const info = await api.checkAppUpdate();
      setAppUpdate(info);
      if (info.hasUpdate) {
        setDismissUpdateBanner(false);
        showToast(`New version v${info.latestVersion} is available!`);
      } else {
        showToast(`You are on the latest version (v${info.currentVersion})`);
      }
    } catch (e) {
      showToast(`Update check failed: ${String(e)}`);
    } finally {
      setCheckingAppUpdate(false);
    }
  };

  const handleInstallAppUpdate = async () => {
    if (!appUpdate) return;
    if (!appUpdate.downloadUrl || !appUpdate.assetName) {
      await api.openExternalUrl(appUpdate.releaseUrl);
      return;
    }
    setInstallingAppUpdate(true);
    try {
      await api.installAppUpdate(appUpdate.downloadUrl, appUpdate.assetName);
      showToast(`Installer started for v${appUpdate.latestVersion}`);
    } catch (e) {
      showToast(`Update install failed: ${String(e)}`);
    } finally {
      setInstallingAppUpdate(false);
      setAppUpdateProgress(null);
    }
  };

  const hydrateEntryFormats = async (idx: number, entry: ProbeEntry) => {
    if (entry.formats.length > 0 || (entry.imageUrls?.length ?? 0) > 0) return;
    try {
      const detailed = await api.probeMedia(
        entry.url,
        settings.proxyUrl,
        settings.browserCookies,
        false,
      );
      if (detailed[0]?.formats?.length) {
        setResults((prev) =>
          prev.map((item, i) => (i === idx && item.url === entry.url ? detailed[0] : item)),
        );
      }
    } catch {
      // Best Quality still downloads directly if full format dump fails.
    }
  };

  const handleProbe = async (forceRefresh = false) => {
    if (!isValidMediaInput(query)) {
      setProbeError("Enter a valid http(s) media link or at least 2 search characters.");
      return;
    }
    setProbing(true);
    setProbeError(null);
    try {
      const data = await api.probeMedia(
        query,
        settings.proxyUrl,
        settings.browserCookies,
        forceRefresh,
      );
      setResults(data);
      setSelectedIndex(0);
      setSelectedFormatId("best");
      if (data[0]?.formats.length === 0 && (data[0]?.imageUrls?.length ?? 0) === 0) {
        void hydrateEntryFormats(0, data[0]);
      }
    } catch (e) {
      setProbeError(String(e));
    } finally {
      setProbing(false);
    }
  };

  const handleStartDownload = async () => {
    if (!selectedEntry) return;
    const outDir = settings.outputDir || (await api.defaultDownloadDir());
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    const imageUrls = selectedEntry.imageUrls ?? [];
    const label =
      imageUrls.length > 1
        ? `Photos (${imageUrls.length} images)`
        : imageUrls.length === 1
          ? "Photo (Instagram)"
          : audioOnly
            ? `Audio (${settings.audioFormat.toUpperCase()})`
            : selectedEntry.formats.find((f) => f.formatId === selectedFormatId)?.label ?? "Best Quality";

    const newItem: QueueItem = {
      id,
      url: selectedEntry.url,
      title: selectedEntry.title,
      uploader: selectedEntry.uploader,
      thumbnail: selectedEntry.thumbnail,
      formatLabel: label,
      percent: 0,
      speed: "",
      eta: "",
      status: "downloading",
      filePath: null,
      error: null,
      createdAt: Date.now(),
    };
    setQueue((prev) => [newItem, ...prev]);
    setTab("queue");

    try {
      await api.startDownload({
        id,
        url: selectedEntry.url,
        outputDir: outDir,
        formatId: selectedFormatId,
        audioOnly,
        audioFormat: settings.audioFormat,
        embedMetadata: settings.embedMetadata,
        embedThumbnail: settings.embedThumbnail,
        sponsorBlock: settings.sponsorBlock,
        trimRange: formatTrimRange(trimStart, trimEnd),
        proxyUrl: settings.proxyUrl,
        browserCookies: settings.browserCookies,
        imageUrls: imageUrls.length > 0 ? imageUrls : undefined,
      });
    } catch (e) {
      setQueue((prev) =>
        prev.map((q) => (q.id === id ? { ...q, status: "failed", error: String(e) } : q)),
      );
    }
  };

  const handleConvert = async () => {
    if (!convInput) {
      setConvError("Select an input media file first.");
      return;
    }
    setConverting(true);
    setConvError(null);
    setConvOutput(null);
    setConvPercent(0);
    const id = `conv-${Date.now()}`;
    try {
      const outPath = await api.convertFile({
        id,
        inputPath: convInput,
        outputDir: settings.outputDir,
        targetFormat: convTarget,
        bitrate: convBitrate,
        trimStart: convTrimStart,
        trimEnd: convTrimEnd,
      });
      setConvOutput(outPath);
      setConvPercent(100);
      showToast("Offline conversion complete");
    } catch (e) {
      setConvError(String(e));
    } finally {
      setConverting(false);
    }
  };

  const activeDownloadsCount = useMemo(
    () => queue.filter((q) => q.status === "downloading" || q.status === "processing").length,
    [queue],
  );

  const visibleFormats = useMemo(() => {
    if (!selectedEntry) return [];
    return selectedEntry.formats
      .filter((f) => (audioOnly ? !f.hasVideo : f.hasVideo))
      .slice(0, 14);
  }, [selectedEntry, audioOnly]);

  return (
    <div className="ambient-bg flex h-screen w-screen overflow-hidden text-zinc-100 select-none">
      {/* Sidebar */}
      <aside className="glass-panel flex w-64 shrink-0 flex-col justify-between p-5">
        <div className="space-y-6">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-amber-500/15 border border-amber-400/30 text-amber-400">
              <Sparkles className="h-5 w-5" />
            </div>
            <div>
              <h1 className="text-base font-semibold tracking-tight">Media Converter</h1>
              <div className="flex items-center gap-2">
                <p className="text-xs text-zinc-400">
                  Desktop Studio · v{appUpdate?.currentVersion ?? "1.3.0"}
                </p>
                {appUpdate?.hasUpdate && (
                  <button
                    onClick={() => setDismissUpdateBanner(false)}
                    className="rounded-full bg-emerald-500/20 border border-emerald-400/40 px-2 py-0.5 text-[10px] font-semibold text-emerald-300 hover:bg-emerald-500/30 transition"
                    title="Show available app update"
                  >
                    v{appUpdate.latestVersion}
                  </button>
                )}
              </div>
            </div>
          </div>

          <nav className="space-y-1.5">
            {(
              [
                ["download", "Download & Search", Download],
                ["queue", `Queue (${activeDownloadsCount})`, Play],
                ["converter", "Offline Converter", AudioWaveform],
                ["settings", "Settings & Engines", Settings],
              ] as const
            ).map(([key, label, Icon]) => {
              const active = tab === key;
              return (
                <button
                  key={key}
                  onClick={() => setTab(key)}
                  className={`flex w-full items-center gap-3 rounded-xl px-3.5 py-2.5 text-sm font-medium transition-all duration-150 ${
                    active
                      ? "bg-amber-500/15 text-amber-300 border border-amber-400/30"
                      : "text-zinc-400 hover:bg-white/5 hover:text-zinc-100 border border-transparent"
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  <span>{label}</span>
                </button>
              );
            })}
          </nav>
        </div>

        {/* Engine mini status */}
        <div className="glass-card rounded-2xl p-3.5 text-xs space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-zinc-400 flex items-center gap-1.5">
              <Cpu className="h-3.5 w-3.5" /> Engine Status
            </span>
            <button
              onClick={refreshEngine}
              className="text-zinc-400 hover:text-zinc-100 transition"
              title="Refresh engine status"
            >
              <RefreshCw className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="flex items-center justify-between">
            <span>yt-dlp</span>
            <span className={engine?.ytdlpInstalled ? "text-emerald-400" : "text-rose-400"}>
              {engine?.ytdlpInstalled ? engine.ytdlpVersion ?? "Ready" : "Not installed"}
            </span>
          </div>
          <div className="flex items-center justify-between">
            <span>FFmpeg</span>
            <span className={engine?.ffmpegInstalled ? "text-emerald-400" : "text-amber-400"}>
              {engine?.ffmpegInstalled ? "Ready" : "Not installed"}
            </span>
          </div>
          {engineProgress && (
            <div className="space-y-1 pt-1">
              <div className="flex justify-between text-[11px] text-zinc-300">
                <span className="truncate">{engineProgress.status}</span>
                <span>{engineProgress.percent.toFixed(0)}%</span>
              </div>
              <div className="h-1 w-full rounded-full bg-white/10 overflow-hidden">
                <div
                  className="h-full bg-amber-400 transition-all"
                  style={{ width: `${engineProgress.percent}%` }}
                />
              </div>
            </div>
          )}
          {!engine?.ytdlpInstalled && (
            <button
              onClick={handleInstallEngine}
              disabled={installingEngine || installingFfmpeg}
              className="mt-1 w-full rounded-lg bg-amber-500 px-3 py-1.5 font-medium text-zinc-950 hover:bg-amber-400 transition disabled:opacity-60"
            >
              {installingEngine ? "Downloading yt-dlp..." : "Install yt-dlp Now"}
            </button>
          )}
          {engine && !engine.ffmpegInstalled && (
            <button
              onClick={handleInstallFfmpeg}
              disabled={installingEngine || installingFfmpeg}
              className="mt-1 w-full rounded-lg border border-amber-400/40 bg-amber-500/15 px-3 py-1.5 font-medium text-amber-200 hover:bg-amber-500/25 transition disabled:opacity-60"
            >
              {installingFfmpeg ? "Installing FFmpeg..." : "Install FFmpeg Now"}
            </button>
          )}
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-6 lg:p-8 space-y-6 select-text">
        {toast && (
          <div className="fixed bottom-5 right-5 z-50 glass-panel rounded-xl px-4 py-2.5 text-sm text-amber-200 border border-amber-400/30">
            {toast}
          </div>
        )}

        {appUpdate?.hasUpdate && !dismissUpdateBanner && (
          <div className="mx-auto max-w-4xl glass-panel rounded-2xl p-4 border border-emerald-400/30 bg-emerald-500/10 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-3">
                <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-emerald-500/20 text-emerald-300 border border-emerald-400/30">
                  <ArrowUpCircle className="h-5 w-5" />
                </div>
                <div>
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="text-sm font-semibold text-zinc-100">
                      Update Available: v{appUpdate.latestVersion}
                    </span>
                    <span className="rounded-full bg-white/10 px-2 py-0.5 text-[11px] text-zinc-300">
                      Current v{appUpdate.currentVersion}
                    </span>
                    {appUpdate.assetSize ? (
                      <span className="text-xs text-zinc-400">
                        · {formatBytes(appUpdate.assetSize)}
                      </span>
                    ) : null}
                  </div>
                  <p className="text-xs text-zinc-300 mt-0.5">
                    New desktop features & fixes from GitHub Releases are ready to install.
                  </p>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {appUpdate.releaseNotes && (
                  <button
                    onClick={() => setShowUpdateNotes((v) => !v)}
                    className="rounded-xl glass-card px-3 py-1.5 text-xs text-zinc-200 hover:bg-white/10 transition"
                  >
                    {showUpdateNotes ? "Hide Notes" : "What's New"}
                  </button>
                )}
                <button
                  onClick={() => api.openExternalUrl(appUpdate.releaseUrl)}
                  className="rounded-xl glass-card px-3 py-1.5 text-xs text-zinc-200 hover:bg-white/10 transition flex items-center gap-1.5"
                >
                  <ExternalLink className="h-3.5 w-3.5" /> GitHub
                </button>
                <button
                  onClick={handleInstallAppUpdate}
                  disabled={installingAppUpdate}
                  className="rounded-xl bg-emerald-500 px-3.5 py-1.5 text-xs font-semibold text-zinc-950 hover:bg-emerald-400 transition disabled:opacity-60 flex items-center gap-1.5"
                >
                  {installingAppUpdate ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Download className="h-3.5 w-3.5" />
                  )}
                  {installingAppUpdate
                    ? "Downloading..."
                    : appUpdate.downloadUrl
                      ? "Install Update"
                      : "Download Release"}
                </button>
                <button
                  onClick={() => setDismissUpdateBanner(true)}
                  className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/10 hover:text-zinc-100 transition"
                  title="Dismiss update notice"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>

            {appUpdateProgress && (
              <div className="space-y-1">
                <div className="flex justify-between text-xs text-emerald-200">
                  <span>{appUpdateProgress.status}</span>
                  <span>{appUpdateProgress.percent.toFixed(0)}%</span>
                </div>
                <div className="h-1.5 w-full rounded-full bg-white/10 overflow-hidden">
                  <div
                    className="h-full bg-emerald-400 transition-all"
                    style={{ width: `${appUpdateProgress.percent}%` }}
                  />
                </div>
              </div>
            )}

            {showUpdateNotes && appUpdate.releaseNotes && (
              <ul className="rounded-xl bg-black/25 border border-white/10 p-3 space-y-1 text-xs text-zinc-300">
                {formatReleaseHighlights(appUpdate.releaseNotes).map((line, i) => (
                  <li key={i}>• {line}</li>
                ))}
              </ul>
            )}
          </div>
        )}

        {tab === "download" && (
          <div className="mx-auto max-w-4xl space-y-6">
            <div>
              <h2 className="text-2xl font-semibold tracking-tight">Download or Search Media</h2>
              <p className="text-sm text-zinc-400 mt-1">
                Paste any video/playlist link from 1,500+ sites or type search keywords. Cached probes return instantly.
              </p>
            </div>

            <div className="glass-panel rounded-2xl p-3 flex items-center gap-3">
              <Search className="h-5 w-5 text-zinc-400 ml-2 shrink-0" />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && handleProbe(false)}
                placeholder="Paste https://youtu.be/... link or search keywords..."
                className="flex-1 bg-transparent text-sm outline-none placeholder:text-zinc-500"
              />
              {results.length > 0 && (
                <button
                  onClick={() => handleProbe(true)}
                  disabled={probing}
                  className="rounded-xl px-3 py-2 text-xs text-zinc-300 hover:bg-white/10 transition"
                  title="Force fresh metadata lookup"
                >
                  <RefreshCw className={`h-4 w-4 ${probing ? "animate-spin" : ""}`} />
                </button>
              )}
              <button
                onClick={() => handleProbe(false)}
                disabled={probing}
                className="flex items-center gap-2 rounded-xl bg-amber-500 px-5 py-2.5 text-sm font-semibold text-zinc-950 hover:bg-amber-400 active:scale-95 transition disabled:opacity-60"
              >
                {probing ? <Loader2 className="h-4 w-4 animate-spin" /> : <Search className="h-4 w-4" />}
                <span>{probing ? "Reading..." : "Fetch"}</span>
              </button>
            </div>

            {probeError && (
              <div className="rounded-2xl border border-rose-500/30 bg-rose-500/10 p-4 text-sm text-rose-200 flex items-start gap-3">
                <XCircle className="h-5 w-5 shrink-0 text-rose-400 mt-0.5" />
                <span>{probeError}</span>
              </div>
            )}

            {results.length > 1 && (
              <div className="flex gap-2 overflow-x-auto pb-1">
                {results.map((item, idx) => (
                  <button
                    key={item.url}
                    onClick={() => {
                      setSelectedIndex(idx);
                      setSelectedFormatId("best");
                      void hydrateEntryFormats(idx, item);
                    }}
                    className={`shrink-0 rounded-xl px-3.5 py-2 text-xs font-medium border transition ${
                      idx === selectedIndex
                        ? "bg-amber-500/15 border-amber-400/40 text-amber-200"
                        : "glass-card text-zinc-300 hover:bg-white/10"
                    }`}
                  >
                    {idx + 1}. {item.title.slice(0, 34)}
                  </button>
                ))}
              </div>
            )}

            {selectedEntry && (
              <div className="glass-panel rounded-3xl p-6 space-y-6">
                <div className="flex flex-col sm:flex-row gap-5">
                  {selectedEntry.thumbnail ? (
                    <img
                      src={selectedEntry.thumbnail}
                      alt={selectedEntry.title}
                      className="h-36 w-64 rounded-2xl object-cover border border-white/10 shrink-0"
                    />
                  ) : (
                    <div className="h-36 w-64 rounded-2xl glass-card flex items-center justify-center shrink-0">
                      <Video className="h-8 w-8 text-zinc-500" />
                    </div>
                  )}
                  <div className="flex-1 space-y-2">
                    <h3 className="text-lg font-semibold leading-snug">{selectedEntry.title}</h3>
                    <p className="text-sm text-zinc-400">
                      {isImagePost
                        ? `${selectedEntry.uploader ? `@${selectedEntry.uploader} · ` : ""}${
                            (selectedEntry.imageUrls?.length ?? 0) > 1
                              ? `Carousel · ${selectedEntry.imageUrls?.length} photos`
                              : "Instagram Photo"
                          }`
                        : `${selectedEntry.uploader || "Direct media"} · Duration: ${formatDuration(selectedEntry.durationSeconds)}`}
                    </p>
                    {!isImagePost && (
                      <div className="flex flex-wrap gap-2 pt-2">
                        <button
                          onClick={() => {
                            setAudioOnly(false);
                            setSelectedFormatId("best");
                          }}
                          className={`rounded-xl px-3.5 py-1.5 text-xs font-medium border transition ${
                            !audioOnly
                              ? "bg-amber-500 text-zinc-950 border-amber-400"
                              : "glass-card text-zinc-300"
                          }`}
                        >
                          Video + Audio
                        </button>
                        <button
                          onClick={() => {
                            setAudioOnly(true);
                            setSelectedFormatId("best");
                          }}
                          className={`rounded-xl px-3.5 py-1.5 text-xs font-medium border transition ${
                            audioOnly
                              ? "bg-amber-500 text-zinc-950 border-amber-400"
                              : "glass-card text-zinc-300"
                          }`}
                        >
                          Audio Only ({settings.audioFormat.toUpperCase()})
                        </button>
                      </div>
                    )}
                  </div>
                </div>

                {isImagePost ? (
                  <div className="space-y-4">
                    <label className="text-xs font-medium uppercase tracking-wider text-zinc-400">
                      Detected Photos ({selectedEntry.imageUrls?.length ?? 0})
                    </label>
                    <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-3 max-h-64 overflow-y-auto pr-1">
                      {(selectedEntry.imageUrls ?? []).map((imgUrl, i) => (
                        <div
                          key={imgUrl}
                          className="relative overflow-hidden rounded-xl border border-white/10 bg-white/5 aspect-square"
                        >
                          <img
                            src={imgUrl}
                            alt={`Photo ${i + 1}`}
                            className="h-full w-full object-cover"
                            loading="lazy"
                          />
                          <span className="absolute bottom-1.5 right-1.5 rounded-md bg-black/70 px-1.5 py-0.5 text-[10px] font-medium text-zinc-200">
                            #{i + 1}
                          </span>
                        </div>
                      ))}
                    </div>
                    <div className="flex items-center justify-between gap-4 pt-2 border-t border-white/10">
                      <span className="text-xs text-zinc-400">
                        Downloads original high-resolution photos directly in parallel (HTTPS CDN verified).
                      </span>
                      <button
                        onClick={handleStartDownload}
                        className="flex shrink-0 items-center justify-center gap-2 rounded-xl bg-amber-500 px-6 py-3 text-sm font-semibold text-zinc-950 hover:bg-amber-400 active:scale-95 transition"
                      >
                        <Download className="h-4 w-4" />
                        <span>
                          {(selectedEntry.imageUrls?.length ?? 0) > 1
                            ? `Download All ${selectedEntry.imageUrls?.length} Photos`
                            : "Download Photo"}
                        </span>
                      </button>
                    </div>
                  </div>
                ) : (
                  <>
                    {/* Format Ladder */}
                    <div className="space-y-2">
                      <label className="text-xs font-medium uppercase tracking-wider text-zinc-400">
                        Quality & Format
                      </label>
                      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5 max-h-52 overflow-y-auto pr-1">
                        <button
                          onClick={() => setSelectedFormatId("best")}
                          className={`text-left rounded-xl p-3 border transition ${
                            selectedFormatId === "best"
                              ? "bg-amber-500/15 border-amber-400/50 text-amber-200"
                              : "glass-card hover:bg-white/10"
                          }`}
                        >
                          <div className="text-sm font-semibold">Best Available</div>
                          <div className="text-xs text-zinc-400">Auto-select highest stream</div>
                        </button>
                        {visibleFormats.map((fmt) => (
                          <button
                            key={fmt.formatId}
                            onClick={() => setSelectedFormatId(fmt.formatId)}
                            className={`text-left rounded-xl p-3 border transition ${
                              selectedFormatId === fmt.formatId
                                ? "bg-amber-500/15 border-amber-400/50 text-amber-200"
                                : "glass-card hover:bg-white/10"
                            }`}
                          >
                            <div className="text-sm font-medium truncate">{fmt.label}</div>
                            <div className="text-xs text-zinc-400">
                              {formatBytes(fmt.filesizeBytes)} · id: {fmt.formatId}
                            </div>
                          </button>
                        ))}
                      </div>
                    </div>

                    {/* Optional Trim + Action */}
                    <div className="flex flex-col sm:flex-row items-stretch sm:items-end justify-between gap-4 pt-2 border-t border-white/10">
                      <div className="flex items-center gap-2.5">
                        <Scissors className="h-4 w-4 text-zinc-400" />
                        <input
                          value={trimStart}
                          onChange={(e) => setTrimStart(e.target.value)}
                          placeholder="Start (e.g. 00:15)"
                          className="w-32 rounded-xl glass-card px-3 py-2 text-xs outline-none focus:border-amber-400/50"
                        />
                        <span className="text-zinc-500 text-xs">to</span>
                        <input
                          value={trimEnd}
                          onChange={(e) => setTrimEnd(e.target.value)}
                          placeholder="End (e.g. 01:30)"
                          className="w-32 rounded-xl glass-card px-3 py-2 text-xs outline-none focus:border-amber-400/50"
                        />
                      </div>
                      <button
                        onClick={handleStartDownload}
                        className="flex items-center justify-center gap-2 rounded-xl bg-amber-500 px-6 py-3 text-sm font-semibold text-zinc-950 hover:bg-amber-400 active:scale-95 transition"
                      >
                        <Download className="h-4 w-4" />
                        <span>Download Now</span>
                      </button>
                    </div>
                  </>
                )}
              </div>
            )}
          </div>
        )}

        {tab === "queue" && (
          <div className="mx-auto max-w-4xl space-y-5">
            <div className="flex items-center justify-between">
              <div>
                <h2 className="text-2xl font-semibold tracking-tight">Download Queue & History</h2>
                <p className="text-sm text-zinc-400 mt-1">Real-time transfer telemetry and saved files.</p>
              </div>
              {queue.length > 0 && (
                <button
                  onClick={() =>
                    setQueue((prev) =>
                      prev.filter((q) => q.status === "downloading" || q.status === "processing"),
                    )
                  }
                  className="flex items-center gap-1.5 rounded-xl glass-card px-3.5 py-2 text-xs text-zinc-300 hover:bg-white/10"
                >
                  <Trash2 className="h-3.5 w-3.5" /> Clear Finished
                </button>
              )}
            </div>

            {queue.length === 0 ? (
              <div className="glass-panel rounded-3xl p-12 text-center text-zinc-400 text-sm">
                No downloads yet. Paste a link in Download & Search to begin.
              </div>
            ) : (
              <div className="space-y-3">
                {queue.map((item) => (
                  <div key={item.id} className="glass-panel rounded-2xl p-4 space-y-3">
                    <div className="flex items-start justify-between gap-4">
                      <div>
                        <h4 className="font-medium text-sm">{item.title}</h4>
                        <p className="text-xs text-zinc-400 mt-0.5">
                          {item.formatLabel} ·{" "}
                          {item.status === "completed"
                            ? "Completed"
                            : item.status === "failed"
                              ? `Failed: ${item.error ?? "Unknown error"}`
                              : item.status === "processing"
                                ? "Merging / Processing..."
                                : `${item.percent.toFixed(1)}% · ${item.speed || "Connecting"} ${
                                    item.eta ? `· ETA ${item.eta}` : ""
                                  }`}
                        </p>
                      </div>
                      <div className="flex items-center gap-2 shrink-0">
                        {(item.status === "downloading" || item.status === "processing") && (
                          <button
                            onClick={() => api.cancelDownload(item.id)}
                            className="rounded-lg bg-rose-500/15 border border-rose-400/30 px-3 py-1.5 text-xs text-rose-300 hover:bg-rose-500/25"
                          >
                            Stop
                          </button>
                        )}
                        {item.status === "completed" && item.filePath && (
                          <>
                            <button
                              onClick={() => api.openSavedFile(item.filePath!)}
                              className="rounded-lg bg-emerald-500/15 border border-emerald-400/30 px-3 py-1.5 text-xs text-emerald-300 hover:bg-emerald-500/25"
                            >
                              Open
                            </button>
                            <button
                              onClick={() => api.revealInFolder(item.filePath!)}
                              className="rounded-lg glass-card px-3 py-1.5 text-xs text-zinc-300 hover:bg-white/10"
                            >
                              Show Folder
                            </button>
                          </>
                        )}
                      </div>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/10">
                      <div
                        className={`h-full transition-all duration-200 ${
                          item.status === "failed"
                            ? "bg-rose-500"
                            : item.status === "completed"
                              ? "bg-emerald-400"
                              : "bg-amber-400"
                        }`}
                        style={{ width: `${item.status === "completed" ? 100 : item.percent}%` }}
                      />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {tab === "converter" && (
          <div className="mx-auto max-w-3xl space-y-6">
            <div>
              <h2 className="text-2xl font-semibold tracking-tight">100% Offline Media Converter</h2>
              <p className="text-sm text-zinc-400 mt-1">
                Convert local video or audio files completely offline with bundled/system FFmpeg.
              </p>
            </div>

            <div className="glass-panel rounded-3xl p-6 space-y-5">
              <div className="flex items-center gap-3">
                <input
                  value={convInput}
                  readOnly
                  placeholder="Pick a local video or audio file..."
                  className="flex-1 rounded-xl glass-card px-3.5 py-2.5 text-sm text-zinc-200 outline-none"
                />
                <button
                  onClick={async () => {
                    const picked = await api.pickMediaFile();
                    if (picked) setConvInput(picked);
                  }}
                  className="flex items-center gap-2 rounded-xl glass-card px-4 py-2.5 text-sm font-medium hover:bg-white/10 transition"
                >
                  <FolderOpen className="h-4 w-4 text-amber-400" />
                  <span>Browse File</span>
                </button>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
                <div>
                  <label className="text-xs text-zinc-400 block mb-1.5">Target Format</label>
                  <select
                    value={convTarget}
                    onChange={(e) => setConvTarget(e.target.value as typeof convTarget)}
                    className="w-full rounded-xl bg-zinc-900 border border-white/10 px-3 py-2 text-sm outline-none"
                  >
                    <option value="mp3">MP3 Audio</option>
                    <option value="m4a">M4A (AAC)</option>
                    <option value="opus">OPUS Audio</option>
                    <option value="flac">FLAC Lossless</option>
                    <option value="wav">WAV Uncompressed</option>
                    <option value="mp4">MP4 Video (H.264)</option>
                  </select>
                </div>
                <div>
                  <label className="text-xs text-zinc-400 block mb-1.5">Audio Bitrate</label>
                  <select
                    value={convBitrate}
                    onChange={(e) => setConvBitrate(e.target.value as typeof convBitrate)}
                    className="w-full rounded-xl bg-zinc-900 border border-white/10 px-3 py-2 text-sm outline-none"
                  >
                    <option value="128k">128 kbps</option>
                    <option value="192k">192 kbps</option>
                    <option value="256k">256 kbps</option>
                    <option value="320k">320 kbps</option>
                  </select>
                </div>
                <div>
                  <label className="text-xs text-zinc-400 block mb-1.5">Trim Start</label>
                  <input
                    value={convTrimStart}
                    onChange={(e) => setConvTrimStart(e.target.value)}
                    placeholder="00:00"
                    className="w-full rounded-xl glass-card px-3 py-2 text-sm outline-none"
                  />
                </div>
                <div>
                  <label className="text-xs text-zinc-400 block mb-1.5">Trim End</label>
                  <input
                    value={convTrimEnd}
                    onChange={(e) => setConvTrimEnd(e.target.value)}
                    placeholder="Optional"
                    className="w-full rounded-xl glass-card px-3 py-2 text-sm outline-none"
                  />
                </div>
              </div>

              {converting && (
                <div className="space-y-2">
                  <div className="flex justify-between text-xs text-zinc-300">
                    <span>Converting locally via FFmpeg...</span>
                    <span>{convPercent.toFixed(1)}%</span>
                  </div>
                  <div className="h-1.5 w-full rounded-full bg-white/10 overflow-hidden">
                    <div
                      className="h-full bg-amber-400 transition-all"
                      style={{ width: `${convPercent}%` }}
                    />
                  </div>
                </div>
              )}

              {convError && (
                <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 p-3 text-xs text-rose-200">
                  {convError}
                </div>
              )}

              {convOutput && (
                <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3 flex items-center justify-between gap-3 text-xs text-emerald-200">
                  <span className="truncate flex items-center gap-2">
                    <CheckCircle2 className="h-4 w-4 text-emerald-400 shrink-0" /> Saved: {convOutput}
                  </span>
                  <button
                    onClick={() => api.revealInFolder(convOutput)}
                    className="shrink-0 rounded-lg bg-emerald-500/20 px-3 py-1.5 font-medium hover:bg-emerald-500/30"
                  >
                    Open Folder
                  </button>
                </div>
              )}

              <button
                onClick={handleConvert}
                disabled={converting || !convInput}
                className="w-full flex items-center justify-center gap-2 rounded-xl bg-amber-500 py-3 text-sm font-semibold text-zinc-950 hover:bg-amber-400 active:scale-[0.99] transition disabled:opacity-50"
              >
                {converting ? <Loader2 className="h-4 w-4 animate-spin" /> : <AudioWaveform className="h-4 w-4" />}
                <span>{converting ? "Converting..." : "Convert Locally"}</span>
              </button>
            </div>
          </div>
        )}

        {tab === "settings" && (
          <div className="mx-auto max-w-3xl space-y-6">
            <div>
              <h2 className="text-2xl font-semibold tracking-tight">Settings, Network & Engines</h2>
              <p className="text-sm text-zinc-400 mt-1">
                Configure output folders, proxy routing, browser cookies, and local engine binaries.
              </p>
            </div>

            <div className="glass-panel rounded-3xl p-6 space-y-5 text-sm">
              <div className="space-y-2">
                <label className="text-xs font-medium uppercase tracking-wider text-zinc-400 flex items-center gap-1.5">
                  <HardDrive className="h-3.5 w-3.5" /> Download Output Directory
                </label>
                <div className="flex gap-2">
                  <input
                    value={settings.outputDir}
                    onChange={(e) => setSettings({ ...settings, outputDir: e.target.value })}
                    className="flex-1 rounded-xl glass-card px-3.5 py-2 text-sm outline-none"
                  />
                  <button
                    onClick={async () => {
                      const folder = await api.pickFolder();
                      if (folder) setSettings({ ...settings, outputDir: folder });
                    }}
                    className="rounded-xl glass-card px-4 py-2 text-xs font-medium hover:bg-white/10"
                  >
                    Browse
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label className="text-xs text-zinc-400 block mb-1.5">Default Audio Format</label>
                  <select
                    value={settings.audioFormat}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        audioFormat: e.target.value as DesktopSettings["audioFormat"],
                      })
                    }
                    className="w-full rounded-xl bg-zinc-900 border border-white/10 px-3 py-2 outline-none"
                  >
                    <option value="mp3">MP3</option>
                    <option value="m4a">M4A</option>
                    <option value="opus">OPUS</option>
                    <option value="flac">FLAC</option>
                    <option value="wav">WAV</option>
                  </select>
                </div>
                <div>
                  <label className="text-xs text-zinc-400 block mb-1.5">Cookies From Browser</label>
                  <select
                    value={settings.browserCookies}
                    onChange={(e) =>
                      setSettings({
                        ...settings,
                        browserCookies: e.target.value as DesktopSettings["browserCookies"],
                      })
                    }
                    className="w-full rounded-xl bg-zinc-900 border border-white/10 px-3 py-2 outline-none"
                  >
                    <option value="">None (anonymous)</option>
                    <option value="chrome">Google Chrome</option>
                    <option value="edge">Microsoft Edge</option>
                    <option value="firefox">Mozilla Firefox</option>
                    <option value="brave">Brave</option>
                  </select>
                </div>
              </div>

              <div>
                <label className="text-xs text-zinc-400 block mb-1.5">HTTP / SOCKS5 Proxy URL (Optional)</label>
                <input
                  value={settings.proxyUrl}
                  onChange={(e) => setSettings({ ...settings, proxyUrl: e.target.value })}
                  placeholder="http://127.0.0.1:7890 or socks5://127.0.0.1:1080"
                  className="w-full rounded-xl glass-card px-3.5 py-2 outline-none"
                />
              </div>

              <div className="flex flex-wrap gap-4 pt-1">
                {(
                  [
                    ["embedMetadata", "Embed Metadata"],
                    ["embedThumbnail", "Embed Cover Art"],
                    ["sponsorBlock", "SponsorBlock Skip"],
                  ] as const
                ).map(([field, label]) => (
                  <label key={field} className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={settings[field]}
                      onChange={(e) => setSettings({ ...settings, [field]: e.target.checked })}
                      className="accent-amber-500 h-4 w-4"
                    />
                    {label}
                  </label>
                ))}
              </div>

              <div className="border-t border-white/10 pt-4 flex flex-wrap items-center justify-between gap-3">
                <div className="text-xs text-zinc-400 flex items-center gap-2">
                  <ShieldCheck className="h-4 w-4 text-emerald-400" />
                  <span>Binary directory: {engine?.binDir ?? "AppLocalData/bin"}</span>
                </div>
                <div className="flex gap-2">
                  <button
                    onClick={async () => {
                      await api.clearProbeCache();
                      showToast("Probe cache cleared");
                    }}
                    className="rounded-xl glass-card px-3.5 py-2 text-xs hover:bg-white/10"
                  >
                    Clear Probe Cache
                  </button>
                  <button
                    onClick={handleInstallFfmpeg}
                    disabled={installingEngine || installingFfmpeg}
                    className="rounded-xl border border-amber-400/40 bg-amber-500/15 px-4 py-2 text-xs font-semibold text-amber-200 hover:bg-amber-500/25 disabled:opacity-60"
                  >
                    {installingFfmpeg ? "Installing FFmpeg..." : engine?.ffmpegInstalled ? "Reinstall FFmpeg" : "Install FFmpeg"}
                  </button>
                  <button
                    onClick={handleInstallEngine}
                    disabled={installingEngine || installingFfmpeg}
                    className="rounded-xl bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-amber-400 disabled:opacity-60"
                  >
                    {installingEngine ? "Updating yt-dlp..." : "Install / Update yt-dlp"}
                  </button>
                </div>
              </div>
            </div>

            {/* App Updates & GitHub Releases */}
            <div className="glass-panel rounded-2xl p-6 space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h3 className="text-base font-semibold flex items-center gap-2">
                    <ArrowUpCircle className="h-4 w-4 text-emerald-400" />
                    Application Updates (GitHub Releases)
                  </h3>
                  <p className="text-xs text-zinc-400 mt-0.5">
                    Installed version <span className="text-zinc-200 font-medium">v{appUpdate?.currentVersion ?? "1.3.0"}</span>
                    {appUpdate
                      ? appUpdate.hasUpdate
                        ? ` · New release v${appUpdate.latestVersion} available`
                        : ` · Up to date with v${appUpdate.latestVersion}`
                      : " · Automatic check runs on startup"}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    onClick={handleCheckAppUpdate}
                    disabled={checkingAppUpdate || installingAppUpdate}
                    className="rounded-xl glass-card px-3.5 py-2 text-xs font-medium hover:bg-white/10 disabled:opacity-60 flex items-center gap-1.5"
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${checkingAppUpdate ? "animate-spin" : ""}`} />
                    {checkingAppUpdate ? "Checking..." : "Check for App Updates"}
                  </button>
                  {appUpdate?.hasUpdate && (
                    <button
                      onClick={handleInstallAppUpdate}
                      disabled={installingAppUpdate}
                      className="rounded-xl bg-emerald-500 px-4 py-2 text-xs font-semibold text-zinc-950 hover:bg-emerald-400 disabled:opacity-60 flex items-center gap-1.5"
                    >
                      <Download className="h-3.5 w-3.5" />
                      {installingAppUpdate ? "Installing..." : `Install v${appUpdate.latestVersion}`}
                    </button>
                  )}
                </div>
              </div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
