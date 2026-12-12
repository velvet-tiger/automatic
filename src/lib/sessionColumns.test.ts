import { describe, expect, it } from "vitest";
import {
  CHAT_PANE_MIN,
  DEFAULT_SESSION_COLUMN_WIDTHS,
  PROJECT_COLUMN_MAX,
  PROJECT_COLUMN_MIN,
  SESSION_LIST_MAX,
  SESSION_LIST_MIN,
  clampProjectWidth,
  clampSessionListWidth,
  parseSessionColumnWidths,
} from "./sessionColumns";

describe("clampProjectWidth", () => {
  it("keeps a width inside the project tree limits", () => {
    expect(clampProjectWidth(260)).toBe(260);
    expect(clampProjectWidth(10)).toBe(PROJECT_COLUMN_MIN);
    expect(clampProjectWidth(2000)).toBe(PROJECT_COLUMN_MAX);
  });
});

describe("clampSessionListWidth", () => {
  it("keeps a width inside the session list limits", () => {
    expect(clampSessionListWidth(300, 240, Infinity)).toBe(300);
    expect(clampSessionListWidth(10, 240, Infinity)).toBe(SESSION_LIST_MIN);
    expect(clampSessionListWidth(2000, 240, Infinity)).toBe(SESSION_LIST_MAX);
  });

  it("leaves the chat pane its minimum width in a small window", () => {
    expect(clampSessionListWidth(500, 240, 1000)).toBe(1000 - 240 - CHAT_PANE_MIN);
  });

  it("does not go below the session list minimum when the window is too small", () => {
    expect(clampSessionListWidth(500, 240, 600)).toBe(SESSION_LIST_MIN);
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
    expect(parseSessionColumnWidths(JSON.stringify({ projects: "wide", sessions: 300 }))).toEqual({
      projects: DEFAULT_SESSION_COLUMN_WIDTHS.projects,
      sessions: 300,
    });
    expect(parseSessionColumnWidths(JSON.stringify({ projects: 200, sessions: null }))).toEqual({
      projects: 200,
      sessions: DEFAULT_SESSION_COLUMN_WIDTHS.sessions,
    });
  });

  it("keeps saved widths that are inside the limits", () => {
    expect(parseSessionColumnWidths(JSON.stringify({ projects: 200, sessions: 300 }))).toEqual({ projects: 200, sessions: 300 });
  });

  it("clamps saved widths that are outside the limits", () => {
    expect(parseSessionColumnWidths(JSON.stringify({ projects: 5, sessions: 5000 }))).toEqual({
      projects: PROJECT_COLUMN_MIN,
      sessions: SESSION_LIST_MAX,
    });
  });

  it("reads the older { projects, sidebar } shape, where the session list was the sidebar less the tree", () => {
    expect(parseSessionColumnWidths(JSON.stringify({ projects: 210, sidebar: 480 }))).toEqual({ projects: 210, sessions: 270 });
  });
});
