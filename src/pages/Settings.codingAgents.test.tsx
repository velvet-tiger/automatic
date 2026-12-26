import { describe, it, expect, beforeEach, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { AgentCommandsProvider } from "../components/terminal/AgentCommands";
import { TaskLogProvider } from "../contexts/TaskLogContext";
import { UpdateProvider } from "../contexts/UpdateContext";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../lib/agentSessionsSetting";
import type { CliUpdates } from "../lib/agentSessions";
import Settings from "./Settings";

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: vi.fn().mockResolvedValue("0.0.0-test"),
}));

vi.mock("../components/terminal/TerminalContext", () => ({
  useTerminal: () => ({ runCommand: vi.fn(), tabs: [] }),
}));

/** What Settings reads before it shows a page. */
const SETTINGS = { sync_mode: "symlink", analytics_enabled: true, default_agents: [] };

const NO_UPDATES: CliUpdates = { autoUpdate: true, checkedAt: null, agents: [] };

/** What the Coding agents page reads. Without the updates it crashes once they land. */
const CODING_AGENTS = {
  agent_session_list_agents: [],
  get_cli_updates: NO_UPDATES,
  check_cli_updates: NO_UPDATES,
};

function renderAt(page: string) {
  render(
    <TaskLogProvider>
      <UpdateProvider>
        <AgentCommandsProvider>
          <Settings initialPage={page} />
        </AgentCommandsProvider>
      </UpdateProvider>
    </TaskLogProvider>,
  );
}

describe("Settings > Coding agents", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
  });

  it("is in the nav only while agents are on", async () => {
    mockInvoke({ read_settings: { ...SETTINGS, agent_sessions_enabled: false } });
    await act(() => loadAgentSessionsEnabled());
    renderAt("sync");
    expect(await screen.findByRole("button", { name: /Workspace/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Coding agents/ })).toBeNull();
  });

  it("opens from a deep link", async () => {
    mockInvoke({ read_settings: { ...SETTINGS, agent_sessions_enabled: true }, ...CODING_AGENTS });
    await act(() => loadAgentSessionsEnabled());
    renderAt("coding-agents");
    expect(await screen.findByRole("button", { name: /Coding agents\s*Sign-in, version & path/ })).toBeTruthy();
    expect(await screen.findByRole("heading", { name: "Coding agents" })).toBeTruthy();
  });

  it("opens Workspace from a deep link", async () => {
    mockInvoke({ read_settings: { ...SETTINGS, agent_sessions_enabled: true } });
    await act(() => loadAgentSessionsEnabled());
    renderAt("workspace");
    expect(await screen.findByRole("heading", { name: "Workspace" })).toBeTruthy();
  });

  it("opens Sync instead when a link names Coding agents while agents are off", async () => {
    mockInvoke({ read_settings: { ...SETTINGS, agent_sessions_enabled: false }, ...CODING_AGENTS });
    await act(() => loadAgentSessionsEnabled());
    renderAt("coding-agents");
    expect(await screen.findByRole("heading", { name: "Sync" })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "Coding agents" })).toBeNull();
  });
});
