import { describe, expect, it } from "vitest";
import {
  clampRightPanelWidth,
  DEFAULT_RIGHT_PANEL_WIDTH,
  isRightPanelShortcut,
  maxRightPanelWidth,
  MIN_MAIN_CONTENT_WIDTH,
  MIN_RIGHT_PANEL_WIDTH,
  parseRightPanelOpen,
  parseRightPanelWidth,
  shownRightPanelWidth,
  surfaceForKey,
} from "./rightPanel";

describe("clampRightPanelWidth", () => {
  it("keeps the width between the minimum and the maximum", () => {
    expect(clampRightPanelWidth(10, 800)).toBe(MIN_RIGHT_PANEL_WIDTH);
    expect(clampRightPanelWidth(900, 800)).toBe(800);
    expect(clampRightPanelWidth(400.6, 800)).toBe(401);
  });

  it("allows the minimum when the window leaves less room than that", () => {
    expect(clampRightPanelWidth(500, 100)).toBe(MIN_RIGHT_PANEL_WIDTH);
  });

  it("leaves the main content its room", () => {
    expect(maxRightPanelWidth(1400)).toBe(1400 - MIN_MAIN_CONTENT_WIDTH);
  });
});

describe("shownRightPanelWidth", () => {
  it("shows the chosen width when there is room", () => {
    expect(shownRightPanelWidth(400, 1400)).toBe(400);
  });

  it("narrows to leave the main content its minimum", () => {
    expect(shownRightPanelWidth(900, 1200)).toBe(1200 - MIN_MAIN_CONTENT_WIDTH);
  });

  it("keeps its minimum while it fits, and never takes more than all the room", () => {
    expect(shownRightPanelWidth(400, 700)).toBe(MIN_RIGHT_PANEL_WIDTH);
    expect(shownRightPanelWidth(400, 200)).toBe(200);
    expect(shownRightPanelWidth(400, -10)).toBe(0);
  });
});

describe("parseRightPanelWidth", () => {
  it("reads a saved width", () => {
    expect(parseRightPanelWidth("420")).toBe(420);
    expect(parseRightPanelWidth("420.4")).toBe(420);
  });

  it("falls back to the default for nothing, junk, or a width under the minimum", () => {
    expect(parseRightPanelWidth(null)).toBe(DEFAULT_RIGHT_PANEL_WIDTH);
    expect(parseRightPanelWidth("wide")).toBe(DEFAULT_RIGHT_PANEL_WIDTH);
    expect(parseRightPanelWidth("Infinity")).toBe(DEFAULT_RIGHT_PANEL_WIDTH);
    expect(parseRightPanelWidth(String(MIN_RIGHT_PANEL_WIDTH - 1))).toBe(DEFAULT_RIGHT_PANEL_WIDTH);
  });
});

describe("parseRightPanelOpen", () => {
  it("reads only true as open", () => {
    expect(parseRightPanelOpen("true")).toBe(true);
    expect(parseRightPanelOpen("false")).toBe(false);
    expect(parseRightPanelOpen(null)).toBe(false);
    expect(parseRightPanelOpen("yes")).toBe(false);
  });
});

describe("surfaceForKey", () => {
  const key = (k: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean }> = {}) => ({
    key: k,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    ...mods,
  });

  it("maps each letter to its surface, in either case", () => {
    expect(surfaceForKey(key("t"))?.id).toBe("terminal");
    expect(surfaceForKey(key("D"))?.id).toBe("changes");
  });

  it("ignores other keys and modified keys", () => {
    expect(surfaceForKey(key("x"))).toBeNull();
    expect(surfaceForKey(key("Enter"))).toBeNull();
    expect(surfaceForKey(key("t", { ctrlKey: true }))).toBeNull();
    expect(surfaceForKey(key("t", { metaKey: true }))).toBeNull();
    expect(surfaceForKey(key("d", { altKey: true }))).toBeNull();
  });
});

describe("isRightPanelShortcut", () => {
  const press = (mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean; repeat: boolean }>, code = "KeyB") => ({
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    code,
    ...mods,
  });

  it("is Option+Command+B on macOS", () => {
    expect(isRightPanelShortcut(press({ metaKey: true, altKey: true }), true)).toBe(true);
    expect(isRightPanelShortcut(press({ ctrlKey: true, altKey: true }), true)).toBe(false);
  });

  it("is Ctrl+Alt+B elsewhere", () => {
    expect(isRightPanelShortcut(press({ ctrlKey: true, altKey: true }), false)).toBe(true);
    expect(isRightPanelShortcut(press({ metaKey: true, altKey: true }), false)).toBe(false);
  });

  it("needs Alt, refuses extra modifiers, other keys and repeats", () => {
    expect(isRightPanelShortcut(press({ metaKey: true }), true)).toBe(false);
    expect(isRightPanelShortcut(press({ metaKey: true, altKey: true, shiftKey: true }), true)).toBe(false);
    expect(isRightPanelShortcut(press({ metaKey: true, altKey: true, ctrlKey: true }), true)).toBe(false);
    expect(isRightPanelShortcut(press({ metaKey: true, altKey: true }, "KeyN"), true)).toBe(false);
    expect(isRightPanelShortcut(press({ metaKey: true, altKey: true, repeat: true }), true)).toBe(false);
  });
});
