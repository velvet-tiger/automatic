/**
 * App-level Workspace navigation: the open project's area, the project tree
 * sidebar and the session provider wiring. The pages themselves are stubs
 * that report what App passes them.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useEffect, useState, type ReactNode } from "react";
import { mockInvoke, resetInvokeMock } from "./test/tauriMock";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "./lib/agentSessionsSetting";
import { resetSessionColumnWidthsForTests } from "./lib/useSessionColumnWidths";
import { LAST_AREAS_STORAGE_KEY } from "./lib/projectAreas";
import type { ProjectArea } from "./lib/projectAreas";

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
  default: ({ onNavigateToProject }: { onNavigateToProject: (key: string) => void }) => {
    useEffect(() => {
      tree.mounts += 1;
    }, []);
    return (
      <div data-testid="tree">
        <button onClick={() => onNavigateToProject("key-a")}>tree key-a</button>
        <button onClick={() => onNavigateToProject("key-b")}>tree key-b</button>
      </div>
    );
  },
}));
vi.mock("./pages/workspace/AllSessions", () => ({
  default: ({ onOpenScopeSettings }: { onOpenScopeSettings: () => void }) => (
    <div data-testid="all-sessions">
      <button onClick={onOpenScopeSettings}>back from all sessions</button>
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
    onShowAllSessions?: () => void;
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
      <div data-testid="projects" data-key={key ?? ""} data-area={props.projectArea}>
        <button onClick={() => key && props.onOpenProjectArea?.(key, "sessions")}>to sessions</button>
        <button onClick={() => key && props.onOpenProjectArea?.(key, "settings")}>to settings</button>
        <button onClick={() => setKey(null)}>to front page</button>
        <button onClick={() => props.onShowAllSessions?.()}>show all</button>
      </div>
    );
  },
}));
vi.mock("./pages/library/Library", () => ({ default: () => <div data-testid="library" /> }));
vi.mock("./contexts/UpdateContext", () => ({ UpdateProvider: ({ children }: { children: ReactNode }) => <>{children}</> }));
vi.mock("./components/UpdateToast", () => ({ default: () => null }));
vi.mock("./components/WhatsNewModal", () => ({ default: () => null }));
vi.mock("./components/SettingsFileBanner", () => ({ default: () => null }));
vi.mock("./components/RemoteInstallDialog", () => ({ default: () => null }));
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

async function mountApp(agentsEnabled: boolean) {
  mockInvoke({
    read_settings: { agent_sessions_enabled: agentsEnabled, wizard_completed: true },
    agent_session_list: [],
  });
  await act(() => loadAgentSessionsEnabled());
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
    localStorage.clear();
    resetSessionColumnWidthsForTests();
    tree.mounts = 0;
    provider.active = false;
    provider.project = null;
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
    fireEvent.click(screen.getByRole("button", { name: "show all" }));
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

  it("leaves a saved All sessions tab for the front page when agents are off", async () => {
    localStorage.setItem("automatic.activeTab", "all-sessions");
    await mountApp(false);
    expect(screen.queryByTestId("all-sessions")).toBeNull();
  });
});
