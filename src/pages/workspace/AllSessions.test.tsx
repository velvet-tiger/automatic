import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ask } from "@tauri-apps/plugin-dialog";
import type { ProjectEditorTab } from "../../lib/contextRail";
import type { SessionSummary } from "../../lib/agentSessions";
import type { OrchestratorSummary } from "../../lib/orchestrators";
import { orchestratorFixture, sessionFixture } from "../../test/agentMapFixtures";

const provider = vi.hoisted(() => ({
  sessions: [] as Partial<SessionSummary>[],
  scopeFilter: null as ReadonlySet<string> | null,
  orchestrators: [] as OrchestratorSummary[],
  bulkBusy: false,
  pauseAll: vi.fn(async (): Promise<string | null> => null),
  stopAll: vi.fn(async (): Promise<string | null> => null),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn(async () => true) }));

vi.mock("../utilities/agent-sessions/AgentSessionsProvider", () => {
  const projects = [
    { key: "key-app", name: "App", directory: "/app", readOnly: false },
    { key: "key-docs", name: "Docs", directory: "/docs", readOnly: false },
  ];
  return {
    useAgentSessions: () => ({
      projects,
      sessions: provider.sessions,
      scopeFilter: provider.scopeFilter,
      orchestrators: provider.orchestrators,
      bulkBusy: provider.bulkBusy,
      pauseAll: provider.pauseAll,
      stopAll: provider.stopAll,
      projectName: (key: string) => projects.find((p) => p.key === key)?.name ?? key,
    }),
  };
});
vi.mock("../utilities/agent-sessions/SessionList", () => ({ default: () => <div data-testid="session-list" /> }));
// The pane's Context Rail asks for a session's project as the session names it.
vi.mock("../utilities/AgentSessions", () => ({
  default: ({
    onOpenSettings,
    onShowInProject,
  }: {
    onOpenSettings: (project: string, tab?: ProjectEditorTab) => void;
    onShowInProject: (project: string) => void;
  }) => (
    <>
      <button onClick={() => onOpenSettings("Docs", "memory")}>rail by name</button>
      <button onClick={() => onOpenSettings("key-app", "contexts")}>rail by key</button>
      <button onClick={() => onShowInProject("Docs")}>show by name</button>
    </>
  ),
}));

import AllSessions from "./AllSessions";

