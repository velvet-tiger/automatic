/**
 * The Workspace front page's "Needs you / Running" strip, as Projects
 * mounts it: shown while agents are on, hidden while they are off, and a
 * row opens its project's Sessions area.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";
import type { SessionSummary } from "../../lib/agentSessions";

const SESSIONS: SessionSummary[] = [
  {
    id: "s-ask",
    agent: "claude",
    project: "key-alpha",
    folder: "/tmp/alpha",
    title: "Asks first",
    agentSessionId: null,
    startedAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    running: true,
    activity: "question",
    activitySince: null,
    backgroundTasks: 0,
  },
  {
    id: "s-done",
    agent: "claude",
    project: "key-alpha",
    folder: "/tmp/alpha",
    title: "Finished work",
    agentSessionId: null,
    startedAt: "2026-12-01T00:00:00Z",
    updatedAt: "2026-12-01T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
    backgroundTasks: 0,
  },
];

const ORPHAN: SessionSummary = {
  ...SESSIONS[0]!,
  id: "s-orphan",
  project: "key-removed",
  title: "Orphaned work",
};

async function mount(agentsEnabled: boolean, sessions: SessionSummary[] = SESSIONS) {
  mockInvoke({
    read_settings: { agent_sessions_enabled: agentsEnabled },
    get_project_summaries: [{ name: "alpha", local_key: "key-alpha", id: "id-alpha", directory: "/tmp/alpha" }],
    list_groups: [],
    agent_session_transcript: [],
  });
  await act(() => loadAgentSessionsEnabled());
  const onOpenProjectArea = vi.fn();
  const onShowAllSessions = vi.fn();
  // App reads the list once and passes it down, null while agents are off.
  renderProjects({ onOpenProjectArea, onShowAllSessions, sessions: agentsEnabled ? sessions : null });
  await screen.findAllByText("alpha");
  return { onOpenProjectArea, onShowAllSessions };
}

describe("Projects front page sessions strip", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
    localStorage.clear();
  });

  it("lists the sessions that need the user, and opens one in its project's Sessions area", async () => {
    const { onOpenProjectArea } = await mount(true);
    const row = await screen.findByRole("button", { name: /Asks first/ });
    expect(screen.queryByText("Finished work")).toBeNull();
    fireEvent.click(row);
    expect(onOpenProjectArea).toHaveBeenCalledWith("key-alpha", "sessions");
  });

  it("opens Show all in the All sessions view", async () => {
    const { onShowAllSessions } = await mount(true);
    fireEvent.click(await screen.findByRole("button", { name: "Show all 2 sessions" }));
    expect(onShowAllSessions).toHaveBeenCalled();
  });

  it("opens a session of a removed project in the All sessions view", async () => {
    const { onOpenProjectArea, onShowAllSessions } = await mount(true, [ORPHAN]);
    fireEvent.click(await screen.findByRole("button", { name: /Orphaned work/ }));
    expect(onShowAllSessions).toHaveBeenCalled();
    expect(onOpenProjectArea).not.toHaveBeenCalled();
    expect(invokeMock.mock.calls.some(([cmd, args]) => cmd === "agent_session_transcript" && (args as { sessionId?: string })?.sessionId === "s-orphan")).toBe(true);
  });

  it("is hidden while agents are off", async () => {
    await mount(false);
    expect(screen.queryByRole("region", { name: "Sessions that need you or are running" })).toBeNull();
    expect(screen.queryByText("Asks first")).toBeNull();
  });
});
