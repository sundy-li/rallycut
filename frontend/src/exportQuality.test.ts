import { describe, expect, it } from "vitest";
import {
  AUDIO_BITRATE,
  balanceForBitrate,
  effectiveVideoBitrate,
  estimateExportBytes,
  formatEstimatedSize,
  targetBitrate,
} from "./exportQuality";

const fullHD = { width: 1920, height: 1080, fps: 30 };

describe("exportQuality", () => {
  it("maps quality balance to resolution-aware bitrate", () => {
    expect(targetBitrate("h264", 0, fullHD)).toBe(2_200_000);
    expect(targetBitrate("h264", 50, fullHD)).toBe(4_400_000);
    expect(targetBitrate("h264", 100, fullHD)).toBe(8_700_000);
    expect(targetBitrate("hevc", 50, fullHD)).toBe(2_800_000);
    expect(
      targetBitrate("hevc", 50, { width: 1280, height: 720, fps: 30 }),
    ).toBe(1_500_000);
    expect(
      targetBitrate("h264", 50, { width: 3840, height: 2160, fps: 60 }),
    ).toBe(20_700_000);
    expect(
      targetBitrate("hevc", 50, { width: 3840, height: 2160, fps: 60 }),
    ).toBe(13_200_000);
    expect(targetBitrate("h264", 50, { width: 0, height: 0, fps: 0 })).toBe(
      4_400_000,
    );
  });

  it("maps an explicit bitrate back to a slider position", () => {
    for (const codec of ["h264", "hevc"] as const) {
      for (const balance of [0, 25, 50, 75, 100]) {
        const rate = targetBitrate(codec, balance, fullHD);
        const restored = balanceForBitrate(codec, rate, fullHD);
        expect(Math.abs(restored - balance)).toBeLessThanOrEqual(2);
      }
    }
    expect(balanceForBitrate("h264", 0, fullHD)).toBe(50);
  });

  it("estimates MP4 size from video and audio bitrates", () => {
    expect(effectiveVideoBitrate({ bit_rate: 3_000_000 }, 20_000_000)).toBe(
      3_000_000,
    );
    expect(effectiveVideoBitrate({ bit_rate: 0 }, 20_000_000)).toBe(20_000_000);
    expect(effectiveVideoBitrate(undefined, 0)).toBe(8_000_000);
    const bytes = estimateExportBytes(300, 4_400_000);
    expect(bytes).toBe(
      Math.round(((300 * (4_400_000 + AUDIO_BITRATE)) / 8) * 1.02),
    );
    expect(estimateExportBytes(0, 4_400_000)).toBe(0);
    expect(formatEstimatedSize(165_000_000)).toBe("165 MB");
    expect(formatEstimatedSize(1_020_000_000)).toBe("1.02 GB");
  });
});
