import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import type { SessionSummary } from "../lib/agentSessions";
import { ALL_MAP_TAB, ALL_PULLS_TAB, ALL_SESSIONS_TAB } from "../lib/sections";
import WorkspaceSidebar from "./WorkspaceSidebar";

const running = (id: string, project: string, activity: SessionSummary["activity"]): SessionSummary => ({
  id,
  agent: "claude",
  project,
  folder: "/x",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: true,
  activity,
  activitySince: null,
  backgroundTasks: 0,
});

const SESSIONS = [
  running("1", "key-app", "working"),
  running("2", "key-app", "needsApproval"),
  running("3", "key-cli", "waiting"),
];

function renderSidebar(sessions: SessionSummary[] | null) {
  render(
    <WorkspaceSidebar
      activeTab="projects"
      onTabClick={() => {}}
      onNavigateToProject={() => {}}
      activeGroupFilter={null}
      onFilterByGroup={() => {}}
      activeProjectKey={null}
      sessions={sessions}
    />,
  );
}

/** The state dot inside the row or header that holds `text`, or null. */
function dotIn(text: string): string | null {
  const button = screen.getByText(text).closest("button")!;
  return button.querySelector("[data-session-state]")?.getAttribute("data-session-state") ?? null;
}

describe("WorkspaceSidebar session dots", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    mockInvoke({
      get_project_summaries: [
        { name: "app", local_key: "key-app", id: "id-app", directory: "/app" },
        { name: "cli", local_key: "key-cli", id: "id-cli", directory: "/cli" },
        { name: "web", local_key: "key-web", id: "id-web", directory: "/web" },
      ],
      list_groups: ["Core"],
      read_group: JSON.stringify({ name: "Core", projects: ["key-app", "key-cli"] }),
    });
  });

  it("shows each project's most urgent session state, and none for a project without a running session", async () => {
    renderSidebar(SESSIONS);
    await screen.findByText("app");
    expect(dotIn("app")).toBe("needsYou");
    expect(dotIn("cli")).toBe("waiting");
    expect(dotIn("web")).toBeNull();
    expect(within(screen.getByText("app").closest("button")!).getByText("Needs you")).toHaveClass("sr-only");
  });

  it("puts the group's most urgent state on a collapsed group", async () => {
    localStorage.setItem("automatic.collapsedGroups", JSON.stringify(["Core"]));
    renderSidebar(SESSIONS);
    await screen.findByText("Core");
    expect(screen.queryByText("app")).toBeNull();
    expect(dotIn("Core")).toBe("needsYou");
  });

  it("shows no dots while agents are off", async () => {
    renderSidebar(null);
    await screen.findByText("app");
    expect(document.querySelector("[data-session-state]")).toBeNull();
  });
});

describe("WorkspaceSidebar scopes in the Sessions view", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    mockInvoke({
      get_project_summaries: [{ name: "app", local_key: "key-app", id: "id-app", directory: "/app" }],
      list_groups: ["Core"],
      read_group: JSON.stringify({ name: "Core", projects: ["key-app"] }),
    });
  });

  function renderOn(
    activeTab: string,
    activeGroupFilter: string | null,
    open: { projectKey: string; sessionsShown: boolean; pullsShown?: boolean } | null = null,
  ) {
    const onTabClick = vi.fn();
    const onFilterByGroup = vi.fn();
    render(
      <WorkspaceSidebar
        activeTab={activeTab}
        onTabClick={onTabClick}
        onNavigateToProject={() => {}}
        activeGroupFilter={activeGroupFilter}
        onFilterByGroup={onFilterByGroup}
        activeProjectKey={open?.projectKey ?? null}
        sessions={[]}
        projectSessionsShown={open?.sessionsShown ?? false}
        projectPullsShown={open?.pullsShown ?? false}
      />,
    );
    return { onTabClick, onFilterByGroup };
  }

  it("keeps the Sessions view when another scope is picked there", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_SESSIONS_TAB, null);
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("opens a scope's front page from the front page", async () => {
    const { onTabClick } = renderOn("projects", null);
    fireEvent.click(await screen.findByText("Core"));
    expect(onTabClick).toHaveBeenLastCalledWith("projects");
  });

  it("opens All sessions when View All is clicked in a project's Sessions area", async () => {
    const { onTabClick, onFilterByGroup } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: true });
    fireEvent.click(await screen.findByText("View All"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith(null);
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("opens the group's Sessions view when a group is picked in a project's Sessions area", async () => {
    const { onTabClick, onFilterByGroup } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: true });
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("opens the front page when View All is clicked in a project's Settings", async () => {
    const { onTabClick } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: false });
    fireEvent.click(await screen.findByText("View All"));
    expect(onTabClick).toHaveBeenLastCalledWith("projects");
  });

  it("keeps the Pull Requests view when another scope is picked there", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_PULLS_TAB, null);
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_PULLS_TAB);
  });

  it("opens the scope's Pull Requests view from a project's Pull Requests area", async () => {
    const { onTabClick } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: false, pullsShown: true });
    fireEvent.click(await screen.findByText("View All"));
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_PULLS_TAB);
  });

  it("highlights the scope the Pull Requests view shows", async () => {
    renderOn(ALL_PULLS_TAB, "Core");
    const core = (await screen.findByText("Core")).closest("button")!;
    expect(core.className).toContain("bg-bg-sidebar text-text-base");
  });

  it("keeps the Map when another scope is picked there, and highlights the scope it shows", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_MAP_TAB, "Core");
    const core = (await screen.findByText("Core")).closest("button")!;
    expect(core.className).toContain("bg-bg-sidebar text-text-base");
    fireEvent.click(await screen.findByText("View All"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith(null);
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_MAP_TAB);
  });

  it("highlights the scope the Sessions view shows", async () => {
    renderOn(ALL_SESSIONS_TAB, "Core");
    const core = (await screen.findByText("Core")).closest("button")!;
    expect(core.className).toContain("bg-bg-sidebar text-text-base");
  });
});
