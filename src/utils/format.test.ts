import { describe, expect, it } from "vitest";
import {
  formatBytes,
  formatDuration,
  formatReleaseHighlights,
  formatTrimRange,
  isValidMediaInput,
} from "./format";

describe("format utilities", () => {
  it("formats durations cleanly", () => {
    expect(formatDuration(0)).toBe("--:--");
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3661)).toBe("1:01:01");
  });

  it("formats byte sizes cleanly", () => {
    expect(formatBytes(0)).toBe("Unknown size");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024 * 1024 * 12.5)).toBe("12.5 MB");
  });

  it("validates URLs and search queries safely", () => {
    expect(isValidMediaInput("https://youtu.be/OEIPv4vSvtA")).toBe(true);
    expect(isValidMediaInput("lofi hip hop")).toBe(true);
    expect(isValidMediaInput("a")).toBe(false);
    expect(isValidMediaInput("http://[bad-url")).toBe(false);
  });

  it("formats yt-dlp trim section expressions", () => {
    expect(formatTrimRange("", "")).toBe("");
    expect(formatTrimRange("00:15", "01:10")).toBe("*00:15-01:10");
    expect(formatTrimRange("00:30", "")).toBe("*00:30-inf");
  });

  it("extracts concise release highlights from markdown notes", () => {
    const md = "## What's New\n- Auto-update banner\n- Faster probing\n\nInstallers:\n* Windows x64";
    expect(formatReleaseHighlights(md, 3)).toEqual([
      "What's New",
      "Auto-update banner",
      "Faster probing",
    ]);
  });
});
