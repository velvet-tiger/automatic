import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../../lib/agentSessionsSetting";
import { detailOf, link, task, taskList, taskSessions, TRACKER } from "../../../plugins/tasks/fixtures";
import { clearTasks } from "../../../plugins/tasks/tasksStore";
import { refreshPlugins } from "../../../plugins/usePlugin";
import { resetSessionColumnWidthsForTests } from "../../../lib/useSessionColumnWidths";
import { EMPTY_DRAFT, saveDraft, type SessionSummary } from "../../../lib/agentSessions";

// The editor and the session pane have their own tests. Here the editor keeps its top bar
// and swaps its body for `areaContent`, as the real one does.
vi.mock("./editor/ProjectEditor", () => ({
  ProjectEditor: ({ topBarAccessory, areaContent, serversAreaShown }: { topBarAccessory?: ReactNode; areaContent?: ReactNode; serversAreaShown?: boolean }) => (
    <div data-servers-area-shown={String(serversAreaShown === true)} data-testid="editor">
      <div data-testid="editor-top-bar">
        {topBarAccessory}
        <button type="button">Rebuild</button>
      </div>
      <div data-testid="settings-area" hidden={areaContent !== undefined}>
        <h1>Editor</h1>
      </div>
      {areaContent}
    </div>
  ),
}));
vi.mock("../../utilities/agent-sessions/SessionList", () => ({ default: () => <div data-testid="session-list" /> }));
vi.mock("../../utilities/AgentSessions", () => ({
  default: ({ newSessionBlocked }: { newSessionBlocked: string | null }) => (
    <div data-testid="sessions-pane">{newSessionBlocked}</div>
  ),
}));

vi.mock("../../../plugins/dev-servers/ServersPanel", () => ({
  default: ({ projectKey, projectDirectory, onSendToAgent }: { projectKey: string; projectDirectory: string; onSendToAgent?: (message: string) => void }) => (
    <>
      <div data-testid="servers-pane">{`${projectKey} ${projectDirectory}`}</div>
      {onSendToAgent && (
        <button type="button" onClick={() => onSendToAgent("the log")}>
          Send to agent
        </button>
      )}
    </>
  ),
}));

vi.mock("../../../plugins/scripts/ScriptsPanel", () => ({
  default: ({ projectKey }: { projectKey: string }) => <div data-testid="scripts-pane">{projectKey}</div>,
}));

vi.mock("../../../plugins/github-prs/PullRequests", () => ({
  default: ({ scope, onOpenSession }: { scope?: { kind: string; key?: string }; onOpenSession: (key: string) => void }) => (
    <div data-testid="pulls-pane">
      {`${scope?.kind ?? "none"} ${scope?.key ?? ""}`}
      <button type="button" onClick={() => onOpenSession("key-a")}>
        Review
      </button>
    </div>
  ),
}));

vi.mock("./git/GitArea", () => ({
  default: ({ projectKey, links }: { projectKey: string; links?: { openPulls?: () => void; openSession?: (id: string) => void } }) => (
    <div data-testid="git-pane">
      {projectKey}
      {links?.openPulls && (
        <button type="button" onClick={links.openPulls}>
          Pulls link
        </button>
      )}
      {links?.openSession && (
        <button type="button" onClick={() => links.openSession?.("s1")}>
          Session link
        </button>
      )}
    </div>
  ),
}));

/** The project the session provider shows, as App last passed it. */
const provider = vi.hoisted(() => ({ projectFilter: "key-a" as string | null, open: vi.fn(), startDraft: vi.fn() }));
vi.mock("../../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({ projectFilter: provider.projectFilter, open: provider.open, startDraft: provider.startDraft }),
}));

import ProjectAreas from "./ProjectAreas";

const running = (over: Partial<SessionSummary>): SessionSummary => ({
  id: "s1",
  agent: "claude",
  project: "key-a",
  folder: "/a",
  title: "Fix",
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: true,
  activity: "working",
  activitySince: null,
  backgroundTasks: 0,
  ...over,
});

/** Set the Enable agents setting, the Dev Servers, GitHub, Git, Scripts and Tasks plugins, and load them. */
async function setAgents(enabled: boolean, servers = false, pulls = false, git = false, scripts = false, tasks = false, over: Record<string, unknown> = {}) {
  mockInvoke({
    read_project_task_tracker: tasks ? TRACKER : null,
    list_project_tasks: taskList([]),
    list_linear_key_accounts: { accounts: [], damaged: [] },
    read_settings: { agent_sessions_enabled: enabled },
    list_app_plugins: [
      { id: "dev-servers", enabled: servers },
      { id: "github_prs", enabled: pulls },
      { id: "git", enabled: git },
      { id: "scripts", enabled: scripts },
      { id: "tasks", enabled: tasks },
    ],
    project_task_sessions: taskSessions(),
    agent_session_list: [],
    ...over,
  });
  await act(() => loadAgentSessionsEnabled());
  await act(() => refreshPlugins());
}

