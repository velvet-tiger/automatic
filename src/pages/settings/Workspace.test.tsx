/**
 * Settings > Workspace: the beta Enable agents checkbox, saved to
 * settings.json without touching any other setting.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs } from "../../test/tauriMock";
import { render, screen, waitFor, fireEvent, act } from "@testing-library/react";
import SettingsWorkspace from "./Workspace";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";

function writes() {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === "write_settings");
}

describe("SettingsWorkspace", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
  });

  it("is marked beta and experimental, and starts unticked", async () => {
    mockInvoke({ read_settings: { sync_mode: "symlink", agent_sessions_enabled: false } });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);
    expect(screen.getByText("Beta")).toBeTruthy();
    expect(screen.getByText("Experimental")).toBeTruthy();
    const box = screen.getByRole("checkbox", { name: /Enable agents/ }) as HTMLInputElement;
    expect(box.checked).toBe(false);
    expect(box.disabled).toBe(false);
  });

  it("saves the choice and keeps every other setting", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", nvm_enabled: true, agent_sessions_enabled: false };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    fireEvent.click(screen.getByRole("checkbox", { name: /Enable agents/ }));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(stored).toEqual({ sync_mode: "copy", nvm_enabled: true, agent_sessions_enabled: true });
    await waitFor(() => expect((screen.getByRole("checkbox") as HTMLInputElement).checked).toBe(true));
  });

  it("shows a failed save and leaves the box as it was", async () => {
    mockInvoke({
      read_settings: { agent_sessions_enabled: false },
      write_settings: () => {
        throw new Error("disk full");
      },
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    fireEvent.click(screen.getByRole("checkbox", { name: /Enable agents/ }));
    expect(await screen.findByText(/Could not save the setting/)).toBeTruthy();
    expect((screen.getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
  });

  it("stays off until the setting is read", () => {
    render(<SettingsWorkspace />);
    expect((screen.getByRole("checkbox") as HTMLInputElement).disabled).toBe(true);
  });
});
