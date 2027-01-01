/**
 * App-level Workspace navigation: the open project's area, the project tree
 * sidebar and the session provider wiring. The pages themselves are stubs
 * that report what App passes them.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useEffect, useState, type ReactNode } from "react";
import { mockInvoke, resetInvokeMock } from "./test/tauriMock";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "./lib/agentSessionsSetting";
import { loadAgentMapEnabled, resetAgentMapEnabledForTests } from "./lib/agentMapSetting";
import { resetSessionColumnWidthsForTests } from "./lib/useSessionColumnWidths";
import { refreshPlugins, resetPluginsForTests } from "./plugins/usePlugin";
import { clearTasks, projectTasks, refreshTasks } from "./plugins/tasks/tasksStore";
import { link, task, taskList } from "./plugins/tasks/fixtures";
import { requestShowTask } from "./plugins/tasks/showTask";
import { changeLink, forgetLastLink } from "./plugins/tasks/taskLinks";
import type { ScopeKeysState } from "./lib/sessionScope";
import { LAST_AREAS_STORAGE_KEY } from "./lib/projectAreas";
import { INBOX_STORAGE_KEY } from "./plugins/github-prs/inboxStore";
import type { ProjectArea } from "./lib/projectAreas";
import { setUi2 } from "./lib/ui2";
import { LIBRARY_GROUPS } from "./lib/libraryGroups";

/** What App last passed the session provider. */
const provider = vi.hoisted(() => ({ active: false, project: null as string | null }));
/** How many times the project tree mounted. */
const tree = vi.hoisted(() => ({ mounts: 0 }));