describe("AllSessions", () => {
  it("opens the Settings of a session saved under a project name by that project's key", () => {
    const onOpenSettings = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={onOpenSettings} onShowInProject={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "rail by name" }));
    expect(onOpenSettings).toHaveBeenLastCalledWith("key-docs", "memory");
    fireEvent.click(screen.getByRole("button", { name: "rail by key" }));
    expect(onOpenSettings).toHaveBeenLastCalledWith("key-app", "contexts");
  });

  it("shows a session saved under a project name in that project's Sessions by its key", () => {
    const onShowInProject = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={onShowInProject} />);
    fireEvent.click(screen.getByRole("button", { name: "show by name" }));
    expect(onShowInProject).toHaveBeenCalledWith("key-docs");
  });

  it("shows the Workspace switcher on Sessions, and Projects leaves for the project list", () => {
    const onShowScopeProjects = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={onShowScopeProjects} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getByRole("button", { name: "Sessions" })).toHaveAttribute("aria-pressed", "true");
    const heading = screen.getByRole("heading", { name: "All sessions" });
    expect(heading).toBeInTheDocument();
    expect(heading).toHaveClass("sr-only");
    fireEvent.click(within(switcher).getByRole("button", { name: "Projects" }));
    expect(onShowScopeProjects).toHaveBeenCalled();
  });

  it("shows Pull Requests only while it can open the scope's pull requests", () => {
    const onShowScopePulls = vi.fn();
    const { unmount } = render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).queryByRole("button", { name: "Pull Requests" })).toBeNull();
    unmount();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onShowScopeMap={() => {}} onShowScopePulls={onShowScopePulls} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Projects", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Pull Requests" }));
    expect(onShowScopePulls).toHaveBeenCalled();
  });

  it("shows Map only while it can open the scope's map, and it opens the map", () => {
    const onShowScopeMap = vi.fn();
    const { unmount } = render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).queryByRole("button", { name: "Map" })).toBeNull();
    unmount();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onShowScopeMap={onShowScopeMap} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    fireEvent.click(within(screen.getByRole("group", { name: "Workspace area" })).getByRole("button", { name: "Map" }));
    expect(onShowScopeMap).toHaveBeenCalledTimes(1);
  });

  it("shows Queues only while it can open them, between Projects and Pull Requests", () => {
    const onShowScopeQueues = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onShowScopeQueues={onShowScopeQueues} onShowScopePulls={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Projects", "Queues", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Queues" }));
    expect(onShowScopeQueues).toHaveBeenCalledTimes(1);
  });

  it("names the group and marks the switcher as the group's", () => {
    render(<AllSessions scope="Aura" onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(screen.getByRole("group", { name: "Group area" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Aura sessions" })).toBeInTheDocument();
  });

  it("shows a group's Projects between Map and Settings, and it opens the group's project list", () => {
    const onShowScopeProjects = vi.fn();
    const onOpenScopeSettings = vi.fn();
    render(
      <AllSessions
        scope="Aura"
        onOpenScopeSettings={onOpenScopeSettings}
        onShowScopeProjects={onShowScopeProjects}
        onShowScopeMap={() => {}}
        onShowScopePulls={() => {}}
        onOpenSettings={() => {}} onShowInProject={() => {}}
      />,
    );
    const switcher = screen.getByRole("group", { name: "Group area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Projects", "Settings", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Projects" }));
    expect(onShowScopeProjects).toHaveBeenCalledTimes(1);
    expect(onOpenScopeSettings).not.toHaveBeenCalled();
  });

  it("shows Projects and no Settings on the Workspace and Other Projects", () => {
    const { unmount } = render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Projects"]);
    unmount();
    render(<AllSessions scope="__ungrouped__" onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Projects"]);
  });

  it("names Other Projects without calling it a group", () => {
    render(<AllSessions scope="__ungrouped__" onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(screen.getByRole("group", { name: "Workspace area" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Other Projects sessions" })).toBeInTheDocument();
  });

  it("puts the dot of the scope's most urgent running session on Sessions", () => {
    provider.sessions = [
      { id: "a", project: "key-app", running: true, activity: "question" },
      { id: "d", project: "Docs", running: true, activity: "working" },
      // Waiting ranks above Working, but the user set this one aside.
      { id: "p", project: "Docs", running: true, activity: "waiting", paused: true },
    ];
    provider.scopeFilter = new Set(["key-docs"]);
    try {
      render(<AllSessions scope="Docs group" onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
      const sessionsButton = within(screen.getByRole("group", { name: "Group area" })).getByRole("button", { name: /Sessions/ });
      expect(sessionsButton).toHaveTextContent("Working");
      expect(sessionsButton).not.toHaveTextContent("Needs you");
    } finally {
      provider.sessions = [];
      provider.scopeFilter = null;
    }
  });
});

/** Lets the bulk action's dialog answer and its follow-up code run. */
const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 0)));

describe("AllSessions Pause All and Stop All", () => {
  const renderAll = (scope: "Docs group" | null = null) =>
    render(<AllSessions scope={scope} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);

  beforeEach(() => {
    provider.sessions = [sessionFixture("a", "key-app", { turnActive: true }), sessionFixture("b", "key-docs", { turnActive: true })];
    provider.scopeFilter = null;
    provider.orchestrators = [];
    provider.bulkBusy = false;
    provider.pauseAll.mockClear();
    provider.stopAll.mockClear();
    vi.mocked(ask).mockReset();
    vi.mocked(ask).mockResolvedValue(true);
  });

  afterEach(() => {
    provider.sessions = [];
    provider.scopeFilter = null;
    provider.orchestrators = [];
    provider.bulkBusy = false;
  });

  it("disables both buttons when no session can pause or stop", () => {
    provider.sessions = [sessionFixture("a", "key-app", { activity: "waiting" })];
    renderAll();
    expect(screen.getByRole("button", { name: "Pause All" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Stop All" })).toBeDisabled();
  });

  it("disables both buttons while a bulk action runs", () => {
    provider.bulkBusy = true;
    renderAll();
    expect(screen.getByRole("button", { name: "Pause All" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Stop All" })).toBeDisabled();
  });

  it("shows the message the action returns in the bar", async () => {
    provider.pauseAll.mockResolvedValueOnce("Could not pause 1 of 2: boom");
    renderAll();
    fireEvent.click(screen.getByRole("button", { name: "Pause All" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not pause 1 of 2: boom");
  });

  it("runs nothing when the user answers no", async () => {
    vi.mocked(ask).mockResolvedValueOnce(false);
    renderAll();
    fireEvent.click(screen.getByRole("button", { name: "Pause All" }));
    await settle();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(provider.pauseAll).not.toHaveBeenCalled();
  });

  it("asks with the counts, then pauses the shown sessions and their orchestrators", async () => {
    provider.orchestrators = [orchestratorFixture("o1", ["key-app"])];
    renderAll();
    fireEvent.click(screen.getByRole("button", { name: "Pause All" }));
    await waitFor(() => expect(provider.pauseAll).toHaveBeenCalledWith({ sessionIds: ["a", "b"], orchestratorIds: ["o1"] }));
    expect(ask).toHaveBeenCalledWith(
      expect.stringContaining("Each session finishes its current step, then waits."),
      expect.objectContaining({ title: "Pause 2 sessions and 1 orchestrator?", okLabel: "Pause all", kind: "warning" }),
    );
  });

  it("stops only the sessions of the group it shows", async () => {
    provider.scopeFilter = new Set(["key-docs"]);
    renderAll("Docs group");
    fireEvent.click(screen.getByRole("button", { name: "Stop All" }));
    await waitFor(() => expect(provider.stopAll).toHaveBeenCalledWith({ sessionIds: ["b"], orchestratorIds: [] }));
  });

  it("shows an error, and runs nothing, when the confirmation cannot open", async () => {
    vi.mocked(ask).mockRejectedValueOnce(new Error("no dialog"));
    renderAll();
    fireEvent.click(screen.getByRole("button", { name: "Pause All" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not show the confirmation");
    expect(provider.pauseAll).not.toHaveBeenCalled();
  });
});
