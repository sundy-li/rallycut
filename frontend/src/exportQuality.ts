import type { ExportSettings } from "./api/types";

export const AUDIO_BITRATE = 192_000;

// Bits per pixel per frame at 0% (smallest) and 100% (highest quality).
// These are starting points; actual files vary with motion and content.
const BPP: Record<ExportSettings["codec"], [number, number]> = {
  h264: [0.035, 0.14],
  hevc: [0.022, 0.09],
};

export interface FrameSpec {
  width: number;
  height: number;
  fps: number;
}

export const QUALITY_PRESETS = [
  { label: "小体积", value: 15 },
  { label: "均衡", value: 50 },
  { label: "高画质", value: 90 },
] as const;

function normalizeSpec(spec?: Partial<FrameSpec>): FrameSpec {
  return {
    width: spec?.width && spec.width > 0 ? spec.width : 1920,
    height: spec?.height && spec.height > 0 ? spec.height : 1080,
    fps: spec?.fps && spec.fps > 0 ? spec.fps : 30,
  };
}

export function targetBitrate(
  codec: ExportSettings["codec"],
  balance: number,
  spec?: Partial<FrameSpec>,
): number {
  const [low, high] = BPP[codec === "hevc" ? "hevc" : "h264"];
  const b = Math.min(100, Math.max(0, Number.isFinite(balance) ? balance : 50));
  const frame = normalizeSpec(spec);
  const bpp = low * Math.pow(high / low, b / 100);
  const reference = 1920 * 1080 * 30;
  const pixelRate = frame.width * frame.height * frame.fps;
  // Sublinear scaling keeps 4K/60fps defaults practical instead of 8x 1080p.
  const bits = reference * bpp * Math.pow(pixelRate / reference, 0.75);
  const clamped = Math.min(200_000_000, Math.max(500_000, bits));
  return Math.round(clamped / 100_000) * 100_000;
}

export function balanceForBitrate(
  codec: ExportSettings["codec"],
  bitrate: number,
  spec?: Partial<FrameSpec>,
): number {
  if (!Number.isFinite(bitrate) || bitrate <= 0) return 50;
  const [low, high] = BPP[codec === "hevc" ? "hevc" : "h264"];
  const frame = normalizeSpec(spec);
  const reference = 1920 * 1080 * 30;
  const pixelRate = frame.width * frame.height * frame.fps;
  const bpp = bitrate / (reference * Math.pow(pixelRate / reference, 0.75));
  const clamped = Math.min(high, Math.max(low, bpp));
  const position = Math.log(clamped / low) / Math.log(high / low);
  return Math.min(100, Math.max(0, Math.round(position * 100)));
}

export function effectiveVideoBitrate(
  settings: Pick<ExportSettings, "bit_rate"> | undefined,
  sourceBitRate: number,
): number {
  if (settings?.bit_rate && settings.bit_rate > 0) return settings.bit_rate;
  if (sourceBitRate > 0) return sourceBitRate;
  return 8_000_000;
}

export function estimateExportBytes(
  duration: number,
  videoBitrate: number,
  audioBitrate = AUDIO_BITRATE,
): number {
  if (!Number.isFinite(duration) || duration <= 0) return 0;
  const video = Math.max(0, Number.isFinite(videoBitrate) ? videoBitrate : 0);
  const audio = Math.max(0, Number.isFinite(audioBitrate) ? audioBitrate : 0);
  // 2% accounts for MP4 container overhead; actual encoding still varies.
  return Math.round(((duration * (video + audio)) / 8) * 1.02);
}

export function formatEstimatedSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 MB";
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(2)} GB`;
  const mb = bytes / 1e6;
  if (mb >= 100) return `${Math.round(mb)} MB`;
  return `${mb.toFixed(1)} MB`;
}
