import { describe, expect, it } from "vitest";
import { isOverZone } from "./useFileDrop";

const rect = { left: 100, top: 50, right: 300, bottom: 150 };

describe("isOverZone", () => {
  it("compares CSS pixels, so a physical position is scaled down first", () => {
    // (400, 200) physical is (200, 100) CSS on a 2x screen: inside.
    expect(isOverZone({ x: 400, y: 200 }, 2, rect)).toBe(true);
    // The same physical point on a 1x screen is outside.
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
