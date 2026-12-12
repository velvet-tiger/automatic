import { beforeEach, describe, expect, it } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../test/tauriMock";
import type { SessionSummary } from "../lib/agentSessions";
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
