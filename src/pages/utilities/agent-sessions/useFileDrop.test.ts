import { describe, expect, it } from "vitest";
import { dragPositionScale, isOverZone } from "./useFileDrop";

const rect = { left: 100, top: 50, right: 300, bottom: 150 };

describe("dragPositionScale", () => {
  it("scales only on Windows, where wry reports physical pixels", () => {
    expect(dragPositionScale("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit", 2)).toBe(1);
    expect(dragPositionScale("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit", 2)).toBe(1);
    expect(dragPositionScale("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/120", 1.5)).toBe(1.5);
  });
});

describe("isOverZone", () => {
  it("divides the position by the scale before comparing", () => {
    // (400, 200) is (200, 100) CSS on a 2x Windows screen: inside.
    expect(isOverZone({ x: 400, y: 200 }, 2, rect)).toBe(true);
    // On macOS the position is already CSS pixels: outside.
    expect(isOverZone({ x: 400, y: 200 }, 1, rect)).toBe(false);
  });

  it("counts the edges as inside", () => {
    expect(isOverZone({ x: 100, y: 50 }, 1, rect)).toBe(true);
    expect(isOverZone({ x: 300, y: 150 }, 1, rect)).toBe(true);
  });

  it("is outside past any edge", () => {
    expect(isOverZone({ x: 99, y: 100 }, 1, rect)).toBe(false);
    expect(isOverZone({ x: 301, y: 100 }, 1, rect)).toBe(false);
    expect(isOverZone({ x: 200, y: 49 }, 1, rect)).toBe(false);
    expect(isOverZone({ x: 200, y: 151 }, 1, rect)).toBe(false);
  });

  it("treats a missing scale as 1", () => {
    expect(isOverZone({ x: 200, y: 100 }, 0, rect)).toBe(true);
  });
});
