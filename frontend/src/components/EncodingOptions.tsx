import { useEffect, useState } from "react";
import { Cpu } from "lucide-react";
import type { ExportSettings } from "../api/types";
import {
  AUDIO_BITRATE,
  QUALITY_PRESETS,
  balanceForBitrate,
  effectiveVideoBitrate,
  estimateExportBytes,
  formatEstimatedSize,
  targetBitrate,
} from "../exportQuality";

export const defaultExport: ExportSettings = {
  codec: "h264",
  encoder: "auto",
  bit_rate: 0,
};
interface Props {
  settings?: ExportSettings;
  sourceBitRate: number;
  disabled: boolean;
  onSave: (settings: ExportSettings) => void;
  /** Hide the standalone apply button when embedded in an export confirmation. */
  showApplyButton?: boolean;
  onDraftChange?: (settings: ExportSettings, valid: boolean) => void;
  /** Total output duration in seconds, used only for the size estimate. */
  duration?: number;
  hasAudio?: boolean;
  outputWidth?: number;
  outputHeight?: number;
  outputFps?: number;
}

function mbpsLabel(bits: number) {
  return String(Number((bits / 1e6).toFixed(2)));
}

function balanceLabel(balance: number) {
  if (balance <= 25) return "高压缩";
  if (balance >= 75) return "高画质";
  return "均衡";
}