let sessions: SessionSummary[] | null = [];

let onOpenSession = vi.fn();

function renderAreas(over: Partial<Parameters<typeof ProjectAreas>[0]> = {}) {
  const onOpenArea = vi.fn();
  onOpenSession = vi.fn();
  render(
    <ProjectAreas
      projectKey="key-a"
      projectName="alpha"
      hasFolder
      directory="/a"
      readOnly={false}
      area="settings"
      onOpenArea={onOpenArea}
      onManageLinearKeys={vi.fn()}
      onOpenSession={onOpenSession}
      sessions={sessions}
      editorProps={{} as Parameters<typeof ProjectAreas>[0]["editorProps"]}
      {...over}
    />,
  );
  return onOpenArea;
}

describe("the Tasks area", () => {
  const taskCalls = () => invokeMock.mock.calls.map(([command]) => String(command)).filter((command) => /task|linear/.test(command));

  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
  });
  afterEach(() => vi.useRealTimers());

  it("is not there and reads nothing while the plugin is off", async () => {
    await setAgents(false, true);
    vi.useFakeTimers();
    renderAreas({ area: "tasks" });
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      await vi.advanceTimersByTimeAsync(3 * 60_000);
    });
    expect(screen.queryByRole("button", { name: "Tasks" })).toBeNull();
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(taskCalls()).toEqual([]);
  });

  it("sits before Settings, and goes with its reads when the plugin is turned off", async () => {
    await setAgents(false, false, false, false, false, true);
    vi.useFakeTimers();
    renderAreas({ area: "tasks" });
    const names = within(screen.getByRole("group", { name: "Project area" })).getAllByRole("button").map((b) => b.textContent);
    expect(names).toEqual(["Tasks", "Settings"]);
    const lists = () => taskCalls().filter((command) => command === "list_project_tasks").length;
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(lists()).toBe(1);
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(lists()).toBe(2);

    await setAgents(false);
    invokeMock.mockClear();
    await act(async () => {
      window.dispatchEvent(new Event("focus"));
      await vi.advanceTimersByTimeAsync(3 * 60_000);
    });
    expect(screen.queryByRole("button", { name: "Tasks" })).toBeNull();
    expect(taskCalls()).toEqual([]);
  });

  describe("with sessions", () => {
    const LINKED = task("SHOP-142", "started", { title: "Fix the cart" });
    const WAITING = task("SHOP-7", "to_do", { title: "Add a coupon" });
    const list = {
      list_project_tasks: taskList([LINKED, WAITING]),
      read_project_task: (args?: Record<string, unknown>) => detailOf(args?.taskId === WAITING.id ? WAITING : LINKED),
    };
    const openTask = async (title: string) => {
      fireEvent.click(await screen.findByText(title));
      return within((await screen.findByRole("region", { name: "Sessions" })).parentElement!);
    };

    beforeEach(() => {
      resetAgentSessionsEnabledForTests();
      localStorage.clear();
      provider.projectFilter = "key-a";
      provider.open.mockReset();
      provider.startDraft.mockReset();
      sessions = [running({ taskLink: link("SHOP-142") })];
    });
    afterEach(() => {
      sessions = [];
    });

    it("starts a session from a task with its link and no text of its own", async () => {
      await setAgents(true, false, false, false, false, true, list);
      const onOpenArea = renderAreas({ area: "tasks" });
      const detail = await openTask("Add a coupon");
      fireEvent.click(detail.getByRole("button", { name: "Start session" }));
      expect(provider.startDraft).toHaveBeenCalledWith("key-a", "", link("SHOP-7"));
      expect(onOpenArea).toHaveBeenCalledWith("sessions");
    });

    it("opens a linked session", async () => {
      await setAgents(true, false, false, false, false, true, list);
      const onOpenArea = renderAreas({ area: "tasks" });
      const detail = await openTask("Fix the cart");
      fireEvent.click(detail.getByRole("button", { name: "Open session" }));
      await waitFor(() => expect(provider.open).toHaveBeenCalledWith("s1"));
      expect(onOpenArea).toHaveBeenCalledWith("sessions");
    });

    it("still shows links with agents off, and nothing that needs an agent", async () => {
      await setAgents(false, false, false, false, false, true, { ...list, agent_session_list: sessions });
      renderAreas({ area: "tasks", sessions: null });
      const detail = await openTask("Fix the cart");
      expect(await detail.findByText("Fix")).toBeInTheDocument();
      expect(detail.getByRole("button", { name: /^Unlink/ })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /^(Open|Start) session/ })).toBeNull();
    });
  });
});

