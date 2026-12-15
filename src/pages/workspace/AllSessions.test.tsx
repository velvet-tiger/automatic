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
  default: ({ onOpenSettings }: { onOpenSettings: (project: string, tab?: ProjectEditorTab) => void }) => (
    <>
      <button onClick={() => onOpenSettings("Docs", "memory")}>rail by name</button>
      <button onClick={() => onOpenSettings("key-app", "contexts")}>rail by key</button>
    </>
  ),
}));

import AllSessions from "./AllSessions";

describe("AllSessions", () => {
  it("opens the Settings of a session saved under a project name by that project's key", () => {
    const onOpenSettings = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onOpenSettings={onOpenSettings} />);
    fireEvent.click(screen.getByRole("button", { name: "rail by name" }));
    expect(onOpenSettings).toHaveBeenLastCalledWith("key-docs", "memory");
    fireEvent.click(screen.getByRole("button", { name: "rail by key" }));
    expect(onOpenSettings).toHaveBeenLastCalledWith("key-app", "contexts");
  });

  it("shows the Workspace switcher on Sessions, and Settings leaves for the scope's settings", () => {
    const onOpenScopeSettings = vi.fn();
    render(<AllSessions scope={null} onOpenScopeSettings={onOpenScopeSettings} onOpenSettings={() => {}} />);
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
    const { unmount } = render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onOpenSettings={() => {}} />);
    expect(within(screen.getByRole("group", { name: "Workspace area" })).queryByRole("button", { name: "Pull Requests" })).toBeNull();
    unmount();
    render(<AllSessions scope={null} onOpenScopeSettings={() => {}} onShowScopePulls={onShowScopePulls} onOpenSettings={() => {}} />);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Settings", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Pull Requests" }));
    expect(onShowScopePulls).toHaveBeenCalled();
  });

  it("names the group and marks the switcher as the group's", () => {
    render(<AllSessions scope="Aura" onOpenScopeSettings={() => {}} onOpenSettings={() => {}} />);
    expect(screen.getByRole("group", { name: "Group area" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Aura sessions" })).toBeInTheDocument();
  });

  it("names Other Projects without calling it a group", () => {
    render(<AllSessions scope="__ungrouped__" onOpenScopeSettings={() => {}} onOpenSettings={() => {}} />);
    expect(screen.getByRole("group", { name: "Workspace area" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Other Projects sessions" })).toBeInTheDocument();
  });

  it("puts the dot of the scope's most urgent running session on Sessions", () => {
    provider.sessions = [
      { id: "a", project: "key-app", running: true, activity: "question" },
      { id: "d", project: "Docs", running: true, activity: "working" },
    ];
    provider.scopeFilter = new Set(["key-docs"]);
    try {
      render(<AllSessions scope="Docs group" onOpenScopeSettings={() => {}} onOpenSettings={() => {}} />);
      const sessionsButton = within(screen.getByRole("group", { name: "Group area" })).getByRole("button", { name: /Sessions/ });
      expect(sessionsButton).toHaveTextContent("Working");
      expect(sessionsButton).not.toHaveTextContent("Needs you");
    } finally {
      provider.sessions = [];
      provider.scopeFilter = null;
    }
  });
});