export default function EncodingOptions({
  settings,
  sourceBitRate,
  disabled,
  onSave,
  showApplyButton = true,
  onDraftChange,
  duration = 0,
  hasAudio = true,
  outputWidth,
  outputHeight,
  outputFps,
}: Props) {
  const frame = {
    width: outputWidth ?? 1920,
    height: outputHeight ?? 1080,
    fps: outputFps ?? 30,
  };
  const initial = settings ?? defaultExport;
  const [draft, setDraft] = useState(initial);
  const [mbps, setMbps] = useState(
    initial.bit_rate ? String(initial.bit_rate / 1e6) : "",
  );
  const [balance, setBalance] = useState(
    initial.bit_rate
      ? balanceForBitrate(initial.codec, initial.bit_rate, frame)
      : 50,
  );
  useEffect(() => {
    const next = settings ?? defaultExport;
    setDraft(next);
    setMbps(next.bit_rate ? String(next.bit_rate / 1e6) : "");
    setBalance(
      next.bit_rate
        ? balanceForBitrate(next.codec, next.bit_rate, {
            width: outputWidth,
            height: outputHeight,
            fps: outputFps,
          })
        : 50,
    );
  }, [settings, outputWidth, outputHeight, outputFps]);
  const parsedBitrate = mbps === "" ? 0 : Math.round(Number(mbps) * 1e6);
  const valid =
    Number.isFinite(parsedBitrate) &&
    (parsedBitrate === 0 ||
      (parsedBitrate >= 500000 && parsedBitrate <= 200000000));
  const safeBitrate = valid ? parsedBitrate : 0;
  useEffect(() => {
    onDraftChange?.({ ...draft, bit_rate: safeBitrate }, valid);
  }, [draft, safeBitrate, valid, onDraftChange]);
  const effectiveBitrate = effectiveVideoBitrate(
    { bit_rate: safeBitrate },
    sourceBitRate,
  );
  const estimatedBytes = estimateExportBytes(
    duration,
    effectiveBitrate,
    hasAudio ? AUDIO_BITRATE : 0,
  );
  function chooseBalance(value: number) {
    const next = Math.min(100, Math.max(0, Math.round(value)));
    setBalance(next);
    setMbps(mbpsLabel(targetBitrate(draft.codec, next, frame)));
  }
  function changeBitrate(value: string) {
    setMbps(value);
    if (value === "") return;
    const bits = Math.round(Number(value) * 1e6);
    if (Number.isFinite(bits) && bits > 0) {
      setBalance(balanceForBitrate(draft.codec, bits, frame));
    }
  }
  function changeCodec(codec: ExportSettings["codec"]) {
    setDraft({ ...draft, codec });
    if (mbps !== "") {
      const bits = Math.round(Number(mbps) * 1e6);
      if (Number.isFinite(bits) && bits > 0) {
        setMbps(mbpsLabel(targetBitrate(codec, balance, frame)));
      }
    }
  }
  return (
    <section className="encoding-options">
      <div className="eyebrow">
        <Cpu size={12} />
        导出编码
      </div>
      <fieldset disabled={disabled}>
        <label htmlFor="codec">
          视频格式
          <select
            id="codec"
            value={draft.codec}
            onChange={(e) =>
              changeCodec(e.target.value as ExportSettings["codec"])
            }
          >
            <option value="h264">H.264 · 兼容优先</option>
            <option value="hevc">HEVC · H.265</option>
          </select>
        </label>
        <label htmlFor="encoder">
          编码方式
          <select
            id="encoder"
            value={draft.encoder}
            onChange={(e) =>
              setDraft({
                ...draft,
                encoder: e.target.value as ExportSettings["encoder"],
              })
            }
          >
            <option value="auto">VideoToolbox 优先</option>
            <option value="software">软件编码</option>
          </select>
        </label>
        <label htmlFor="quality-balance" className="quality-label">
          压缩 ↔ 画质
          <span>
            {balanceLabel(balance)} ·{" "}
            {mbpsLabel(targetBitrate(draft.codec, balance, frame))} Mbps
          </span>
        </label>
        <input
          id="quality-balance"
          className="quality-slider"
          type="range"
          min="0"
          max="100"
          step="1"
          value={balance}
          aria-label="压缩与画质平衡"
          onChange={(e) => chooseBalance(Number(e.target.value))}
        />
        <div className="quality-scale" aria-hidden="true">
          <span>更小体积</span>
          <span>均衡</span>
          <span>更高画质</span>
        </div>
        <div className="quality-presets" role="group" aria-label="画质预设">
          {QUALITY_PRESETS.map((preset) => (
            <button
              key={preset.value}
              type="button"
              className={balance === preset.value ? "current" : ""}
              aria-pressed={balance === preset.value}
              onClick={() => chooseBalance(preset.value)}
            >
              {preset.label}
            </button>
          ))}
        </div>
        <label htmlFor="bitrate">
          目标码率 <span>Mbps</span>
          <input
            id="bitrate"
            type="number"
            min="0.5"
            max="200"
            step="0.1"
            placeholder={
              sourceBitRate > 0
                ? `${(sourceBitRate / 1e6).toFixed(2)}（原片）`
                : "自动"
            }
            value={mbps}
            onChange={(e) => changeBitrate(e.target.value)}
          />
        </label>
        <p className="muted small">
          留空跟随原片码率，文件可能很大；拖动上方滑杆或填写目标码率可按体积导出。硬件不可用时整批回退软件编码；软件编码留空时使用质量模式。
        </p>
        <div className="export-estimate" aria-live="polite">
          <span>预计导出大小</span>
          <strong>
            {duration > 0 && estimatedBytes > 0
              ? `约 ${formatEstimatedSize(estimatedBytes)}`
              : "选择回合后显示"}
          </strong>
          <small>
            {parsedBitrate > 0
              ? `${mbpsLabel(parsedBitrate)} Mbps 视频${hasAudio ? " + 192 kbps 音频" : ""}`
              : sourceBitRate > 0
                ? `跟随原片 ${mbpsLabel(sourceBitRate)} Mbps`
                : "原片码率未知，按约 8 Mbps 估算"}
          </small>
        </div>
        {showApplyButton && (
          <button
            className="button ghost full"
            disabled={!valid}
            onClick={() => onSave({ ...draft, bit_rate: parsedBitrate })}
          >
            应用导出设置
          </button>
        )}
      </fieldset>
    </section>
  );
}
