/**
 * Settings > Workspace: the beta Enable agents and Enable orchestrators
 * checkboxes, saved to settings.json without touching any other setting.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs } from "../../test/tauriMock";
import { render, screen, waitFor, fireEvent, act, within } from "@testing-library/react";
import SettingsWorkspace from "./Workspace";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";
import { loadOrchestratorsEnabled, resetOrchestratorsEnabledForTests } from "../../lib/orchestratorsSetting";
import { loadAgentMapEnabled, resetAgentMapEnabledForTests } from "../../lib/agentMapSetting";
import { resetSessionDefaultsForTests } from "../../lib/sessionDefaultsSetting";
import {
  loadPullRequestRefreshRates,
  resetPullRequestRefreshRatesForTests,
} from "../../lib/pullRequestRefreshSetting";
import { refreshPlugins, resetPluginsForTests } from "../../plugins/usePlugin";
import type { ModelOption } from "../../lib/agentSessions";
import { agentInPicker, openModelPicker } from "../../test/footerPickers";

function writes() {
  return calls("write_settings");
}

function calls(command: string) {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command);
}

describe("SettingsWorkspace", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
    resetOrchestratorsEnabledForTests();
    resetAgentMapEnabledForTests();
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

  it("shows Enable orchestrators only while agents are on", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", agent_sessions_enabled: false };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    await act(() => loadOrchestratorsEnabled());
    render(<SettingsWorkspace />);
    expect(screen.queryByRole("checkbox", { name: /Enable orchestrators/ })).toBeNull();

    fireEvent.click(screen.getByRole("checkbox", { name: /Enable agents/ }));
    expect(await screen.findByRole("checkbox", { name: /Enable orchestrators/ })).toBeTruthy();
  });

  it("shows Enable agent map only while agents are on, and saves it with every other setting kept", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", nvm_enabled: true, agent_sessions_enabled: false };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    await act(() => loadAgentMapEnabled());
    render(<SettingsWorkspace />);
    expect(screen.queryByRole("checkbox", { name: /Enable agent map/ })).toBeNull();

    fireEvent.click(screen.getByRole("checkbox", { name: /Enable agents/ }));
    const box = (await screen.findByRole("checkbox", { name: /Enable agent map/ })) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    await waitFor(() => expect(stored.agent_map_enabled).toBe(true));
    expect(stored).toEqual({ sync_mode: "copy", nvm_enabled: true, agent_sessions_enabled: true, agent_map_enabled: true });
    await waitFor(() => expect(box.checked).toBe(true));
  });

  it("saves Enable orchestrators and keeps every other setting", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", nvm_enabled: true, agent_sessions_enabled: true };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    await act(() => loadOrchestratorsEnabled());
    render(<SettingsWorkspace />);

    const box = (await screen.findByRole("checkbox", { name: /Enable orchestrators/ })) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(stored).toEqual({
      sync_mode: "copy",
      nvm_enabled: true,
      agent_sessions_enabled: true,
      orchestrators_enabled: true,
    });
    await waitFor(() => expect(box.checked).toBe(true));
  });

  it("shows its own save error and leaves Enable orchestrators as it was", async () => {
    mockInvoke({
      read_settings: { agent_sessions_enabled: true, orchestrators_enabled: false },
      write_settings: () => {
        throw new Error("disk full");
      },
      agent_session_models: [],
    });
    await act(() => loadAgentSessionsEnabled());
    await act(() => loadOrchestratorsEnabled());
    render(<SettingsWorkspace />);

    const box = screen.getByRole("checkbox", { name: /Enable orchestrators/ }) as HTMLInputElement;
    fireEvent.click(box);
    expect(await screen.findByText(/Could not save the setting/)).toBeTruthy();
    expect(box.checked).toBe(false);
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

  it("warns when macOS blocks notifications, and opens the settings pane", async () => {
    mockInvoke({
      read_settings: { agent_sessions_enabled: true },
      agent_session_models: [],
      agent_session_notification_permission: "denied",
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/macOS does not let Automatic show notifications/);
    fireEvent.click(within(alert).getByRole("button", { name: "Open Notification settings" }));
    await waitFor(() => expect(calls("agent_session_open_notification_settings")).toHaveLength(1));
  });

  it("shows no warning when macOS allows notifications", async () => {
    mockInvoke({
      read_settings: { agent_sessions_enabled: true },
      agent_session_models: [],
      agent_session_notification_permission: "allowed",
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    await screen.findByRole("checkbox", { name: /Notify me/ });
    await waitFor(() => expect(calls("agent_session_notification_permission")).toHaveLength(1));
    await act(async () => {});
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps an error from opening System Settings when the window regains focus", async () => {
    mockInvoke({
      read_settings: { agent_sessions_enabled: true },
      agent_session_models: [],
      agent_session_notification_permission: "denied",
      agent_session_open_notification_settings: () => {
        throw new Error("no pane");
      },
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    const alert = await screen.findByRole("alert");
    fireEvent.click(within(alert).getByRole("button", { name: "Open Notification settings" }));
    expect(await screen.findByText(/Could not open System Settings/)).toBeTruthy();

    fireEvent.focus(window);
    await waitFor(() => expect(calls("agent_session_notification_permission")).toHaveLength(2));
    await act(async () => {});
    expect(screen.getByText(/Could not open System Settings/)).toBeTruthy();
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
      agent_session_notification_permission: "allowed",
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

  it("turns off removing the worktree on archive, on until the user does, and keeps every other setting", async () => {
    let stored: Record<string, unknown> = { sync_mode: "copy", agent_sessions_enabled: true };
    mockInvoke({
      read_settings: () => stored,
      write_settings: (args: InvokeArgs) => {
        stored = (args as { settings: Record<string, unknown> }).settings;
        return null;
      },
      agent_session_models: [],
      agent_session_notification_permission: "allowed",
    });
    await act(() => loadAgentSessionsEnabled());
    render(<SettingsWorkspace />);

    const box = (await screen.findByRole("checkbox", { name: /Remove the worktree when archiving/ })) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(box.checked).toBe(true);
    expect(screen.getByText(/Its branch is deleted if merged/)).toBeTruthy();
    fireEvent.click(box);
    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(stored).toEqual({
      sync_mode: "copy",
      agent_sessions_enabled: true,
      agent_sessions_archive_removes_worktree: false,
    });
    await waitFor(() => expect(box.checked).toBe(false));
  });

  it("stays off until the setting is read", () => {
    render(<SettingsWorkspace />);
    expect((screen.getByRole("checkbox") as HTMLInputElement).disabled).toBe(true);
  });

  describe("new session defaults", () => {
    const opus: ModelOption = { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null };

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

    it("leaves an agent turned off in Coding agents out of the agent picker", async () => {
      storeWith({ agent_sessions_enabled: true, agent_clis: { codex: { enabled: false } } });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      await screen.findByRole("region", { name: "New session defaults" });
      await waitFor(async () => {
        await openModelPicker();
        const panel = screen.getByRole("dialog", { name: "Model and effort" });
        expect(within(panel).queryByRole("button", { name: "Codex" })).toBeNull();
      });
    });

    it("offers every agent that is on", async () => {
      storeWith({ agent_sessions_enabled: true });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      await screen.findByRole("region", { name: "New session defaults" });
      expect(await agentInPicker("Codex")).toBeTruthy();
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
          cursor: { model: null, effort: null },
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

    it("saves the plan picked with the agent, and shows a removed plan as the Default", async () => {
      const box = storeWith({
        agent_sessions_enabled: true,
        agent_clis: { claude: { plans: [{ id: "0123456789abcdef0123456789abcdef", label: "Work", home: "/h" }] } },
      });
      await act(() => loadAgentSessionsEnabled());
      const { unmount } = render(<SettingsWorkspace />);
      await screen.findByRole("region", { name: "New session defaults" });
      fireEvent.click(await agentInPicker("Claude Code · Work"));
      await waitFor(() => expect(writes()).toHaveLength(1));
      expect((box.stored.agent_session_defaults as Record<string, unknown>).plan).toBe("0123456789abcdef0123456789abcdef");
      expect(calls("agent_session_models").some(([, a]) => (a as InvokeArgs)?.plan === "0123456789abcdef0123456789abcdef")).toBe(true);
      unmount();

      // The plan is removed in Coding agents: the card shows the Default plan.
      box.stored = { ...box.stored, agent_clis: {} };
      resetSessionDefaultsForTests();
      render(<SettingsWorkspace />);
      await screen.findByRole("region", { name: "New session defaults" });
      await waitFor(async () => expect(await agentInPicker("Claude Code")).toHaveAttribute("aria-pressed", "true"));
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

  describe("pull request refresh", () => {
    beforeEach(() => {
      resetPluginsForTests();
      resetPullRequestRefreshRatesForTests();
    });

    async function show(settings: Record<string, unknown>, pullsEnabled = true) {
      let stored = settings;
      mockInvoke({
        read_settings: () => stored,
        write_settings: (args: InvokeArgs) => {
          stored = (args as { settings: Record<string, unknown> }).settings;
          return null;
        },
        list_app_plugins: [{ id: "github_prs", enabled: pullsEnabled }],
      });
      await act(() => loadAgentSessionsEnabled());
      await act(() => refreshPlugins());
      await act(() => loadPullRequestRefreshRates());
      render(<SettingsWorkspace />);
      return () => stored;
    }

    const card = () => screen.getByRole("region", { name: "Pull Requests" });

    it("shows the default rates", async () => {
      await show({ sync_mode: "symlink" });
      expect(within(card()).getByRole("button", { name: "While open" })).toHaveTextContent("5 minutes");
      expect(within(card()).getByRole("button", { name: "In the background" })).toHaveTextContent("30 minutes");
    });

    it("is hidden while the Pull Requests plugin is off", async () => {
      await show({ sync_mode: "symlink" }, false);
      expect(screen.queryByRole("region", { name: "Pull Requests" })).toBeNull();
    });

    it("saves No refresh as null and keeps every other setting", async () => {
      const stored = await show({ sync_mode: "copy", pull_requests_refresh_closed_minutes: 15 });
      fireEvent.click(within(card()).getByRole("button", { name: "While open" }));
      fireEvent.click(within(card()).getByRole("option", { name: /No refresh/ }));
      await waitFor(() => expect(writes()).toHaveLength(1));
      expect(stored()).toEqual({
        sync_mode: "copy",
        pull_requests_refresh_closed_minutes: 15,
        pull_requests_refresh_open_minutes: null,
      });
      await waitFor(() =>
        expect(within(card()).getByRole("button", { name: "While open" })).toHaveTextContent("No refresh"),
      );
      expect(within(card()).getByRole("button", { name: "In the background" })).toHaveTextContent("15 minutes");
    });

    it("saves an hour as 60 minutes", async () => {
      const stored = await show({ sync_mode: "symlink" });
      fireEvent.click(within(card()).getByRole("button", { name: "In the background" }));
      fireEvent.click(within(card()).getByRole("option", { name: /1 hour/ }));
      await waitFor(() => expect(stored().pull_requests_refresh_closed_minutes).toBe(60));
    });

    it("shows a rate that is not among the choices as it is", async () => {
      await show({ sync_mode: "symlink", pull_requests_refresh_open_minutes: 45 });
      expect(within(card()).getByRole("button", { name: "While open" })).toHaveTextContent("Every 45 minutes");
    });

    it("shows the error when a save fails", async () => {
      await show({ sync_mode: "symlink" });
      mockInvoke({
        read_settings: { sync_mode: "symlink" },
        write_settings: () => Promise.reject(new Error("disk full")),
        list_app_plugins: [{ id: "github_prs", enabled: true }],
      });
      fireEvent.click(within(card()).getByRole("button", { name: "While open" }));
      fireEvent.click(within(card()).getByRole("option", { name: /15 minutes/ }));
      expect(await screen.findByText(/Could not save the setting: Error: disk full/)).toBeTruthy();
      expect(within(card()).getByRole("button", { name: "While open" })).toHaveTextContent("5 minutes");
    });
  });

  describe("Delete archived sessions", () => {
    const FIELD = "agent_sessions_delete_archived_after_days";

    /** Show the page with `saved` settings. Returns a reader of what is stored. */
    async function show(saved: Record<string, unknown>) {
      let stored: Record<string, unknown> = { sync_mode: "copy", agent_sessions_enabled: true, ...saved };
      mockInvoke({
        read_settings: () => stored,
        write_settings: (args: InvokeArgs) => {
          stored = (args as { settings: Record<string, unknown> }).settings;
          return null;
        },
        agent_session_models: [],
        agent_session_archive_retention_preview: { sessions: 292, bytes: 74_000_000 },
      });
      await act(() => loadAgentSessionsEnabled());
      render(<SettingsWorkspace />);
      await waitFor(() => expect(picker()).toBeEnabled());
      return () => stored;
    }
    const picker = () => screen.getByRole("button", { name: "Delete archived sessions" });
    const pick = async (name: string) => {
      fireEvent.click(picker());
      fireEvent.click(await screen.findByRole("option", { name }));
    };

    it("says what a period deletes, and saves it only when confirmed", async () => {
      const stored = await show({});
      expect(picker()).toHaveTextContent("Never");
      await pick("After 14 days");
      expect(await screen.findByText(/292 archived sessions \(74 MB\) will be deleted/)).toBeTruthy();
      expect(calls("agent_session_archive_retention_preview")[0]?.[1]).toEqual({ days: 14 });
      expect(writes()).toHaveLength(0);

      fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      expect(picker()).toHaveTextContent("Never");
      expect(writes()).toHaveLength(0);

      await pick("After 14 days");
      fireEvent.click(await screen.findByRole("button", { name: "Delete after 14 days" }));
      await waitFor(() => expect(stored()).toEqual({ sync_mode: "copy", agent_sessions_enabled: true, [FIELD]: 14 }));
      await waitFor(() => expect(picker()).toHaveTextContent("After 14 days"));
    });

    it("turns off at once", async () => {
      const stored = await show({ [FIELD]: 30 });
      expect(picker()).toHaveTextContent("After 30 days");
      await pick("Never");
      await waitFor(() => expect(stored()[FIELD]).toBeNull());
    });
  });
});
