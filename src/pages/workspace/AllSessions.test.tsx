import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { ProjectEditorTab } from "../../lib/contextRail";
import type { SessionSummary } from "../../lib/agentSessions";

const provider = vi.hoisted(() => ({
  sessions: [] as Partial<SessionSummary>[],
  scopeFilter: null as ReadonlySet<string> | null,
}));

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

  it("shows the Workspace switcher on Sessions, and Settings leaves for the scope's settings", () => {
    const onOpenScopeSettings = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={onOpenScopeSettings} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getByRole("button", { name: "Sessions" })).toHaveAttribute("aria-pressed", "true");
    const heading = screen.getByRole("heading", { name: "All sessions" });
    expect(heading).toBeInTheDocument();
    expect(heading).toHaveClass("sr-only");
    fireEvent.click(within(switcher).getByRole("button", { name: "Settings" }));
    expect(onOpenScopeSettings).toHaveBeenCalled();
  });

  it("shows Pull Requests only while it can open the scope's pull requests", () => {
    const onShowScopePulls = vi.fn();
    const { unmount } = render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).queryByRole("button", { name: "Pull Requests" })).toBeNull();
    unmount();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onShowScopeMap={() => {}} onShowScopePulls={onShowScopePulls} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Settings", "Pull Requests"]);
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

  it("shows no Projects on the Workspace or Other Projects, whose Settings is the project list", () => {
    const { unmount } = render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).queryByRole("button", { name: "Projects" })).toBeNull();
    unmount();
    render(<AllSessions scope="__ungrouped__" onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSettings={() => {}} onShowInProject={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).queryByRole("button", { name: "Projects" })).toBeNull();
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
