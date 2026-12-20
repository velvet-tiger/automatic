import { describe, expect, it } from "vitest";
import { placeRowMenu } from "./writeParts";

const viewport = { width: 1000, height: 800 };
const size = { width: 208, height: 240 };

describe("placeRowMenu", () => {
  it("opens below the trigger, lined up with its right edge", () => {
    expect(placeRowMenu({ top: 100, bottom: 124, right: 700 }, size, viewport)).toEqual({ left: 492, top: 128 });
  });

  it("flips above when it does not fit below and there is more room above", () => {
    expect(placeRowMenu({ top: 600, bottom: 624, right: 700 }, size, viewport)).toEqual({ left: 492, top: 356 });
  });

  it("stays inside the window when neither side has room", () => {
    const tall = { width: 208, height: 700 };
    expect(placeRowMenu({ top: 300, bottom: 324, right: 700 }, tall, viewport).top).toBe(92);
  });

  it("moves right when the trigger is near the left edge", () => {
    expect(placeRowMenu({ top: 100, bottom: 124, right: 50 }, size, viewport).left).toBe(8);
  });
});
