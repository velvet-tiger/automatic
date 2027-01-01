import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  areaToOpen,
  LAST_AREAS_STORAGE_KEY,
  lastAreaFor,
  loadLastAreas,
  parseLastAreas,
  saveLastArea,
  shownArea,
  withLastArea,
} from "./projectAreas";

describe("parseLastAreas", () => {
  let warn: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  });
  afterEach(() => warn.mockRestore());

  it("reads saved areas and drops values that are not areas", () => {
    expect(parseLastAreas('{"key-a":"sessions","key-b":"settings","key-c":"chat","key-d":3,"key-e":"servers","key-f":"pulls","key-g":"git"}')).toEqual({
      "key-a": "sessions",
      "key-b": "settings",
      "key-e": "servers",
      "key-f": "pulls",
      "key-g": "git",
    });
    expect(warn).not.toHaveBeenCalled();
  });

  it("gives an empty map when nothing is saved", () => {
    expect(parseLastAreas(null)).toEqual({});
    expect(warn).not.toHaveBeenCalled();
  });

  it("logs and gives an empty map for text that is not a JSON object", () => {
    expect(parseLastAreas("{not json")).toEqual({});
    expect(parseLastAreas('["sessions"]')).toEqual({});
    expect(parseLastAreas("null")).toEqual({});
    expect(warn).toHaveBeenCalledTimes(3);
  });
});

describe("lastAreaFor", () => {
  it("opens a project on its last area", () => {
    expect(lastAreaFor({ "key-a": "sessions" }, "key-a")).toBe("sessions");
  });

  it("opens a new project on Settings", () => {
    expect(lastAreaFor({ "key-a": "sessions" }, "key-b")).toBe("settings");
    expect(lastAreaFor({}, "constructor")).toBe("settings");
  });
});

describe("areaToOpen", () => {
  it("opens the requested area when the request is for this project", () => {
    expect(areaToOpen("key-a", { key: "key-a", area: "sessions" }, { "key-a": "settings" })).toBe("sessions");
  });

  it("ignores a request for another project and opens the last area", () => {
    expect(areaToOpen("key-a", { key: "key-b", area: "settings" }, { "key-a": "sessions" })).toBe("sessions");
    expect(areaToOpen("key-a", null, {})).toBe("settings");
  });
});

describe("withLastArea", () => {
  it("sets one project's area without changing the input", () => {
    const before = { "key-a": "settings" } as const;
    expect(withLastArea(before, "key-a", "sessions")).toEqual({ "key-a": "sessions" });
    expect(before).toEqual({ "key-a": "settings" });
  });
});

describe("shownArea", () => {
  it("shows the chosen area while its feature is on", () => {
    expect(shownArea("sessions", true, false, false, false, false, false)).toBe("sessions");
    expect(shownArea("settings", true, true, false, false, false, false)).toBe("settings");
    expect(shownArea("servers", false, true, false, false, false, false)).toBe("servers");
  });

  it("shows Settings for Sessions while agents are off", () => {
    expect(shownArea("sessions", false, true, false, false, false, false)).toBe("settings");
  });

  it("shows Settings for Sessions while the setting loads", () => {
    expect(shownArea("sessions", null, true, false, false, false, false)).toBe("settings");
  });

  it("shows Settings for Servers while the Dev Servers plugin is off", () => {
    expect(shownArea("servers", true, false, false, false, false, false)).toBe("settings");
  });

  it("shows Pull Requests while the GitHub plugin is on, and Settings while it is off", () => {
    expect(shownArea("pulls", false, false, true, false, false, false)).toBe("pulls");
    expect(shownArea("pulls", true, true, false, false, false, false)).toBe("settings");
  });

  it("shows Git while the Git plugin is on, and Settings while it is off", () => {
    expect(shownArea("scripts", false, false, false, false, true, false)).toBe("scripts");
    expect(shownArea("scripts", true, true, true, true, false, false)).toBe("settings");
    expect(shownArea("git", false, false, false, true, false, false)).toBe("git");
    expect(shownArea("git", true, true, true, false, false, false)).toBe("settings");
  });
});

describe("shownArea for Tasks", () => {
  it("shows Tasks only while the Tasks plugin is on", () => {
    expect(shownArea("tasks", false, false, false, false, false, true)).toBe("tasks");
    expect(shownArea("tasks", true, true, true, true, true, false)).toBe("settings");
  });
});

describe("saveLastArea and loadLastAreas", () => {
  beforeEach(() => localStorage.clear());

  it("round-trips through localStorage, one project at a time", () => {
    saveLastArea("key-a", "sessions");
    saveLastArea("key-b", "settings");
    expect(loadLastAreas()).toEqual({ "key-a": "sessions", "key-b": "settings" });
    expect(JSON.parse(localStorage.getItem(LAST_AREAS_STORAGE_KEY) ?? "{}")).toEqual({
      "key-a": "sessions",
      "key-b": "settings",
    });
  });
});
