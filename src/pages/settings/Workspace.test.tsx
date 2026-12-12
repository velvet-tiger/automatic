/**
 * Settings > Workspace: the beta Enable agents checkbox, saved to
 * settings.json without touching any other setting.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs } from "../../test/tauriMock";
import { render, screen, waitFor, fireEvent, act, within } from "@testing-library/react";
import SettingsWorkspace from "./Workspace";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";
import { resetSessionDefaultsForTests } from "../../lib/sessionDefaultsSetting";
import type { ModelOption } from "../../lib/agentSessions";

function writes() {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === "write_settings");
}

describe("SettingsWorkspace", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
    resetSessionDefaultsForTests();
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
      // Turning agents on shows the defaults card, which lists models.
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    fireEvent.click(screen.getByRole("checkbox", { name: /Enable agents/ }));
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(stored).toEqual({ sync_mode: "copy", nvm_enabled: true, agent_sessions_enabled: true });
    await waitFor(() =>
      expect((screen.getByRole("checkbox", { name: /Enable agents/ }) as HTMLInputElement).checked).toBe(true),
    );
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
    expect((screen.getByRole("checkbox", { name: /Enable agents/ }) as HTMLInputElement).checked).toBe(false);
  });

  it("hides the notification switch while agents are off", async () => {
    mockInvoke({ read_settings: { agent_sessions_enabled: false } });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);
    expect(screen.queryByRole("checkbox", { name: /Notify me/ })).toBeNull();
  });

  it("shows notifications as on when settings.json has no such field", async () => {
    mockInvoke({ read_settings: { agent_sessions_enabled: true }, agent_session_models: [] });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);
    const box = (await screen.findByRole("checkbox", { name: /Notify me/ })) as HTMLInputElement;
    await waitFor(() => expect(box.checked).toBe(true));
  });

  it("turns notifications off and keeps every other setting", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", agent_sessions_enabled: true };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      // Turning agents on shows the defaults card, which lists models.
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    const box = (await screen.findByRole("checkbox", { name: /Notify me/ })) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    fireEvent.click(box);
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(stored).toEqual({ sync_mode: "copy", agent_sessions_enabled: true, session_notifications_enabled: false });
    await waitFor(() => expect(box.checked).toBe(false));
  });

  it("turns on archiving of finished sessions, off until the user does, and keeps every other setting", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", agent_sessions_enabled: true };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    const box = (await screen.findByRole("checkbox", { name: /Archive finished sessions/ })) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(box.checked).toBe(false);
    expect(screen.getByText(/worktree and branch have both been removed/)).toBeTruthy();
    fireEvent.click(box);
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(stored).toEqual({
      sync_mode: "copy",
      agent_sessions_enabled: true,
      agent_sessions_auto_archive_complete: true,
    });
    await waitFor(() => expect(box.checked).toBe(true));
  });

  it("stays off until the setting is read", () => {
    render(<SettingsWorkspace />);
    expect((screen.getByRole("checkbox") as HTMLInputElement).disabled).toBe(true);
  });

  describe("new session defaults", () => {
    const opus: ModelOption = { id: "opus", label: "Opus", efforts: ["low", "high"], isDefault: false, defaultEffort: null };

    /** A settings store the card reads and writes. */
    function storeWith(initial: Record<string, unknown>) {
      const box = { stored: initial };
      mockInvoke({
        read_settings: () => box.stored,
        write_settings: (args: InvokeArgs) => {
          box.stored = (args as { settings: Record<string, unknown> }).settings;
          return null;
        },
        agent_session_models: [opus],
      });
      return box;
    }

    it("is hidden while agents are off", async () => {
      storeWith({ agent_sessions_enabled: false });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      expect(screen.queryByRole("region", { name: "New session defaults" })).toBeNull();
    });

    it("shows the saved defaults", async () => {
      storeWith({
        agent_sessions_enabled: true,
        agent_session_defaults: {
          agent: "claude",
          claude: { model: "opus", effort: "high" },
          codex: { model: null, effort: null },
          permission_mode: "plan",
          worktree: true,
        },
      });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      const card = await screen.findByRole("region", { name: "New session defaults" });
      await waitFor(() => expect(within(card).getByRole("button", { name: "Permission mode" })).toHaveTextContent("Plan"));
      expect(within(card).getByRole("button", { name: "Where" })).toHaveTextContent("New worktree");
      await waitFor(() => expect(within(card).getByRole("button", { name: "Model" })).toHaveTextContent(/Opus/));
    });

    it("does not offer Allow all", async () => {
      storeWith({ agent_sessions_enabled: true });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      const card = await screen.findByRole("region", { name: "New session defaults" });
      const mode = within(card).getByRole("button", { name: "Permission mode" });
      await waitFor(() => expect(mode).not.toBeDisabled());
      fireEvent.click(mode);
      const list = within(card).getByRole("listbox", { name: "Permission mode" });
      expect(within(list).getByRole("option", { name: /Accept edits/ })).toBeTruthy();
      expect(within(list).queryByRole("option", { name: /Allow all/ })).toBeNull();
    });

    it("saves a change at once and keeps every other setting", async () => {
      const box = storeWith({ sync_mode: "copy", agent_sessions_enabled: true });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      const card = await screen.findByRole("region", { name: "New session defaults" });
      const where = within(card).getByRole("button", { name: "Where" });
      await waitFor(() => expect(where).not.toBeDisabled());

      fireEvent.click(where);
      fireEvent.click(within(card).getByRole("option", { name: /New worktree/ }));
      await waitFor(() => expect(writes()).toHaveLength(1));
      expect(box.stored).toEqual({
        sync_mode: "copy",
        agent_sessions_enabled: true,
        agent_session_defaults: {
          agent: "claude",
          claude: { model: null, effort: null },
          codex: { model: null, effort: null },
          permission_mode: "ask",
          worktree: true,
        },
      });

      fireEvent.click(within(card).getByRole("button", { name: "Permission mode" }));
      fireEvent.click(within(card).getByRole("option", { name: /Accept edits/ }));
      await waitFor(() => expect(writes()).toHaveLength(2));
      const saved = box.stored.agent_session_defaults as Record<string, unknown>;
      expect(saved.permission_mode).toBe("acceptEdits");
      expect(saved.worktree).toBe(true);
    });

    it("shows a failed save and goes back to the saved value", async () => {
      mockInvoke({
        read_settings: { agent_sessions_enabled: true },
        write_settings: () => {
          throw new Error("disk full");
        },
        agent_session_models: [opus],
      });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      const card = await screen.findByRole("region", { name: "New session defaults" });
      const where = within(card).getByRole("button", { name: "Where" });
      await waitFor(() => expect(where).not.toBeDisabled());

      fireEvent.click(where);
      fireEvent.click(within(card).getByRole("option", { name: /New worktree/ }));
      expect(await screen.findByText(/Could not save the setting: Error: disk full/)).toBeTruthy();
      await waitFor(() => expect(where).toHaveTextContent("Project folder"));
    });
  });
});
