/**
 * The Workspace front page's "Needs you / Running" strip, as Projects
 * mounts it: shown while agents are on, hidden while they are off, a
 * row opens its project's Sessions area, and on a group's page or Other
 * Projects it lists only the sessions of that scope.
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

const BETA_RUNNING: SessionSummary = {
  ...SESSIONS[0]!,
  id: "s-beta",
  project: "key-beta",
  folder: "/tmp/beta",
  title: "Beta work",
  activity: null,
};

/** Name-keyed session saved before keys existed, for a project in the group. */
const ALPHA_BY_NAME: SessionSummary = { ...BETA_RUNNING, id: "s-alpha-name", project: "alpha", title: "Alpha by name" };

/**
 * Mounts Projects on a group filter: alpha is in group Core, beta is in no
 * group. `readGroup` answers read_group, so a test can make it fail.
 */
async function mountScoped(
  filterGroup: string,
  readGroup: () => string = () => JSON.stringify({ name: "Core", projects: ["key-alpha"] }),
) {
  mockInvoke({
    read_settings: { agent_sessions_enabled: true },
    get_project_summaries: [
      { name: "alpha", local_key: "key-alpha", id: "id-alpha", directory: "/tmp/alpha" },
      { name: "beta", local_key: "key-beta", id: "id-beta", directory: "/tmp/beta" },
    ],
    list_groups: ["Core"],
    read_group: readGroup,
    agent_session_transcript: [],
  });
  await act(() => loadAgentSessionsEnabled());
  const onShowAllSessions = vi.fn();
  const onShowScopeSessions = vi.fn();
  renderProjects({
    onOpenProjectArea: vi.fn(),
    onShowAllSessions,
    onShowScopeSessions,
    sessions: [...SESSIONS, BETA_RUNNING, ALPHA_BY_NAME],
    filterGroup,
  });
  return { onShowAllSessions, onShowScopeSessions };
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

  it("lists only the group's sessions on a group's page, and Show all opens the group's sessions", async () => {
    const { onShowAllSessions, onShowScopeSessions } = await mountScoped("Core");
    await screen.findByRole("button", { name: /Asks first/ });
    expect(screen.getByRole("button", { name: /Alpha by name/ })).toBeTruthy();
    expect(screen.queryByText("Beta work")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show all 3 sessions" }));
    expect(onShowScopeSessions).toHaveBeenCalled();
    expect(onShowAllSessions).not.toHaveBeenCalled();
  });

  it("lists only ungrouped projects' sessions on Other Projects", async () => {
    await mountScoped("__ungrouped__");
    await screen.findByRole("button", { name: /Beta work/ });
    expect(screen.queryByText("Asks first")).toBeNull();
    expect(screen.queryByText("Alpha by name")).toBeNull();
    expect(screen.getByRole("button", { name: "Show all 1 session" })).toBeTruthy();
  });

  it("shows the error, not every session, when the group cannot be read", async () => {
    // A group file that fails to read is left out of the groups, so the
    // scope reads as empty. Failing list_groups fails the whole read.
    mockInvoke({
      read_settings: { agent_sessions_enabled: true },
      get_project_summaries: [{ name: "alpha", local_key: "key-alpha", id: "id-alpha", directory: "/tmp/alpha" }],
      list_groups: () => { throw new Error("disk gone"); },
      agent_session_transcript: [],
    });
    await act(() => loadAgentSessionsEnabled());
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    renderProjects({ onOpenProjectArea: vi.fn(), onShowAllSessions: vi.fn(), onShowScopeSessions: vi.fn(), sessions: SESSIONS, filterGroup: "Core" });
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not read the projects of this group/);
    expect(screen.queryByText("Asks first")).toBeNull();
    warn.mockRestore();
  });
});
