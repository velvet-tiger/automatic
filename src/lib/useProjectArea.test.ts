import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { LAST_AREAS_STORAGE_KEY, loadLastAreas } from "./projectAreas";
import { useProjectArea } from "./useProjectArea";

describe("useProjectArea", () => {
  beforeEach(() => localStorage.clear());

  it("opens a new project on Settings", () => {
    const { result } = renderHook(() => useProjectArea(true, true, false, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    expect(result.current.openKey).toBe("key-a");
    expect(result.current.area).toBe("settings");
  });

  it("opens a project on the area last used for it", () => {
    localStorage.setItem(LAST_AREAS_STORAGE_KEY, JSON.stringify({ "key-a": "sessions" }));
    const { result } = renderHook(() => useProjectArea(true, true, false, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    expect(result.current.area).toBe("sessions");
    act(() => result.current.projectOpened("key-b"));
    expect(result.current.area).toBe("settings");
  });

  it("saves the area the user switches to, per project", () => {
    const { result } = renderHook(() => useProjectArea(true, true, false, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-a", "sessions"));
    expect(result.current.area).toBe("sessions");
    expect(loadLastAreas()).toEqual({ "key-a": "sessions" });
  });

  it("applies a request for another project when that project opens", () => {
    const { result } = renderHook(() => useProjectArea(true, true, false, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-b", "sessions"));
    // The open project keeps its area until the requested one opens.
    expect(result.current.area).toBe("settings");
    act(() => result.current.projectOpened("key-b"));
    expect(result.current.area).toBe("sessions");
    // The request is used once.
    act(() => result.current.projectOpened("key-c"));
    expect(result.current.area).toBe("settings");
  });

  it("waits for the project page when the open project is asked for from another section", () => {
    const { result, rerender } = renderHook(({ shown }) => useProjectArea(shown, true, false, false, false, false, false), { initialProps: { shown: true } });
    act(() => result.current.projectOpened("key-a"));
    rerender({ shown: false });
    act(() => result.current.requestArea("key-a", "sessions"));
    expect(result.current.area).toBe("settings");
    rerender({ shown: true });
    act(() => result.current.projectOpened("key-a"));
    expect(result.current.area).toBe("sessions");
  });

  it("keeps the saved area when agents are turned off and on again", () => {
    localStorage.setItem(LAST_AREAS_STORAGE_KEY, JSON.stringify({ "key-a": "sessions" }));
    const { result, rerender } = renderHook(({ enabled }) => useProjectArea(true, enabled, false, false, false, false, false), {
      initialProps: { enabled: true as boolean | null },
    });
    act(() => result.current.projectOpened("key-a"));
    expect(result.current.area).toBe("sessions");
    rerender({ enabled: false });
    expect(loadLastAreas()).toEqual({ "key-a": "sessions" });
    rerender({ enabled: true });
    expect(result.current.area).toBe("sessions");
    expect(loadLastAreas()).toEqual({ "key-a": "sessions" });
  });

  it("keeps the area while the setting loads", () => {
    localStorage.setItem(LAST_AREAS_STORAGE_KEY, JSON.stringify({ "key-a": "sessions" }));
    const { result } = renderHook(() => useProjectArea(true, null, false, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    expect(result.current.area).toBe("sessions");
  });

  it("saves the Servers area while agents are off and the Dev Servers plugin is on", () => {
    const { result } = renderHook(() => useProjectArea(true, false, true, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-a", "servers"));
    expect(result.current.area).toBe("servers");
    expect(loadLastAreas()).toEqual({ "key-a": "servers" });
  });

  it("saves the Pull Requests area while only the GitHub plugin is on", () => {
    const { result } = renderHook(() => useProjectArea(true, false, false, true, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-a", "pulls"));
    expect(result.current.area).toBe("pulls");
    expect(loadLastAreas()).toEqual({ "key-a": "pulls" });
  });

  it("saves the Git area while only the Git plugin is on", () => {
    const { result } = renderHook(() => useProjectArea(true, false, false, false, true, false, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-a", "git"));
    expect(result.current.area).toBe("git");
    expect(loadLastAreas()).toEqual({ "key-a": "git" });
  });

  it("saves the Scripts area while only the Scripts plugin is on", () => {
    const { result } = renderHook(() => useProjectArea(true, false, false, false, false, true, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-a", "scripts"));
    expect(result.current.area).toBe("scripts");
    expect(loadLastAreas()).toEqual({ "key-a": "scripts" });
  });

  it("saves nothing while agents and every plugin are off", () => {
    const { result } = renderHook(() => useProjectArea(true, false, false, false, false, false, false));
    act(() => result.current.projectOpened("key-a"));
    act(() => result.current.requestArea("key-a", "pulls"));
    expect(loadLastAreas()).toEqual({});
  });
});
