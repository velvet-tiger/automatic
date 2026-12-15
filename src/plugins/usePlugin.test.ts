import { beforeEach, describe, expect, it } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { refreshPlugins, resetPluginsForTests, usePlugin, usePluginState } from "./usePlugin";

describe("usePluginState", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetPluginsForTests();
  });

  it("is null until plugin state is read, then the plugin's state", async () => {
    const { result } = renderHook(() => ({ state: usePluginState("github_prs"), on: usePlugin("github_prs") }));
    expect(result.current).toEqual({ state: null, on: false });
    mockInvoke({ list_app_plugins: [{ id: "github_prs", enabled: true }] });
    await act(() => refreshPlugins());
    expect(result.current).toEqual({ state: true, on: true });
  });

  it("reads an unknown plugin as off once loaded", async () => {
    mockInvoke({ list_app_plugins: [] });
    await act(() => refreshPlugins());
    const { result } = renderHook(() => usePluginState("github_prs"));
    expect(result.current).toBe(false);
  });

  it("reads every plugin as off after a failed read", async () => {
    mockInvoke({ list_app_plugins: () => Promise.reject(new Error("boom")) });
    const { result } = renderHook(() => usePluginState("github_prs"));
    await act(() => refreshPlugins());
    expect(result.current).toBe(false);
  });
});