describe("ProjectAreas", () => {
  beforeEach(async () => {
    resetInvokeMock();
    mockInvoke({ list_app_plugins: [] });
    await act(() => refreshPlugins());
    resetSessionColumnWidthsForTests();
    resetAgentSessionsEnabledForTests();
    sessions = [];
    provider.projectFilter = "key-a";
    provider.startDraft.mockReset();
    saveDraft("key-a", EMPTY_DRAFT);
  });

  it("opens a new session with a dev server's output", async () => {
    await setAgents(true, true);
    const onOpenArea = renderAreas({ area: "servers" });
    fireEvent.click(screen.getByRole("button", { name: "Send to agent" }));
    expect(provider.startDraft).toHaveBeenCalledWith("key-a", "the log");
    expect(onOpenArea).toHaveBeenCalledWith("sessions");
  });

  it("keeps unsent text when a dev server's output is added", async () => {
    saveDraft("key-a", { text: "half a thought", files: [] });
    await setAgents(true, true);
    renderAreas({ area: "servers" });
    fireEvent.click(screen.getByRole("button", { name: "Send to agent" }));
    expect(provider.startDraft).toHaveBeenCalledWith("key-a", "half a thought\n\nthe log");
  });

  it("offers no Send to agent while agents are off or the project is read-only", async () => {
    await setAgents(false, true);
    renderAreas({ area: "servers" });
    expect(screen.getByTestId("servers-pane")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send to agent" })).toBeNull();
    cleanup();
    await setAgents(true, true);
    renderAreas({ area: "servers", readOnly: true });
    expect(screen.getByTestId("servers-pane")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send to agent" })).toBeNull();
  });

  it("shows no session list while the provider still shows the previous project", async () => {
    await setAgents(true);
    provider.projectFilter = "key-b";
    renderAreas({ area: "sessions" });
    expect(screen.getByRole("group", { name: "Project area" })).toBeInTheDocument();
    expect(screen.queryByTestId("sessions-pane")).toBeNull();
    expect(screen.queryByTestId("session-list")).toBeNull();
    expect(screen.getByTestId("settings-area")).not.toBeVisible();
  });

  it("shows Settings with a switcher while agents are on, and asks for Sessions on click", async () => {
    await setAgents(true);
    const onOpenArea = renderAreas();
    expect(screen.getByTestId("settings-area")).toBeVisible();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Settings"]);
    expect(within(switcher).getByRole("button", { name: "Settings" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(switcher).getByRole("button", { name: "Sessions" }));
    expect(onOpenArea).toHaveBeenCalledWith("sessions");
  });

  it("shows the Sessions area with a hidden title and switcher, and keeps the editor mounted", async () => {
    await setAgents(true);
    const onOpenArea = renderAreas({ area: "sessions" });
    expect(await screen.findByTestId("sessions-pane")).toBeInTheDocument();
    const heading = screen.getByRole("heading", { level: 1, name: "alpha" });
    expect(heading).toBeInTheDocument();
    expect(heading).toHaveClass("sr-only");
    expect(screen.getByTestId("settings-area")).not.toBeVisible();
    const switcher = screen.getByRole("group", { name: "Project area" });
    // The editor's top bar, with the project's actions, stays above Sessions.
    const bar = screen.getByTestId("editor-top-bar");
    expect(bar.contains(switcher)).toBe(true);
    expect(within(bar).getByRole("button", { name: "Rebuild" })).toBeVisible();
    // The session list sits under the switcher's bar, so the bar spans it.
    const list = screen.getByTestId("session-list-column");
    expect(within(list).getByTestId("session-list")).toBeInTheDocument();
    expect(switcher.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(list.contains(switcher)).toBe(false);
    expect(within(switcher).getByRole("button", { name: "Sessions" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(switcher).getByRole("button", { name: "Settings" }));
    expect(onOpenArea).toHaveBeenCalledWith("settings");
  });

  it("puts the most urgent session state on the Sessions button", async () => {
    sessions = [running({ id: "s1", activity: "working" }), running({ id: "s2", activity: "question" }), running({ id: "s3", project: "key-b", activity: "waiting" })];
    await setAgents(true);
    renderAreas();
    const button = await screen.findByRole("button", { name: /Sessions Needs you/ });
    expect(button.querySelector("[data-session-state]")).toHaveAttribute("data-session-state", "needsYou");
  });

  it("leaves a paused session out of the Sessions button's state", async () => {
    sessions = [running({ id: "s1", activity: "working" }), running({ id: "s2", activity: "waiting", paused: true })];
    await setAgents(true);
    renderAreas();
    const button = await screen.findByRole("button", { name: /Sessions Working/ });
    expect(button.querySelector("[data-session-state]")).toHaveAttribute("data-session-state", "working");
  });

  it("says why a project without a folder cannot take a session", async () => {
    await setAgents(true);
    renderAreas({ area: "sessions", hasFolder: false });
    expect(await screen.findByTestId("sessions-pane")).toHaveTextContent(/no folder/);
  });

  it("shows Settings only, with no switcher, while agents are off", async () => {
    await setAgents(false);
    renderAreas({ area: "sessions" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByTestId("sessions-pane")).toBeNull();
    expect(screen.queryByRole("group", { name: "Project area" })).toBeNull();
  });

  it("shows Settings while the setting loads, and Sessions once agents read as on", async () => {
    const onOpenArea = renderAreas({ area: "sessions" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByTestId("sessions-pane")).toBeNull();
    expect(screen.queryByRole("group", { name: "Project area" })).toBeNull();
    // The chosen area is not changed while it loads.
    expect(onOpenArea).not.toHaveBeenCalled();
    await setAgents(true);
    expect(screen.getByTestId("sessions-pane")).toBeInTheDocument();
  });

  it("gives the new project wizard no switcher", async () => {
    await setAgents(true);
    renderAreas({ projectKey: null, area: "sessions" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByRole("group", { name: "Project area" })).toBeNull();
  });

  it("adds Servers after Settings while the Dev Servers plugin is on, and asks for it on click", async () => {
    await setAgents(true, true);
    const onOpenArea = renderAreas();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Settings", "Servers"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Servers" }));
    expect(onOpenArea).toHaveBeenCalledWith("servers");
  });

  it("shows Settings | Servers while agents are off and the Dev Servers plugin is on", async () => {
    await setAgents(false, true);
    renderAreas();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Settings", "Servers"]);
  });

  it("shows the project's servers in the Servers area, and keeps the editor mounted", async () => {
    await setAgents(false, true);
    renderAreas({ area: "servers" });
    expect(screen.getByTestId("servers-pane")).toHaveTextContent("key-a /a");
    expect(screen.getByTestId("settings-area")).not.toBeVisible();
    // The editor's own Servers tool tab leaves its panel out meanwhile.
    expect(screen.getByTestId("editor")).toHaveAttribute("data-servers-area-shown", "true");
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getByRole("button", { name: "Servers" })).toHaveAttribute("aria-pressed", "true");
  });

  it("shows the project's scripts only while the Scripts plugin is on", async () => {
    await setAgents(false, false, false, false, true);
    const onOpenArea = renderAreas({ area: "scripts" });
    expect(screen.getByTestId("scripts-pane")).toHaveTextContent("key-a");
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(onOpenArea).toHaveBeenCalledWith("settings");
    await setAgents(false, true);
    expect(screen.queryByTestId("scripts-pane")).toBeNull();
    expect(screen.queryByRole("button", { name: "Scripts" })).toBeNull();
  });

  it("says why a project without a folder cannot run scripts", async () => {
    await setAgents(false, false, false, false, true);
    renderAreas({ area: "scripts", directory: null, hasFolder: false });
    expect(screen.queryByTestId("scripts-pane")).toBeNull();
    expect(screen.getByText(/has no folder, so it cannot run scripts/)).toBeInTheDocument();
  });

  it("says why a project without a folder cannot run dev servers", async () => {
    await setAgents(false, true);
    renderAreas({ area: "servers", directory: null, hasFolder: false });
    expect(screen.queryByTestId("servers-pane")).toBeNull();
    expect(screen.getByText(/no folder/)).toBeInTheDocument();
  });

  it("shows Settings for a saved Servers area while the Dev Servers plugin is off", async () => {
    await setAgents(true, false);
    const onOpenArea = renderAreas({ area: "servers" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByTestId("servers-pane")).toBeNull();
    expect(screen.getByTestId("editor")).toHaveAttribute("data-servers-area-shown", "false");
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).queryByRole("button", { name: "Servers" })).toBeNull();
    expect(within(switcher).getByRole("button", { name: "Settings" })).toHaveAttribute("aria-pressed", "true");
    expect(onOpenArea).not.toHaveBeenCalled();
  });

  it("gives the new project wizard no Servers area", async () => {
    await setAgents(false, true);
    renderAreas({ projectKey: null, area: "servers" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByRole("group", { name: "Project area" })).toBeNull();
  });

  it("adds Pull Requests last while the GitHub plugin is on, and asks for it on click", async () => {
    await setAgents(true, true, true);
    const onOpenArea = renderAreas();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Settings", "Servers", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Pull Requests" }));
    expect(onOpenArea).toHaveBeenCalledWith("pulls");
  });

  it("shows the project's pull requests in the Pull Requests area, and keeps the editor mounted", async () => {
    await setAgents(false, false, true);
    renderAreas({ area: "pulls" });
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent("project key-a");
    expect(screen.getByTestId("settings-area")).not.toBeVisible();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Settings", "Pull Requests"]);
    expect(within(switcher).getByRole("button", { name: "Pull Requests" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(screen.getByTestId("pulls-pane")).getByRole("button", { name: "Review" }));
    expect(onOpenSession).toHaveBeenCalledWith("key-a");
  });

  it("shows Settings for a saved Pull Requests area while the GitHub plugin is off", async () => {
    await setAgents(true, false, false);
    const onOpenArea = renderAreas({ area: "pulls" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByTestId("pulls-pane")).toBeNull();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).queryByRole("button", { name: "Pull Requests" })).toBeNull();
    expect(onOpenArea).not.toHaveBeenCalled();
  });

  it("gives the new project wizard no Pull Requests area", async () => {
    await setAgents(false, false, true);
    renderAreas({ projectKey: null, area: "pulls" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByTestId("pulls-pane")).toBeNull();
    expect(screen.queryByRole("group", { name: "Project area" })).toBeNull();
  });

  it("adds Git after Pull Requests while the Git plugin is on, and asks for it on click", async () => {
    await setAgents(true, true, true, true);
    const onOpenArea = renderAreas();
    const switcher = screen.getByRole("group", { name: "Project area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Settings", "Servers", "Pull Requests", "Git"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Git" }));
    expect(onOpenArea).toHaveBeenCalledWith("git");
  });

  it("shows the project's repository in the Git area, and keeps the editor mounted", async () => {
    await setAgents(false, false, false, true);
    renderAreas({ area: "git" });
    expect(screen.getByTestId("git-pane")).toHaveTextContent("key-a");
    expect(screen.getByTestId("settings-area")).not.toBeVisible();
  });

  it("links the Git area to the project's sessions and pull requests while those are on", async () => {
    await setAgents(true, false, true, true);
    const onOpenArea = renderAreas({ area: "git" });
    fireEvent.click(screen.getByRole("button", { name: "Pulls link" }));
    expect(onOpenArea).toHaveBeenCalledWith("pulls");
    fireEvent.click(screen.getByRole("button", { name: "Session link" }));
    expect(provider.open).toHaveBeenCalledWith("s1");
    expect(onOpenArea).toHaveBeenCalledWith("sessions");
  });

  it("gives the Git area no links while agents and the GitHub plugin are off", async () => {
    await setAgents(false, false, false, true);
    renderAreas({ area: "git" });
    expect(screen.queryByRole("button", { name: "Pulls link" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Session link" })).toBeNull();
  });

  it("says a project with no folder has no repository", async () => {
    await setAgents(false, false, false, true);
    renderAreas({ area: "git", directory: null, hasFolder: false });
    expect(screen.queryByTestId("git-pane")).toBeNull();
    expect(screen.getByText("This project has no folder, so it has no repository to show.")).toBeInTheDocument();
  });

  it("shows Settings for a saved Git area while the Git plugin is off", async () => {
    await setAgents(true);
    renderAreas({ area: "git" });
    expect(screen.getByTestId("settings-area")).toBeVisible();
    expect(screen.queryByTestId("git-pane")).toBeNull();
  });

  it("gives the new project wizard no Git area", async () => {
    await setAgents(false, false, false, true);
    renderAreas({ projectKey: null, area: "git" });
    expect(screen.queryByTestId("git-pane")).toBeNull();
    expect(screen.queryByRole("group", { name: "Project area" })).toBeNull();
  });
});
