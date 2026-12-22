import { describe, expect, it } from "vitest";
import { cornersToBounds } from "./TableMarker";

describe("cornersToBounds", () => {
  it("boxes the four marked corners", () => {
    const b = cornersToBounds([
      { x: 0.247, y: 0.728 },
      { x: 0.376, y: 0.646 },
      { x: 0.698, y: 0.737 },
      { x: 0.656, y: 0.954 },
    ]);
    expect(b).toEqual([0.247, 0.646, 0.698, 0.954]);
  });
  it("needs four corners and a real area", () => {
    expect(cornersToBounds([{ x: 0.1, y: 0.1 }])).toBeNull();
    const dot = Array.from({ length: 4 }, () => ({ x: 0.5, y: 0.5 }));
    expect(cornersToBounds(dot)).toBeNull();
  });
  it("clamps to the frame", () => {
    const b = cornersToBounds([
      { x: -0.1, y: 0.5 },
      { x: 0.3, y: 0.4 },
      { x: 0.8, y: 0.45 },
      { x: 1.2, y: 1.1 },
    ]);
    expect(b).toEqual([0, 0.4, 1, 1]);
  });
});
