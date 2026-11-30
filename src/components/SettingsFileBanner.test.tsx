import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ask } from "@tauri-apps/plugin-dialog";
import SettingsFileBanner from "./SettingsFileBanner";

const readError =
  "Automatic could not read its settings: /home/me/.automatic/settings.json is not valid JSON (line 1, column 1)";

describe("SettingsFileBanner", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(ask).mockResolvedValue(true);
  });

  it("shows nothing when the settings file reads", async () => {
    mockInvoke({ read_settings: { sync_mode: "symlink" } });
    render(<SettingsFileBanner onReset={vi.fn()} />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("read_settings"));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows the read error and resets the file", async () => {
    let damaged = true;
    mockInvoke({
      read_settings: () => (damaged ? Promise.reject(readError) : { sync_mode: "symlink" }),
      reset_settings: () => {
        damaged = false;
      },
    });
    const onReset = vi.fn();
    render(<SettingsFileBanner onReset={onReset} />);

    expect(await screen.findByText(readError)).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Reset Settings" }));

    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(invokeMock).toHaveBeenCalledWith("reset_settings");
    expect(onReset).toHaveBeenCalledTimes(1);
  });

  it("keeps the banner and reports a failed reset", async () => {
    mockInvoke({
      read_settings: () => Promise.reject(readError),
      reset_settings: () => Promise.reject("the keychain is locked"),
    });
    const onReset = vi.fn();
    render(<SettingsFileBanner onReset={onReset} />);

    await screen.findByText(readError);
    await userEvent.click(screen.getByRole("button", { name: "Reset Settings" }));

    expect(await screen.findByText(/could not reset your settings\. the keychain is locked/)).toBeTruthy();
    expect(onReset).not.toHaveBeenCalled();
  });

  it("does nothing when the reset is not confirmed", async () => {
    vi.mocked(ask).mockResolvedValue(false);
    mockInvoke({ read_settings: () => Promise.reject(readError) });
    render(<SettingsFileBanner onReset={vi.fn()} />);

    await screen.findByText(readError);
    await userEvent.click(screen.getByRole("button", { name: "Reset Settings" }));

    expect(invokeMock).not.toHaveBeenCalledWith("reset_settings");
    expect(screen.getByRole("alert")).toBeTruthy();
  });
});
