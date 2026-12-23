import { describe, it, expect } from "vitest";
import { chooseDropdownAlign, chooseDropdownSide, dropdownRoom, floatingPlacement } from "./dropdownPlacement";

const bounds = { top: 0, bottom: 800 };
const wide = { left: 0, right: 1000 };

describe("chooseDropdownSide", () => {
  it("opens below when the menu fits", () => {
    expect(chooseDropdownSide({ top: 100, bottom: 120 }, bounds, 288)).toBe("below");
  });

  it("flips above when the menu does not fit below and there is room above", () => {
    expect(chooseDropdownSide({ top: 700, bottom: 720 }, bounds, 288)).toBe("above");
  });

  it("stays below when there is less room above than below", () => {
    expect(chooseDropdownSide({ top: 20, bottom: 40 }, bounds, 900)).toBe("below");
  });

  it("counts the gap between the trigger and the menu", () => {
    // 288px of space below, but the menu plus its 4px gap needs 292px.
    expect(chooseDropdownSide({ top: 472, bottom: 512 }, bounds, 288)).toBe("above");
  });

  it("uses the scroll container's edge, not the viewport, as the bottom", () => {
    expect(chooseDropdownSide({ top: 500, bottom: 520 }, { top: 80, bottom: 600 }, 288)).toBe("above");
  });
});

describe("chooseDropdownAlign", () => {
  it("keeps the preferred edge when the menu fits from it", () => {
    expect(chooseDropdownAlign({ left: 500, right: 540 }, wide, 300, "right")).toBe("right");
  });

  it("flips to the left edge when a right-aligned menu would run past the left edge of its scroll container", () => {
    // The Agent trigger sits near the left edge of the orchestrator form. Right-aligned, a 544px
    // menu would have only 116px of room to the left, so it lines up on the left instead.
    expect(chooseDropdownAlign({ left: 184, right: 275 }, { left: 159, right: 1000 }, 544, "right")).toBe("left");
  });

  it("flips a left-aligned menu to the right edge when it would run past the right edge", () => {
    expect(chooseDropdownAlign({ left: 800, right: 840 }, wide, 300, "left")).toBe("right");
  });

  it("keeps the preferred edge when neither edge fits and the preferred one has more room", () => {
    // Right-aligned room is 150px; left-aligned room is 100px. Neither fits 544px, so right stays.
    expect(chooseDropdownAlign({ left: 100, right: 150 }, { left: 0, right: 200 }, 544, "right")).toBe("right");
  });

  it("takes the edge with more room when neither edge fits", () => {
    // Right-aligned room is 150px; left-aligned room is 200px. Neither fits 544px, so the left edge wins.
    expect(chooseDropdownAlign({ left: 100, right: 150 }, { left: 0, right: 300 }, 544, "right")).toBe("left");
  });
});

describe("dropdownRoom", () => {
  it("measures the room from the trigger to the visible edge the menu extends towards", () => {
    const anchor = { left: 184, right: 275 };
    const bounds = { left: 159, right: 1000 };
    expect(dropdownRoom(anchor, bounds, "left")).toBe(816);
    expect(dropdownRoom(anchor, bounds, "right")).toBe(116);
  });
});

describe("floatingPlacement", () => {
  const viewport = { width: 1180, height: 640 };
  const anchor = (top: number, left = 400) => ({ top, bottom: top + 30, left, right: left + 200 });

  it("keeps the menu's own height where it fits", () => {
    expect(floatingPlacement(anchor(100), viewport, { width: 200, height: 288 }, "left")).toEqual({ left: 400, top: 134, height: 288 });
  });

  it("opens above and limits the height to the room there when neither side fits", () => {
    const placed = floatingPlacement(anchor(400), viewport, { width: 200, height: 600 }, "left");
    expect(placed).toEqual({ left: 400, top: 8, height: 388 });
  });

  it("stays inside the window sideways", () => {
    expect(floatingPlacement(anchor(100, 1100), viewport, { width: 288, height: 100 }, "left").left).toBe(884);
    expect(floatingPlacement(anchor(100, 0), viewport, { width: 288, height: 100 }, "right").left).toBe(8);
  });
});
