/**
 * The Workspace's project column: it lists projects by group, narrows the
 * session list to the selected project, and makes that project the new
 * session's project.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { render, screen, fireEvent, within, waitFor } from "@testing-library/react";
import AgentSessions from "./AgentSessions";
import { AgentSessionsProvider } from "./agent-sessions/AgentSessionsProvider";
import SessionList from "./agent-sessions/SessionList";
import ProjectColumn from "./agent-sessions/ProjectColumn";
import type { AgentSetup, SessionSummary } from "../../lib/agentSessions";
import { shownText } from "../../test/footerPickers";

const claude: AgentSetup = { agent: "claude", label: "Claude Code", state: "ready", version: "1.0.0", message: null, fix: null };

const session = (id: string, project: string, title: string): SessionSummary => ({
  id,
  agent: "claude",
  project,
  folder: `/work/${project}`,
  title,
  agentSessionId: null,
  startedAt: "2026-12-07T00:00:00Z",
  updatedAt: "2026-12-07T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
});

const running = (id: string, project: string, activity: SessionSummary["activity"]): SessionSummary => ({
  ...session(id, project, `${project} ${activity}`),
  running: true,
  activity,
  activitySince: "2026-12-07T00:00:00Z",
});

const DEFAULT_SESSIONS = [session("s1", "key-app", "App work"), session("s2", "key-api", "Api work")];

function setup(
  sessions: SessionSummary[] = DEFAULT_SESSIONS,
  carry: { carriedProject?: string | null; onProjectPicked?: (key: string) => void } = {},
) {
  mockInvoke({
    agent_session_list_agents: [claude],
    agent_session_models: [],
    agent_session_list: sessions,
    get_project_summaries: [
      { name: "App", local_key: "key-app", directory: "/work/app" },
      { name: "Api", local_key: "key-api", directory: "/work/api" },
      { name: "Docs", local_key: "key-docs", directory: "/work/docs" },
      { name: "Notes", local_key: "key-notes", directory: "" },
    ],
    list_groups: ["Backend"],
    read_group: JSON.stringify({ name: "Backend", projects: ["key-api"] }),
  });
  render(
    <AgentSessionsProvider active {...carry}>
      <nav aria-label="Projects">
        <ProjectColumn onShowSessions={() => {}} />
      </nav>
      <nav aria-label="Sessions">
        <SessionList onShowSessions={() => {}} />
      </nav>
      <AgentSessions onNavigateToProject={() => {}} />
    </AgentSessionsProvider>,
  );
}

const sessionsNav = () => within(screen.getByRole("navigation", { name: "Sessions" }));
const projectsNav = () => within(screen.getByRole("navigation", { name: "Projects" }));

describe("Workspace project column", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  it("lists grouped projects under their group and the rest under Other Projects", async () => {
    setup();
    await projectsNav().findByRole("button", { name: /Api/ });
    expect(projectsNav().getByRole("button", { name: /Backend/ })).toBeTruthy();
    expect(projectsNav().getByRole("button", { name: /Other Projects/ })).toBeTruthy();

    fireEvent.click(projectsNav().getByRole("button", { name: /Backend/ }));
    expect(projectsNav().queryByRole("button", { name: /^Api/ })).toBeNull();
    expect(projectsNav().getByRole("button", { name: /^App/ })).toBeTruthy();
  });

  it("filters the sessions to the selected project, and All projects clears it", async () => {
    setup();
    await sessionsNav().findByRole("button", { name: /Api work/ });
    expect(sessionsNav().getByRole("button", { name: /App work/ })).toBeTruthy();

    fireEvent.click(await projectsNav().findByRole("button", { name: /^App/ }));
    expect(sessionsNav().queryByRole("button", { name: /Api work/ })).toBeNull();
    expect(sessionsNav().getByRole("button", { name: /App work/ })).toBeTruthy();

    fireEvent.click(projectsNav().getByRole("button", { name: /^Docs/ }));
    expect(sessionsNav().getByText("No sessions in this project")).toBeTruthy();

    fireEvent.click(projectsNav().getByRole("button", { name: /All projects/ }));
    expect(sessionsNav().getByRole("button", { name: /Api work/ })).toBeTruthy();
    expect(sessionsNav().getByRole("button", { name: /App work/ })).toBeTruthy();
  });

  it("selects a project carried over from the Projects page, and reports it as picked", async () => {
    const picked: string[] = [];
    setup(DEFAULT_SESSIONS, { carriedProject: "key-api", onProjectPicked: (key) => picked.push(key) });
    await waitFor(() =>
      expect(projectsNav().getByRole("button", { name: /^Api/ }).getAttribute("aria-pressed")).toBe("true"),
    );
    expect(sessionsNav().queryByRole("button", { name: /App work/ })).toBeNull();
    expect(picked).toContain("key-api");
  });

  it("shows All projects for a carried project the column does not list", async () => {
    const picked: string[] = [];
    setup(DEFAULT_SESSIONS, { carriedProject: "key-notes", onProjectPicked: (key) => picked.push(key) });
    await sessionsNav().findByRole("button", { name: /Api work/ });
    expect(projectsNav().getByRole("button", { name: /All projects/ }).getAttribute("aria-pressed")).toBe("true");
    expect(picked).toEqual([]);
  });

  it("reports projects picked in the column, but not All projects", async () => {
    const picked: string[] = [];
    setup(DEFAULT_SESSIONS, { onProjectPicked: (key) => picked.push(key) });
    fireEvent.click(await projectsNav().findByRole("button", { name: /^Docs/ }));
    fireEvent.click(projectsNav().getByRole("button", { name: /All projects/ }));
    expect(picked).toEqual(["key-docs"]);
  });

  it("makes the selected project the new session's project", async () => {
    setup();
    await screen.findByRole("button", { name: "Project" });
    await waitFor(() => expect(shownText("Project")).toBe("App"));

    fireEvent.click(await projectsNav().findByRole("button", { name: /^Docs/ }));
    await waitFor(() => expect(shownText("Project")).toBe("Docs"));
  });

  it("marks a project with its most urgent running session", async () => {
    setup([session("s1", "key-app", "App work"), running("r1", "key-app", "working"), running("r2", "key-app", "needsApproval")]);
    const row = await projectsNav().findByRole("button", { name: /^App/ });
    expect(row.querySelector("[data-session-state]")?.getAttribute("data-session-state")).toBe("needsYou");
    expect(projectsNav().getByRole("button", { name: /^App.*Needs you/ })).toBeTruthy();
  });

  it("shows no mark for a project whose sessions have all ended", async () => {
    setup();
    const row = await projectsNav().findByRole("button", { name: /^App/ });
    expect(row.querySelector("[data-session-state]")).toBeNull();
  });

  it("shows a collapsed group's most urgent member on its header only", async () => {
    setup([session("s1", "key-app", "App work"), running("r1", "key-api", "working"), running("r2", "key-api", "waiting")]);
    const header = await projectsNav().findByRole("button", { name: /^Backend/ });
    expect(header.querySelector("[data-session-state]")).toBeNull();
    const member = projectsNav().getByRole("button", { name: /^Api/ });
    expect(member.querySelector("[data-session-state]")?.getAttribute("data-session-state")).toBe("waiting");

    fireEvent.click(header);
    const collapsed = projectsNav().getByRole("button", { name: /^Backend/ });
    expect(collapsed.querySelector("[data-session-state]")?.getAttribute("data-session-state")).toBe("waiting");
    expect(projectsNav().queryByRole("button", { name: /^Api/ })).toBeNull();
  });
});
