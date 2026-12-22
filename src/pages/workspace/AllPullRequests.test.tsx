import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { PullScope } from "../../plugins/github-prs/logic";
import type { SessionSummary } from "../../lib/agentSessions";

vi.mock("../../plugins/github-prs/PullRequests", () => ({
  default: ({ scope, scopeNotice }: { scope?: PullScope; scopeNotice?: { kind: string; message?: string } }) => (
    <div data-testid="pulls-pane">
      {scope === undefined ? "every" : scope.kind === "keys" ? [...scope.keys].join(",") || "none" : scope.key}
      {scopeNotice && ` notice:${scopeNotice.kind}${scopeNotice.message ? ` ${scopeNotice.message}` : ""}`}
    </div>
  ),
}));
vi.mock("../utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => ({ projectName: (key: string) => (key === "key-docs" ? "Docs" : key) }),
}));

import AllPullRequests from "./AllPullRequests";

const running = (over: Partial<SessionSummary>): SessionSummary => ({
  id: "s1",
  agent: "claude",
  project: "key-app",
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

describe("AllPullRequests", () => {
  it("shows every pull request with no scope, and the switcher with Pull Requests pressed", () => {
    const onShowScopeSessions = vi.fn();
    const onShowScopeMap = vi.fn();
    const onOpenScopeSettings = vi.fn();
    render(
      <AllPullRequests
        scope={null}
        scopeKeys={{ status: "all" }}
        sessions={[]}
        onShowScopeSessions={onShowScopeSessions}
        onShowScopeMap={onShowScopeMap}
        onOpenScopeSettings={onOpenScopeSettings}
        onShowScopeProjects={() => {}}
        onOpenSession={() => {}}
      />,
    );
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent(/^every$/);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Settings", "Pull Requests"]);
    expect(within(switcher).getByRole("button", { name: "Pull Requests" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(switcher).getByRole("button", { name: "Sessions" }));
    expect(onShowScopeSessions).toHaveBeenCalled();
    fireEvent.click(within(switcher).getByRole("button", { name: "Map" }));
    expect(onShowScopeMap).toHaveBeenCalled();
    fireEvent.click(within(switcher).getByRole("button", { name: "Settings" }));
    expect(onOpenScopeSettings).toHaveBeenCalled();
  });

  it("limits a group to its projects and leaves out Sessions with agents off", () => {
    render(
      <AllPullRequests
        scope="Core"
        scopeKeys={{ status: "ready", keys: new Set(["key-app", "key-docs"]), error: null }}
        sessions={null}
        onOpenScopeSettings={() => {}}
        onShowScopeProjects={() => {}}
        onOpenSession={() => {}}
      />,
    );
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent(/^key-app,key-docs$/);
    const switcher = screen.getByRole("group", { name: "Group area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Projects", "Settings", "Pull Requests"]);
  });

  it("opens a group's project list from Projects, between Sessions and Settings", () => {
    const onShowScopeProjects = vi.fn();
    const onOpenScopeSettings = vi.fn();
    render(
      <AllPullRequests
        scope="Core"
        scopeKeys={{ status: "ready", keys: new Set(["key-app"]), error: null }}
        sessions={[]}
        onShowScopeSessions={() => {}}
        onShowScopeMap={() => {}}
        onOpenScopeSettings={onOpenScopeSettings}
        onShowScopeProjects={onShowScopeProjects}
        onOpenSession={() => {}}
      />,
    );
    const switcher = screen.getByRole("group", { name: "Group area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Projects", "Settings", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Projects" }));
    expect(onShowScopeProjects).toHaveBeenCalledTimes(1);
    expect(onOpenScopeSettings).not.toHaveBeenCalled();
  });

  it("shows a loading notice and no pull requests while the scope's projects are unread", () => {
    render(<AllPullRequests scope="__ungrouped__" scopeKeys={{ status: "loading" }} sessions={null} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} onOpenSession={() => {}} />);
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent("none notice:loading");
    expect(screen.getByRole("group", { name: "Workspace area" })).toBeInTheDocument();
  });

  it("shows the error of a failed read of the scope's projects", () => {
    render(
      <AllPullRequests
        scope="Core"
        scopeKeys={{ status: "error", error: "Could not read" }}
        sessions={null}
        onOpenScopeSettings={() => {}}
        onShowScopeProjects={() => {}}
        onOpenSession={() => {}}
      />,
    );
    expect(screen.getByTestId("pulls-pane")).toHaveTextContent("none notice:error Could not read");
  });

  it("puts the dot of the scope's most urgent running session on Sessions", () => {
    render(
      <AllPullRequests
        scope="Core"
        scopeKeys={{ status: "ready", keys: new Set(["key-docs"]), error: null }}
        sessions={[running({ id: "a", project: "key-app", activity: "question" }), running({ id: "d", project: "Docs", activity: "working" }), running({ id: "p", project: "key-docs", activity: "waiting", paused: true })]}
        onShowScopeSessions={() => {}}
        onOpenScopeSettings={() => {}}
        onShowScopeProjects={() => {}}
        onOpenSession={() => {}}
      />,
    );
    const sessionsButton = within(screen.getByRole("group", { name: "Group area" })).getByRole("button", { name: /Sessions/ });
    expect(sessionsButton).toHaveTextContent("Working");
    expect(sessionsButton).not.toHaveTextContent("Needs you");
  });
});