vi.mock("./pages/utilities/agent-sessions/AgentSessionsProvider", () => ({
  AgentSessionsProvider: ({ active, project, children }: { active: boolean; project: string | null; children: ReactNode }) => {
    provider.active = active;
    provider.project = project;
    return <>{children}</>;
  },
  useAgentSessions: () => ({ showNew: () => {} }),
}));
vi.mock("./components/WorkspaceSidebar", () => ({
  default: ({
    onNavigateToProject,
    onFilterByGroup,
  }: {
    onNavigateToProject: (key: string) => void;
    onFilterByGroup: (group: string | null) => void;
  }) => {
    useEffect(() => {
      tree.mounts += 1;
    }, []);
    return (
      <div data-testid="tree">
        <button onClick={() => onNavigateToProject("key-a")}>tree key-a</button>
        <button onClick={() => onNavigateToProject("key-b")}>tree key-b</button>
        <button onClick={() => onFilterByGroup("Core")}>filter Core</button>
      </div>
    );
  },
}));
vi.mock("./pages/workspace/AllSessions", () => ({
  default: ({ onOpenScopeSettings, onShowScopeProjects, onShowScopePulls }: { onOpenScopeSettings: () => void; onShowScopeProjects: () => void; onShowScopePulls?: () => void }) => (
    <div data-testid="all-sessions" data-pulls={String(onShowScopePulls !== undefined)}>
      <button onClick={onOpenScopeSettings}>back from all sessions</button>
      <button onClick={onShowScopeProjects}>sessions to projects</button>
      <button onClick={() => onShowScopePulls?.()}>sessions to pulls</button>
    </div>
  ),
}));
vi.mock("./pages/workspace/AllAgentMap", () => ({
  default: ({ scope, onShowScopeSessions, onOpenScopeSettings }: { scope: string | null; onShowScopeSessions: () => void; onOpenScopeSettings: () => void }) => (
    <div data-testid="all-map" data-scope={scope ?? ""}>
      <button onClick={onShowScopeSessions}>map to sessions</button>
      <button onClick={onOpenScopeSettings}>back from map</button>
    </div>
  ),
}));
vi.mock("./pages/workspace/AllQueues", () => ({
  default: ({ onShowScopeSessions }: { onShowScopeSessions: () => void }) => (
    <div data-testid="all-queues">
      <button onClick={onShowScopeSessions}>queues to sessions</button>
    </div>
  ),
}));
vi.mock("./plugins/github-prs/useInboxPoller", () => ({
  InboxPoller: () => <div data-testid="inbox-poller" />,
}));
vi.mock("./plugins/github-prs/InboxTaskLog", () => ({ InboxTaskLog: () => null }));
vi.mock("./pages/workspace/AllPullRequests", () => ({
  default: ({
    scope,
    scopeKeys,
    onOpenScopeSettings,
    onShowScopeSessions,
  }: {
    scope: string | null;
    scopeKeys: ScopeKeysState;
    onOpenScopeSettings: () => void;
    onShowScopeSessions?: () => void;
  }) => (
    <div
      data-testid="all-pulls"
      data-scope={scope ?? ""}
      data-keys={scopeKeys.status === "ready" ? [...scopeKeys.keys].join(",") : scopeKeys.status}
      data-sessions={String(onShowScopeSessions !== undefined)}
    >
      <button onClick={onOpenScopeSettings}>back from all pulls</button>
    </div>
  ),
}));
vi.mock("./pages/workspace/Projects", () => ({
  default: function ProjectsStub(props: {
    initialProject?: string | null;
    onInitialProjectConsumed?: () => void;
    onActiveProjectChange?: (key: string | null) => void;
    projectArea?: ProjectArea;
    onOpenProjectArea?: (key: string, area: ProjectArea) => void;
    onShowScopeSessions?: () => void;
    onShowScopeMap?: () => void;
    onShowScopeQueues?: () => void;
    onShowScopePulls?: () => void;
    onManageLinearKeys?: (key: string) => void;
  }) {
    const [key, setKey] = useState<string | null>(null);
    useEffect(() => {
      props.onActiveProjectChange?.(key);
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [key]);
    useEffect(() => {
      if (!props.initialProject) return;
      setKey(props.initialProject);
      props.onInitialProjectConsumed?.();
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [props.initialProject]);
    return (
      <div
        data-testid="projects"
        data-key={key ?? ""}
        data-area={props.projectArea}
        data-scope-pulls={String(props.onShowScopePulls !== undefined)}
      >
        <button onClick={() => key && props.onOpenProjectArea?.(key, "pulls")}>to pulls</button>
        <button onClick={() => props.onShowScopePulls?.()}>show scope pulls</button>
        <button onClick={() => key && props.onOpenProjectArea?.(key, "sessions")}>to sessions</button>
        <button onClick={() => key && props.onOpenProjectArea?.(key, "settings")}>to settings</button>
        <button onClick={() => key && props.onManageLinearKeys?.(key)}>manage keys</button>
        <button onClick={() => setKey(null)}>to front page</button>
        <button onClick={() => props.onShowScopeSessions?.()}>show scope sessions</button>
        {props.onShowScopeQueues && <button onClick={() => props.onShowScopeQueues?.()}>show queues</button>}
        {props.onShowScopeMap && <button onClick={() => props.onShowScopeMap?.()}>show scope map</button>}
      </div>
    );
  },
}));
vi.mock("./pages/workspace/Templates", () => ({ default: () => <h1>Templates page</h1> }));
vi.mock("./pages/workspace/Profiles", () => ({ default: () => <h1>Profiles page</h1> }));
vi.mock("./pages/workspace/Contexts", () => ({ default: () => <h1>Contexts page</h1> }));
vi.mock("./pages/workspace/Instructions", () => ({ default: () => <h1>Instructions page</h1> }));
vi.mock("./pages/workspace/Rules", () => ({ default: () => <h1>Rules page</h1> }));
vi.mock("./pages/workspace/Subagents", () => ({ default: () => <h1>Sub-Agents page</h1> }));
vi.mock("./pages/workspace/Commands", () => ({ default: () => <h1>Commands page</h1> }));
vi.mock("./pages/workspace/Hooks", () => ({ default: () => <h1>Hooks page</h1> }));
vi.mock("./pages/workspace/Skills", () => ({ default: () => <h1>Skills page</h1> }));
vi.mock("./pages/workspace/Integrations", () => ({
  default: ({
    initialIntegration,
    onBrowseDiscover,
    tasksProject,
    onBackToTasks,
    onForgetTasksProject,
  }: {
    initialIntegration?: string | null;
    onBrowseDiscover: () => void;
    tasksProject?: string | null;
    onBackToTasks?: () => void;
    onForgetTasksProject?: () => void;
  }) => (
    <>
      <p>tasks project: {tasksProject ?? "none"}</p>
      <button onClick={onBackToTasks}>back to tasks</button>
      <button onClick={onForgetTasksProject}>close drawer</button>
      <h1>Integrations page</h1>
      <p>open: {initialIntegration ?? "none"}</p>
      <button onClick={onBrowseDiscover}>browse</button>
    </>
  ),
}));
vi.mock("./pages/discover/DiscoverIntegrations", () => ({
  default: ({ onOpenInLibrary }: { onOpenInLibrary: (id: string) => void }) => (
    <>
      <h1>Discover Integrations page</h1>
      <button onClick={() => onOpenInLibrary("linear-id")}>view linear</button>
    </>
  ),
}));
vi.mock("./pages/workspace/McpServers", () => ({ default: () => <h1>MCP Servers page</h1> }));
vi.mock("./pages/workspace/Providers", () => ({ default: () => <h1>Providers page</h1> }));
vi.mock("./pages/workspace/Tools", () => ({ default: () => <h1>Tools page</h1> }));
vi.mock("./pages/library/Library", () => ({ default: () => <div data-testid="library" /> }));
vi.mock("./contexts/UpdateContext", () => ({ UpdateProvider: ({ children }: { children: ReactNode }) => <>{children}</> }));
vi.mock("./components/UpdateToast", () => ({ default: () => null }));
vi.mock("./components/WhatsNewModal", () => ({ default: () => null }));
vi.mock("./components/SettingsFileBanner", () => ({ default: () => null }));
vi.mock("./components/RemoteInstallDialog", () => ({
  default: ({ isOpen, repo }: { isOpen: boolean; repo: string }) => (isOpen ? <div>install {repo}</div> : null),
}));
vi.mock("./components/TaskLog", () => ({ default: () => null }));
vi.mock("./components/Snowfall", () => ({ Snowfall: () => null, SnowButton: () => null }));
vi.mock("./pages/FirstRunWizard", () => ({ default: () => null }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: () => Promise.resolve("0.0.0") }));
vi.mock("./contexts/ProfileContext", () => ({
  ProfileProvider: ({ children }: { children: ReactNode }) => <>{children}</>,
  useCurrentUser: () => ({ profile: null, userId: "test-user", isLoaded: true }),
}));
vi.mock("./contexts/TaskLogContext", () => ({
  TaskLogProvider: ({ children }: { children: ReactNode }) => <>{children}</>,
  useTaskLog: () => ({ isVisible: false, show: () => {}, dismiss: () => {} }),
}));
vi.mock("./lib/analytics", () => ({
  initAnalytics: () => Promise.resolve(),
  setAnalyticsEnabled: () => {},
  trackNavigation: () => {},
}));

import App from "./App";

/** Invoke routes for a mounted App: settings, the GitHub plugin, and a group "Core" holding key-a. */
function appRoutes(agentsEnabled: boolean, pullsEnabled: boolean, mapEnabled: boolean) {
  return {
    read_settings: { agent_sessions_enabled: agentsEnabled, agent_map_enabled: mapEnabled, wizard_completed: true },
    agent_session_list: [],
    list_app_plugins: [{ id: "github_prs", enabled: pullsEnabled }],
    get_project_summaries: [
      { name: "a", local_key: "key-a", id: "id-a", directory: "/a" },
      { name: "b", local_key: "key-b", id: "id-b", directory: "/b" },
    ],
    list_groups: ["Core"],
    read_group: JSON.stringify({ name: "Core", projects: ["key-a"] }),
  };
}

async function mountApp(agentsEnabled: boolean, pullsEnabled = false, mapEnabled = true) {
  mockInvoke(appRoutes(agentsEnabled, pullsEnabled, mapEnabled));
  await act(() => loadAgentSessionsEnabled());
  await act(() => loadAgentMapEnabled());
  await act(() => refreshPlugins());
  render(<App />);
  await screen.findByTestId("projects");
}

const projects = () => screen.getByTestId("projects");

async function openFromTree(key: string) {
  fireEvent.click(screen.getByRole("button", { name: `tree ${key}` }));
  await waitFor(() => expect(projects()).toHaveAttribute("data-key", key));
}

describe("App Workspace navigation", () => {
  beforeEach(() => {
    resetInvokeMock();
    resetAgentSessionsEnabledForTests();
    resetAgentMapEnabledForTests();
    resetPluginsForTests();
    localStorage.clear();
    resetSessionColumnWidthsForTests();
    tree.mounts = 0;
    provider.active = false;
    provider.project = null;
  });

  it("opens Discover Integrations for a saved Collections tab, and leads on to the Library", async () => {
    localStorage.setItem("automatic.activeTab", "discover-collections");
    localStorage.setItem("automatic.activeSection", "discover");
    mockInvoke(appRoutes(false, false, true));
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Discover Integrations page" })).toBeInTheDocument();
    expect(localStorage.getItem("automatic.activeTab")).toBe("discover-integrations");

    fireEvent.click(screen.getByRole("button", { name: "view linear" }));
    expect(screen.getByRole("heading", { name: "Integrations page" })).toBeInTheDocument();
    expect(screen.getByText("open: linear-id")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "browse" }));
    expect(screen.getByRole("heading", { name: "Discover Integrations page" })).toBeInTheDocument();
  });

  it("goes from Tasks to Linear's API keys and back, until the drawer closes, the user leaves or Tasks is off", async () => {
    mockInvoke({ ...appRoutes(false, false, true), list_app_plugins: [{ id: "tasks", enabled: true }] });
    await act(() => refreshPlugins());
    render(<App />);
    await screen.findByTestId("projects");
    await openFromTree("key-a");
    const manage = () => fireEvent.click(screen.getByRole("button", { name: "manage keys" }));
    manage();
    expect(screen.getByText("open: linear")).toBeInTheDocument();
    expect(screen.getByText("tasks project: key-a")).toBeInTheDocument();
    expect(JSON.stringify({ ...localStorage })).not.toContain("tasksProject");

    fireEvent.click(screen.getByRole("button", { name: "back to tasks" }));
    await waitFor(() => expect(projects()).toHaveAttribute("data-key", "key-a"));
    expect(projects()).toHaveAttribute("data-area", "tasks");

    manage();
    fireEvent.click(screen.getByRole("button", { name: "close drawer" }));
    expect(screen.getByText("tasks project: none")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "browse" }));
    fireEvent.click(screen.getByRole("button", { name: "view linear" }));
    expect(screen.getByText("tasks project: none")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "back to tasks" }));
    expect(screen.getByRole("heading", { name: "Integrations page" })).toBeInTheDocument();
  });

  it("opens a project's Tasks area when a session asks for its task, and offers Undo for a link", async () => {
    mockInvoke({ ...appRoutes(false, false, true), list_app_plugins: [{ id: "tasks", enabled: true }] });
    await act(() => refreshPlugins());
    render(<App />);
    await screen.findByTestId("projects");
    await openFromTree("key-b");
    act(() => requestShowTask({ project: "key-a", taskId: "t1" }));
    await waitFor(() => expect(projects()).toHaveAttribute("data-key", "key-a"));
    expect(projects()).toHaveAttribute("data-area", "tasks");
    await act(() => changeLink({ id: "s1", title: "My session" }, null, link("A-1")));
    expect(screen.getByText("“My session” linked to A-1")).toBeInTheDocument();
    act(() => forgetLastLink());
  });

  it("offers no way back to Tasks once the plugin is off, and drops the tasks it read", async () => {
    const plugins = (tasks: boolean) =>
      mockInvoke({
        ...appRoutes(false, false, true),
        list_app_plugins: [{ id: "tasks", enabled: tasks }],
        list_project_tasks: taskList([task("A-1")]),
      });
    clearTasks();
    plugins(true);
    await act(() => refreshPlugins());
    render(<App />);
    await screen.findByTestId("projects");
    await openFromTree("key-a");
    fireEvent.click(screen.getByRole("button", { name: "manage keys" }));
    expect(screen.getByText("tasks project: key-a")).toBeInTheDocument();
    await act(() => refreshTasks("key-a", { asked: true }));
    expect(projectTasks("key-a").list).not.toBeNull();
    plugins(false);
    await act(() => refreshPlugins());
    expect(screen.getByText("tasks project: none")).toBeInTheDocument();
    expect(projectTasks("key-a").list).toBeNull();
  });

  it("keeps the project tree one width in every area, activates sessions only in a Sessions area, and never remounts the tree", async () => {
    localStorage.setItem("automatic.sessionColumns", JSON.stringify({ projects: 260, sessions: 300 }));
    await mountApp(true);
    const treeWidth = () => screen.getByRole("separator", { name: "Resize the project tree" }).getAttribute("aria-valuenow");
    expect(treeWidth()).toBe("260");
    await openFromTree("key-a");
    expect(projects()).toHaveAttribute("data-area", "settings");
    expect(treeWidth()).toBe("260");
    expect(provider.active).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "to sessions" }));
    expect(projects()).toHaveAttribute("data-area", "sessions");
    expect(treeWidth()).toBe("260");
    expect(provider).toEqual({ active: true, project: "key-a" });

    fireEvent.click(screen.getByRole("button", { name: "to settings" }));
    expect(provider.active).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "to sessions" }));
    fireEvent.click(screen.getByRole("button", { name: "to front page" }));
    await waitFor(() => expect(provider.active).toBe(false));
    expect(treeWidth()).toBe("260");
    expect(tree.mounts).toBe(1);
  });

  it("shows an install link that arrived before the page listened", async () => {
    let waiting: unknown = { repo: "acme/toolkit", git_ref: null, directory: null };
    mockInvoke({
      ...appRoutes(true, false, true),
      take_install_link: () => {
        const link = waiting;
        waiting = null;
        return link;
      },
    });
    render(<App />);
    expect(await screen.findByText("install acme/toolkit")).toBeInTheDocument();
  });

  it("opens the next project from the tree on Sessions while a Sessions area shows", async () => {
    await mountApp(true);
    await openFromTree("key-a");
    fireEvent.click(screen.getByRole("button", { name: "to sessions" }));
    await openFromTree("key-b");
    expect(projects()).toHaveAttribute("data-area", "sessions");
    expect(provider).toEqual({ active: true, project: "key-b" });
  });

  it("reopens the last project on its last area when the user comes back to Workspace", async () => {
    await mountApp(true);
    await openFromTree("key-a");
    fireEvent.click(screen.getByRole("button", { name: "to sessions" }));
    fireEvent.click(screen.getByRole("button", { name: "Library" }));
    await screen.findByTestId("library");
    expect(provider.active).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Workspace" }));
    await waitFor(() => expect(projects()).toHaveAttribute("data-key", "key-a"));
    expect(projects()).toHaveAttribute("data-area", "sessions");
    expect(provider.active).toBe(true);
  });

  it("groups the Library sidebar in UI 2.0, and keeps the open screen when the look changes", async () => {
    await mountApp(true);
    fireEvent.click(screen.getByRole("button", { name: "Library" }));
    const overview = await screen.findByTestId("library");
    expect(screen.getByText("My Library")).toBeInTheDocument();

    act(() => setUi2(true));
    try {
      expect(screen.queryByText("My Library")).toBeNull();
      const group = screen.getByText("Connect").parentElement!;
      expect(within(group).getAllByRole("button").map((b) => b.textContent)).toEqual(["Integrations", "MCP Servers", "Providers", "Tools"]);
      expect(screen.getByTestId("library")).toBe(overview);
    } finally {
      act(() => setUi2(false));
    }
    expect(screen.getByText("My Library")).toBeInTheDocument();
  });

  describe("in UI 2.0", () => {
    beforeEach(() => setUi2(true));
    afterEach(() => act(() => setUi2(false)));

    it("opens the page of every item in the grouped Library sidebar", async () => {
      await mountApp(true);
      fireEvent.click(screen.getByRole("button", { name: "Library" }));
      await screen.findByTestId("library");
      for (const { title, sections } of LIBRARY_GROUPS) {
        for (const section of sections) {
          const group = screen.getByText(title).parentElement!;
          fireEvent.click(within(group).getByRole("button", { name: section.title }));
          expect(screen.getByRole("heading", { name: `${section.title} page` })).toBeInTheDocument();
        }
      }
    });

    it("draws the top bar's Discover links without the brand fill", async () => {
      await mountApp(true);
      fireEvent.click(screen.getByRole("button", { name: "Library" }));
      for (const [item, link] of [["Skills", "Skill Store"], ["Templates", "Discover Templates"], ["Integrations", "Discover Integrations"], ["MCP Servers", "Discover MCP Servers"]]) {
        fireEvent.click(screen.getByRole("button", { name: item }));
        // Themes style .bg-brand outside the layers, so a ui2: class cannot undo it.
        expect(screen.getByRole("button", { name: link })).not.toHaveClass("bg-brand");
      }
    });
  });

  it("keeps a project on Settings, with no session column, while agents are off", async () => {
    localStorage.setItem(LAST_AREAS_STORAGE_KEY, JSON.stringify({ "key-a": "sessions" }));
    await mountApp(false);
    await openFromTree("key-a");
    expect(screen.queryByTestId("session-list")).toBeNull();
    expect(provider.active).toBe(false);
    // The saved area is kept for when agents are on again.
    expect(JSON.parse(localStorage.getItem(LAST_AREAS_STORAGE_KEY) ?? "{}")).toEqual({ "key-a": "sessions" });
  });

  it("opens All sessions with every project's sessions, and goes back to the front page", async () => {
    await mountApp(true);
    await openFromTree("key-a");
    fireEvent.click(screen.getByRole("button", { name: "to front page" }));
    fireEvent.click(screen.getByRole("button", { name: "show scope sessions" }));
    expect(await screen.findByTestId("all-sessions")).toBeInTheDocument();
    expect(provider).toEqual({ active: true, project: null });

    fireEvent.click(screen.getByRole("button", { name: "back from all sessions" }));
    await screen.findByTestId("projects");
    expect(projects()).toHaveAttribute("data-key", "");
    expect(provider.active).toBe(false);
  });

  it("shows a loading state for a saved All sessions tab until the setting loads, without moving", async () => {
    localStorage.setItem("automatic.activeTab", "all-sessions");
    mockInvoke({
      read_settings: { agent_sessions_enabled: true, wizard_completed: true },
      agent_session_list: [],
    });
    render(<App />);
    expect(screen.getByText("Loading sessions…")).toBeInTheDocument();
    expect(localStorage.getItem("automatic.activeTab")).toBe("all-sessions");
    await act(() => loadAgentSessionsEnabled());
    expect(await screen.findByTestId("all-sessions")).toBeInTheDocument();
    expect(screen.queryByText("Loading sessions…")).toBeNull();
  });

  it("opens the Agent Map with the session provider on for every project, then Sessions and back to the front page", async () => {
    await mountApp(true);
    fireEvent.click(screen.getByRole("button", { name: "show scope map" }));
    expect(await screen.findByTestId("all-map")).toBeInTheDocument();
    expect(provider).toEqual({ active: true, project: null });
    expect(localStorage.getItem("automatic.activeTab")).toBe("all-map");

    fireEvent.click(screen.getByRole("button", { name: "map to sessions" }));
    expect(await screen.findByTestId("all-sessions")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "back from all sessions" }));
    await screen.findByTestId("projects");
    fireEvent.click(screen.getByRole("button", { name: "show scope map" }));
    fireEvent.click(await screen.findByRole("button", { name: "back from map" }));
    await screen.findByTestId("projects");
    expect(provider.active).toBe(false);
  });

  it("opens Queues with the session provider on for every project, and a group filter leaves it for the group's sessions", async () => {
    await mountApp(true);
    fireEvent.click(screen.getByRole("button", { name: "show queues" }));
    expect(await screen.findByTestId("all-queues")).toBeInTheDocument();
    expect(provider).toEqual({ active: true, project: null });
    expect(localStorage.getItem("automatic.activeTab")).toBe("all-queues");

    fireEvent.click(screen.getByRole("button", { name: "filter Core" }));
    expect(await screen.findByTestId("all-sessions")).toBeInTheDocument();
    expect(screen.queryByTestId("all-queues")).toBeNull();

    // The group's own pages have no Queues.
    fireEvent.click(screen.getByRole("button", { name: "sessions to projects" }));
    await screen.findByTestId("projects");
    expect(screen.queryByRole("button", { name: "show queues" })).toBeNull();
  });

  it("hides Queues and leaves a saved Queues tab for the front page when agents are off", async () => {
    localStorage.setItem("automatic.activeTab", "all-queues");
    await mountApp(false);
    expect(screen.queryByTestId("all-queues")).toBeNull();
    expect(screen.queryByRole("button", { name: "show queues" })).toBeNull();
    await waitFor(() => expect(localStorage.getItem("automatic.activeTab")).toBe("projects"));
  });

  it("hides the Map button and leaves a saved Agent Map tab when the map setting is off", async () => {
    localStorage.setItem("automatic.activeTab", "all-map");
    await mountApp(true, false, false);
    expect(screen.queryByRole("button", { name: "show scope map" })).toBeNull();
    expect(screen.queryByTestId("all-map")).toBeNull();
    await waitFor(() => expect(localStorage.getItem("automatic.activeTab")).toBe("projects"));
  });

  it("leaves a saved Agent Map tab for the front page when agents are off", async () => {
    localStorage.setItem("automatic.activeTab", "all-map");
    await mountApp(false);
    expect(screen.queryByTestId("all-map")).toBeNull();
    await waitFor(() => expect(localStorage.getItem("automatic.activeTab")).toBe("projects"));
  });

  it("leaves a saved All sessions tab for the front page when agents are off", async () => {
    localStorage.setItem("automatic.activeTab", "all-sessions");
    await mountApp(false);
    expect(screen.queryByTestId("all-sessions")).toBeNull();
  });

  it("passes no Pull Requests callbacks and runs no inbox refresh while the GitHub plugin is off, and does both while it is on", async () => {
    await mountApp(true, false);
    expect(projects()).toHaveAttribute("data-scope-pulls", "false");
    expect(screen.queryByTestId("inbox-poller")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "show scope sessions" }));
    expect(await screen.findByTestId("all-sessions")).toHaveAttribute("data-pulls", "false");

    mockInvoke(appRoutes(true, true, true));
    await act(() => refreshPlugins());
    expect(screen.getByTestId("all-sessions")).toHaveAttribute("data-pulls", "true");
    // The background refresh of the inbox runs only while the plugin is on.
    expect(screen.getByTestId("inbox-poller")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "sessions to pulls" }));
    const pulls = await screen.findByTestId("all-pulls");
    expect(pulls).toHaveAttribute("data-keys", "all");
    expect(pulls).toHaveAttribute("data-sessions", "true");
  });

  it("forgets the stored pull request list once plugin state reads the GitHub plugin as off, and keeps it while on", async () => {
    localStorage.setItem(INBOX_STORAGE_KEY, "stored list");
    await mountApp(true, true);
    expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBe("stored list");

    mockInvoke(appRoutes(true, false, true));
    await act(() => refreshPlugins());
    await waitFor(() => expect(localStorage.getItem(INBOX_STORAGE_KEY)).toBeNull());
  });

  it("opens All pull requests from the front page and goes back to the front page from its Settings", async () => {
    await mountApp(false, true);
    await openFromTree("key-a");
    fireEvent.click(screen.getByRole("button", { name: "to front page" }));
    expect(projects()).toHaveAttribute("data-scope-pulls", "true");
    fireEvent.click(screen.getByRole("button", { name: "show scope pulls" }));
    const pulls = await screen.findByTestId("all-pulls");
    expect(pulls).toHaveAttribute("data-sessions", "false");
    expect(localStorage.getItem("automatic.activeTab")).toBe("all-pulls");

    fireEvent.click(screen.getByRole("button", { name: "back from all pulls" }));
    await screen.findByTestId("projects");
    expect(projects()).toHaveAttribute("data-key", "");
  });

  it("gives All pull requests a group's project keys, after they are read", async () => {
    await mountApp(false, true);
    fireEvent.click(screen.getByRole("button", { name: "show scope pulls" }));
    await screen.findByTestId("all-pulls");
    fireEvent.click(screen.getByRole("button", { name: "filter Core" }));
    expect(screen.getByTestId("all-pulls")).toHaveAttribute("data-scope", "Core");
    await waitFor(() => expect(screen.getByTestId("all-pulls")).toHaveAttribute("data-keys", "key-a"));
  });

  it("opens the next project from the tree on Pull Requests from a Pull Requests area or All pull requests", async () => {
    await mountApp(false, true);
    await openFromTree("key-a");
    fireEvent.click(screen.getByRole("button", { name: "to pulls" }));
    expect(projects()).toHaveAttribute("data-area", "pulls");
    await openFromTree("key-b");
    expect(projects()).toHaveAttribute("data-area", "pulls");

    fireEvent.click(screen.getByRole("button", { name: "to settings" }));
    fireEvent.click(screen.getByRole("button", { name: "to front page" }));
    fireEvent.click(screen.getByRole("button", { name: "show scope pulls" }));
    await screen.findByTestId("all-pulls");
    fireEvent.click(screen.getByRole("button", { name: "tree key-a" }));
    await waitFor(() => expect(projects()).toHaveAttribute("data-key", "key-a"));
    expect(projects()).toHaveAttribute("data-area", "pulls");
  });

  it("shows a loading state for a saved All pull requests tab until plugin state loads, without moving", async () => {
    localStorage.setItem("automatic.activeTab", "all-pulls");
    mockInvoke(appRoutes(false, true, false));
    await act(() => loadAgentSessionsEnabled());
    render(<App />);
    expect(screen.getByText("Loading pull requests…")).toBeInTheDocument();
    expect(localStorage.getItem("automatic.activeTab")).toBe("all-pulls");
    await act(() => refreshPlugins());
    expect(await screen.findByTestId("all-pulls")).toBeInTheDocument();
    expect(screen.queryByText("Loading pull requests…")).toBeNull();
  });

  it("leaves a saved All pull requests tab for the front page when the GitHub plugin is off", async () => {
    localStorage.setItem("automatic.activeTab", "all-pulls");
    await mountApp(true, false);
    expect(screen.queryByTestId("all-pulls")).toBeNull();
    await waitFor(() => expect(localStorage.getItem("automatic.activeTab")).toBe("projects"));
  });
});
