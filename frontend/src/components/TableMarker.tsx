import { useRef, useState } from "react";

interface Props {
  aspect: number;
  onSave: (bounds: number[]) => void;
  onCancel: () => void;
}

const LABELS = ["近端左角", "远端左角", "远端右角", "近端右角"];

/** Normalized [left, top, right, bottom] around the marked corners, or null for a degenerate box. */
export function cornersToBounds(points: { x: number; y: number }[]): number[] | null {
  if (points.length !== 4) return null;
  const xs = points.map((p) => p.x);
  const ys = points.map((p) => p.y);
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  const bounds = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)].map(clamp);
  return bounds[2] - bounds[0] > 0.02 && bounds[3] - bounds[1] > 0.01 ? bounds : null;
}

/** Click the four table corners on the paused frame; the box around them becomes the main table. */
export default function TableMarker({ aspect, onSave, onCancel }: Props) {
  const height = 1000 / (Number.isFinite(aspect) && aspect > 0 ? aspect : 16 / 9);
  const svg = useRef<SVGSVGElement>(null);
  const [points, setPoints] = useState<{ x: number; y: number }[]>([]);
  const bounds = cornersToBounds(points);

  function add(clientX: number, clientY: number) {
    if (points.length >= 4 || !svg.current) return;
    const matrix = svg.current.getScreenCTM();
    if (!matrix) return;
    const p = new DOMPoint(clientX, clientY).matrixTransform(matrix.inverse());
    if (p.x < 0 || p.x > 1000 || p.y < 0 || p.y > height) return;
    setPoints([...points, { x: p.x / 1000, y: p.y / height }]);
  }

  return (
    <>
      <svg
        ref={svg}
        className="table-marker"
        viewBox={`0 0 1000 ${height}`}
        preserveAspectRatio="xMidYMid meet"
        role="img"
        aria-label="标记球桌四个角"
        onPointerDown={(event) => {
          if (event.button !== 0 && event.pointerType === "mouse") return;
          event.preventDefault();
          add(event.clientX, event.clientY);
        }}
      >
        {points.length > 1 && (
          <polygon
            points={points.map((p) => `${p.x * 1000},${p.y * height}`).join(" ")}
            fill={points.length === 4 ? "rgba(255, 214, 64, 0.12)" : "none"}
            stroke="#ffd640"
            strokeWidth="2"
          />
        )}
        {bounds && (
          <rect
            x={bounds[0] * 1000}
            y={bounds[1] * height}
            width={(bounds[2] - bounds[0]) * 1000}
            height={(bounds[3] - bounds[1]) * height}
            fill="none"
            stroke="#ffd640"
            strokeWidth="1.5"
            strokeDasharray="6 5"
          />
        )}
        {points.map((p, i) => (
          <circle key={i} cx={p.x * 1000} cy={p.y * height} r="6" fill="#ffd640" />
        ))}
      </svg>
      <div className="mark-status table-marker-bar" role="status">
        {points.length < 4 ? (
          <span>
            暂停在能看清整张球桌的画面，依次点击 <b>{LABELS[points.length]}</b>（{points.length}/4）
          </span>
        ) : bounds ? (
          <span>黄色虚线框即主球桌范围，保存后重新分析生效</span>
        ) : (
          <span>四个角太近，请重新标记</span>
        )}
        <button type="button" className="text-button" disabled={!bounds} onClick={() => bounds && onSave(bounds)}>
          保存球桌
        </button>
        <button type="button" className="text-button" disabled={!points.length} onClick={() => setPoints([])}>
          重新标记
        </button>
        <button type="button" className="text-button" onClick={onCancel}>
          取消
        </button>
      </div>
    </>
  );
}
