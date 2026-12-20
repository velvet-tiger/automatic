import { describe, it, expect, beforeEach, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { UpdateProvider, useUpdate } from "./UpdateContext";

function wrapper({ children }: { children: ReactNode }) {
  return <UpdateProvider>{children}</UpdateProvider>;
}

describe("UpdateContext", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("installs through the Rust command and reports ready", async () => {
    mockInvoke({ install_app_update: { version: "9.9.9", notes: "Notes" } });
    const { result } = renderHook(() => useUpdate(), { wrapper });

    await act(() => result.current.checkAndDownload());

    expect(invokeMock).toHaveBeenCalledWith("install_app_update");
    expect(result.current.status).toBe("ready");
    expect(result.current.updateInfo).toEqual({ version: "9.9.9", notes: "Notes" });
  });

  it("reports up to date when the command finds no update", async () => {
    mockInvoke({ install_app_update: null });
    const { result } = renderHook(() => useUpdate(), { wrapper });

    await act(() => result.current.checkAndDownload());

    expect(result.current.status).toBe("up-to-date");
    expect(result.current.updateInfo).toBeNull();
  });

  it("shows the command's error when a check fails", async () => {
    invokeMock.mockImplementation((cmd: string) =>
      cmd === "install_app_update"
        ? Promise.reject("Version 9.9.9 was not installed: signed version mismatch")
        : Promise.resolve(undefined),
    );
    const { result } = renderHook(() => useUpdate(), { wrapper });

    await act(() => result.current.checkAndDownload());

    expect(result.current.status).toBe("error");
    expect(result.current.errorMessage).toContain("was not installed");
  });

  it("shows the found version as downloading", async () => {
    mockInvoke({});
    const { result } = renderHook(() => useUpdate(), { wrapper });
    const call = vi.mocked(listen).mock.calls.find(([name]) => name === "app-update-found");
    expect(call).toBeDefined();
    const handler = call![1] as (event: { payload: { version: string; notes: string | null } }) => void;

    act(() => handler({ payload: { version: "9.9.9", notes: null } }));

    expect(result.current.status).toBe("downloading");
    expect(result.current.updateInfo).toEqual({ version: "9.9.9", notes: undefined });
  });
});
