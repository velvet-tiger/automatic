import { describe, expect, it } from "vitest";
import {
  CHAT_PANE_MIN,
  DEFAULT_SESSION_COLUMN_WIDTHS,
  PROJECT_COLUMN_MIN,
  SESSION_LIST_MIN,
  SIDEBAR_MAX,
  clampProjectWidth,
  clampSidebarWidth,
  parseSessionColumnWidths,
} from "./sessionColumns";

describe("clampProjectWidth", () => {
  it("keeps a width inside the project column limits", () => {
    expect(clampProjectWidth(210, 480)).toBe(210);
    expect(clampProjectWidth(40, 480)).toBe(PROJECT_COLUMN_MIN);
  });

  it("leaves the session list its minimum width", () => {
    const sidebar = 480;
    expect(clampProjectWidth(900, sidebar)).toBe(sidebar - SESSION_LIST_MIN);
  });

  it("never returns less than the project column minimum, even in a narrow sidebar", () => {
    expect(clampProjectWidth(300, 200)).toBe(PROJECT_COLUMN_MIN);
  });
});

describe("clampSidebarWidth", () => {
  it("keeps the project column and the session list inside the sidebar", () => {
    expect(clampSidebarWidth(100, 210, 1400)).toBe(210 + SESSION_LIST_MIN);
  });

  it("stops at the widest sidebar the layout allows", () => {
    expect(clampSidebarWidth(2000, 210, Number.POSITIVE_INFINITY)).toBe(SIDEBAR_MAX);
  });

  it("leaves the chat pane its minimum width in a small window", () => {
    expect(clampSidebarWidth(700, 210, 1000)).toBe(1000 - CHAT_PANE_MIN);
  });

  it("does not go below the sidebar minimum when the window is too small", () => {
    expect(clampSidebarWidth(500, 210, 300)).toBe(210 + SESSION_LIST_MIN);
  });
});

describe("parseSessionColumnWidths", () => {
  it("returns the defaults when nothing is stored", () => {
    expect(parseSessionColumnWidths(null)).toEqual(DEFAULT_SESSION_COLUMN_WIDTHS);
  });

  it("returns the defaults for text that is not JSON", () => {
    expect(parseSessionColumnWidths("{not json")).toEqual(DEFAULT_SESSION_COLUMN_WIDTHS);
  });

  it("returns the defaults for a JSON value that is not an object", () => {
    expect(parseSessionColumnWidths("42")).toEqual(DEFAULT_SESSION_COLUMN_WIDTHS);
    expect(parseSessionColumnWidths("null")).toEqual(DEFAULT_SESSION_COLUMN_WIDTHS);
  });

  it("falls back field by field when a value is not a number", () => {
    expect(parseSessionColumnWidths('{"projects":"wide","sidebar":500}')).toEqual({
      projects: DEFAULT_SESSION_COLUMN_WIDTHS.projects,
      sidebar: 500,
    });
    expect(parseSessionColumnWidths('{"projects":180}')).toEqual({
      projects: 180,
      sidebar: DEFAULT_SESSION_COLUMN_WIDTHS.sidebar,
    });
  });

  it("keeps saved widths that are inside the limits", () => {
    expect(parseSessionColumnWidths('{"projects":240,"sidebar":560}')).toEqual({ projects: 240, sidebar: 560 });
  });

  it("clamps saved widths that are outside the limits and keeps the sidebar wide enough", () => {
    const parsed = parseSessionColumnWidths('{"projects":900,"sidebar":300}');
    expect(parsed.sidebar).toBeGreaterThanOrEqual(parsed.projects + SESSION_LIST_MIN);
    expect(parsed.sidebar).toBeLessThanOrEqual(SIDEBAR_MAX);
    expect(parsed.projects).toBeGreaterThanOrEqual(PROJECT_COLUMN_MIN);
  });
});
