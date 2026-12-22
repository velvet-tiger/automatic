import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import type { SessionSummary } from "../../lib/agentSessions";
import type { OrchestratorSummary } from "../../lib/orchestrators";
import { orchestratorFixture, sessionFixture } from "../../test/agentMapFixtures";

const provider = vi.hoisted(() => ({
  sessions: [] as SessionSummary[],
  orchestrators: [] as OrchestratorSummary[],
  orchestratorsOn: true,
  scopeFilter: null as ReadonlySet<string> | null,
  open: vi.fn(),
  openOrchestrator: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
vi.mock("../utilities/agent-sessions/AgentSessionsProvider", () => {
  const names: Record<string, string> = { "key-app": "App", "key-docs": "Docs" };
  return {
    useAgentSessions: () => ({ ...provider, projectName: (key: string) => names[key] ?? key }),
  };
});
vi.mock("../../lib/useProjectGroups", () => ({
  useProjectGroups: () => ({
    summaries: [
      { name: "App", local_key: "key-app", directory: "/app" },
      { name: "Docs", local_key: "key-docs", directory: "/docs" },
    ],
    projects: ["key-app", "key-docs"],
    groups: [{ name: "Core", projects: ["key-app"] }],
    reload: async () => {},
  }),
}));

import AllAgentMap from "./AllAgentMap";

function renderPage(scope: string | null = null, onShowScopePulls?: () => void) {
  const onShowScopeSessions = vi.fn();
  const onOpenScopeSettings = vi.fn();
  const onShowScopeProjects = vi.fn();
  render(
    <AllAgentMap
      scope={scope}
      onShowScopeSessions={onShowScopeSessions}
      onOpenScopeSettings={onOpenScopeSettings}
      onShowScopeProjects={onShowScopeProjects}
      onShowScopePulls={onShowScopePulls}
    />,
  );
  return { onShowScopeSessions, onOpenScopeSettings, onShowScopeProjects };
}

describe("AllAgentMap", () => {
  beforeEach(() => {
    provider.sessions = [];
    provider.orchestrators = [];
    provider.orchestratorsOn = true;
    provider.scopeFilter = null;
    provider.open.mockClear();
    provider.openOrchestrator.mockClear();
  });

  it("shows the switcher with Map pressed, and its buttons leave for the other areas", () => {
    const { onShowScopeSessions, onOpenScopeSettings } = renderPage(null, () => {});
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Settings", "Pull Requests"]);
    expect(within(switcher).getByRole("button", { name: "Map" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("heading", { name: "Agent map" })).toHaveClass("sr-only");
    fireEvent.click(within(switcher).getByRole("button", { name: "Sessions" }));
    expect(onShowScopeSessions).toHaveBeenCalledTimes(1);
    fireEvent.click(within(switcher).getByRole("button", { name: "Settings" }));
    expect(onOpenScopeSettings).toHaveBeenCalledTimes(1);
  });

  it("leaves paused sessions out of the dot on Sessions", () => {
    provider.sessions = [
      sessionFixture("d", "key-app", { running: true, activity: "working" }),
      // Waiting ranks above Working, but the user set this one aside.
      sessionFixture("p", "key-app", { running: true, activity: "waiting", paused: true }),
    ];
    renderPage();
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getByRole("button", { name: /Sessions/ })).toHaveTextContent("Working");
  });

  it("shows a group's Projects and names the group", () => {
    const { onShowScopeProjects } = renderPage("Core");
    const switcher = screen.getByRole("group", { name: "Group area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Projects", "Settings"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Projects" }));
    expect(onShowScopeProjects).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("heading", { name: "Core agent map" })).toBeInTheDocument();
  });

  it("says so when nothing runs in scope", () => {
    renderPage();
    expect(screen.getByText(/Nothing is running here/)).toBeInTheDocument();
  });

  it("opens a session in the Sessions view from its details", () => {
    provider.sessions = [sessionFixture("s1", "key-app", { title: "Fix the build", updatedAt: new Date().toISOString() })];
    const { onShowScopeSessions } = renderPage();
    fireEvent.click(screen.getByRole("button", { name: /Fix the build/ }));
    fireEvent.click(screen.getByRole("button", { name: "Open session" }));
    expect(provider.open).toHaveBeenCalledWith("s1");
    expect(onShowScopeSessions).toHaveBeenCalledTimes(1);
  });

  it("opens an orchestrator in the Sessions view from its details", () => {
    provider.orchestrators = [orchestratorFixture("o", ["key-app"], { name: "Dispatcher" })];
    const { onShowScopeSessions } = renderPage();
    fireEvent.click(screen.getByRole("button", { name: /^Orchestrator Dispatcher/ }));
    fireEvent.click(screen.getByRole("button", { name: "Open orchestrator" }));
    expect(provider.openOrchestrator).toHaveBeenCalledWith("o");
    expect(onShowScopeSessions).toHaveBeenCalledTimes(1);
  });

  it("leaves out orchestrators while they are off", () => {
    provider.orchestratorsOn = false;
    provider.orchestrators = [orchestratorFixture("o", ["key-app"], { name: "Dispatcher" })];
    renderPage();
    expect(screen.queryByRole("button", { name: /^Orchestrator Dispatcher/ })).toBeNull();
  });

  it("follows the sidebar's scope: other projects' sessions and orchestrators stay off the map", () => {
    provider.scopeFilter = new Set(["key-docs"]);
    provider.sessions = [
      sessionFixture("in", "Docs", { title: "Inside" }),
      sessionFixture("out", "key-app", { title: "Outside" }),
    ];
    provider.orchestrators = [orchestratorFixture("o", ["key-app"], { name: "Elsewhere" })];
    renderPage("Docs group");
    expect(screen.getByRole("button", { name: /Inside/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Outside/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Elsewhere/ })).toBeNull();
  });

  describe("with reduced motion asked for", () => {
    afterEach(() => vi.restoreAllMocks());

    it("draws the map still", () => {
      const reduce = (on: boolean) =>
        vi.spyOn(window, "matchMedia").mockImplementation(
          (query: string) =>
            ({
              matches: on && query === "(prefers-reduced-motion: reduce)",
              media: query,
              onchange: null,
              addEventListener: () => {},
              removeEventListener: () => {},
              addListener: () => {},
              removeListener: () => {},
              dispatchEvent: () => false,
            }) as MediaQueryList,
        );
      provider.sessions = [sessionFixture("s1", "key-app", { orchestratorId: "o", runningSubagents: ["x"] })];
      provider.orchestrators = [orchestratorFixture("o", ["key-app"], { run: sessionFixture("run", "key-app") })];

      reduce(false);
      const moving = render(<AllAgentMap scope={null} onShowScopeSessions={() => {}} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} />);
      expect(moving.container.querySelectorAll("animate, animateTransform").length).toBeGreaterThan(0);
      moving.unmount();

      vi.restoreAllMocks();
      reduce(true);
      const still = render(<AllAgentMap scope={null} onShowScopeSessions={() => {}} onOpenScopeSettings={() => {}} onShowScopeProjects={() => {}} />);
      expect(still.container.querySelector("svg")).not.toBeNull();
      expect(still.container.querySelectorAll("animate, animateTransform")).toHaveLength(0);
    });
  });
});
