/**
 * The Workspace sidebar's saved sessions: Archive and Delete on every
 * session, archived sessions in a collapsed group, and a confirmation before
 * a delete or an archive that cuts off work in progress.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs, type InvokeRoute } from "../../../test/tauriMock";
import { AgentSessionsProvider } from "./AgentSessionsProvider";
import SessionList from "./SessionList";
import type { AgentSetup, SessionSummary } from "../../../lib/agentSessions";

const FIX = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
const REFACTOR = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
const NOTES = "2f6a9d1c-3b8e-4f70-a2c5-8e1d4b7f6a90";

const ready: AgentSetup = {
  agent: "claude",
  label: "Claude Code",
  state: "ready",
  version: "1.0.0",
  message: null,
  fix: null,
};

const session = (over: Partial<SessionSummary>): SessionSummary => ({
  id: FIX,
  agent: "claude",
  project: "key-app",
  folder: "/work/app",
  title: "Fix the build",
  agentSessionId: "cli-1",
  startedAt: "2026-12-07T00:00:00Z",
  updatedAt: "2026-12-07T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  ...over,
});

/** The sessions the mocked backend holds. Archive and delete change them. */
let saved: SessionSummary[] = [];

/** Render the sidebar with `list` saved. `over` replaces canned responses. `carried` selects a project. */
function renderList(list: SessionSummary[], over: Record<string, InvokeRoute> = {}, carried: string | null = null) {
  saved = list;
  mockInvoke({
    agent_session_list_agents: [ready],
    get_project_summaries: [
      { name: "App", local_key: "key-app", directory: "/work/app" },
      { name: "Docs", local_key: "key-docs", directory: "/work/docs" },
    ],
    agent_session_list: () => saved,
    agent_session_set_archived: (args: InvokeArgs) => {
      saved = saved.map((s) => (s.id === args?.sessionId ? { ...s, archived: args?.archived === true } : s));
    },
    agent_session_delete: (args: InvokeArgs) => {
      saved = saved.filter((s) => s.id !== args?.sessionId);
    },
    ...over,
  });
  return render(
    <AgentSessionsProvider active carriedProject={carried}>
      <SessionList onShowSessions={() => {}} />
    </AgentSessionsProvider>,
  );
}

/** The arguments of each call to `command`, in order. */
function argsTo(command: string): unknown[] {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args);
}

describe("SessionList saved sessions", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("offers Archive and Delete on every session, running or ended", async () => {
    renderList([session({}), session({ id: REFACTOR, title: "Refactor", running: true, activity: "working" })]);
    await screen.findByText("Fix the build");
    expect(screen.getAllByRole("button", { name: "Archive session" })).toHaveLength(2);
    expect(screen.getAllByRole("button", { name: "Delete session" })).toHaveLength(2);
    expect(screen.getByText("Refactor")).toBeTruthy();
  });

  it("archives an idle running session without asking, after ending it", async () => {
    renderList([session({ running: true, activity: "waiting" })], {
      agent_session_set_archived: (args: InvokeArgs) => {
        saved = saved.map((s) =>
          s.id === args?.sessionId ? { ...s, archived: true, running: false, activity: null } : s,
        );
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(screen.queryByText("Stops the session first.")).toBeNull();
    await waitFor(() => expect(screen.queryByText("Fix the build")).toBeNull());
    expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true }]);
  });

  it("asks before archiving a session that is mid-turn, and archives only when confirmed", async () => {
    renderList([session({ running: true, activity: "working" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(screen.getByText("Stops the session first.")).toBeTruthy();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText("Stops the session first.")).toBeNull();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Archive session" }));
    fireEvent.click(screen.getByRole("button", { name: "Archive" }));
    await waitFor(() => expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true }]));
  });

  it("asks before deleting a running session, and says it stops the session first", async () => {
    renderList([session({ running: true, activity: "waiting" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Delete session" }));
    expect(screen.getByText("Stops the session first.")).toBeTruthy();
    expect(argsTo("agent_session_delete")).toHaveLength(0);
  });

  it("offers Delete but not Unarchive on a running archived session", async () => {
    renderList([session({ running: true, activity: "waiting", archived: true })]);
    await screen.findByText("Fix the build");
    expect(screen.queryByRole("button", { name: "Unarchive session" })).toBeNull();
    expect(screen.getByRole("button", { name: "Delete session" })).toBeTruthy();
  });

  it("archives a session out of the list, under a collapsed Archived group", async () => {
    renderList([session({})]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    await waitFor(() => expect(screen.queryByText("Fix the build")).toBeNull());
    expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true }]);

    fireEvent.click(screen.getByRole("button", { name: "Archived (1)" }));
    expect(screen.getByText("Fix the build")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Unarchive session" })).toBeTruthy();
  });

  it("unarchives a session from the Archived group and lists it again", async () => {
    renderList([session({ id: NOTES, title: "Old notes", archived: true })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archived (1)" }));
    fireEvent.click(screen.getByRole("button", { name: "Unarchive session" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Archived (1)" })).toBeNull());
    expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: NOTES, archived: false }]);
    expect(screen.getByText("Old notes")).toBeTruthy();
  });

  it("asks before deleting, and deletes only when the user confirms", async () => {
    renderList([session({})]);
    fireEvent.click(await screen.findByRole("button", { name: "Delete session" }));
    expect(screen.getByText("Are you sure?")).toBeTruthy();
    expect(argsTo("agent_session_delete")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText("Are you sure?")).toBeNull();
    expect(argsTo("agent_session_delete")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Delete session" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(screen.queryByText("Fix the build")).toBeNull());
    expect(argsTo("agent_session_delete")).toEqual([{ sessionId: FIX }]);
  });

  it("keeps a session listed when deleting it fails", async () => {
    renderList([session({})], {
      agent_session_delete: () => {
        throw new Error("the disk is full");
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Delete session" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(argsTo("agent_session_delete")).toHaveLength(1));
    await waitFor(() => expect(screen.getByText("Fix the build")).toBeTruthy());
  });
});

describe("SessionList with All projects selected", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  const mixed = () => [
    session({}),
    session({ id: REFACTOR, title: "Refactor", running: true, activity: "working" }),
    session({ id: NOTES, title: "Write notes", project: "key-docs", folder: "/work/docs", running: true, activity: "question" }),
  ];

  /** The heading texts, in order. */
  const headings = (container: HTMLElement) =>
    Array.from(container.querySelectorAll("p.uppercase")).map((p) => p.textContent);

  it("groups by status by default, with the project as a pill on each row", async () => {
    const { container } = renderList(mixed());
    await screen.findByText("Write notes");
    expect(headings(container)).toEqual(["Needs you", "Working", "Earlier"]);
    await waitFor(() => expect(container.querySelectorAll("[data-project-pill]")).toHaveLength(3));
    expect(screen.getAllByText("App")).toHaveLength(2);
    expect(screen.getByText("Docs").className).toMatch(/bg-chart-/);
  });

  it("groups by project when chosen, most urgent first, without pills, and remembers it", async () => {
    const { container, unmount } = renderList(mixed());
    await screen.findByText("Write notes");
    fireEvent.click(screen.getByRole("button", { name: "Group by" }));
    fireEvent.click(screen.getByRole("option", { name: "Project" }));
    await waitFor(() => expect(headings(container)).toEqual(["Docs", "App"]));
    expect(container.querySelectorAll("[data-project-pill]")).toHaveLength(0);
    // Rows show their own state, so headings carry no second dot.
    expect(container.querySelectorAll("p.uppercase [data-session-state]")).toHaveLength(0);
    expect(localStorage.getItem("automatic.agentSessions.grouping")).toBe("project");

    unmount();
    const again = renderList(mixed());
    await screen.findByText("Write notes");
    await waitFor(() => expect(headings(again.container)).toEqual(["Docs", "App"]));
  });

  it("hides Group by and the pill when one project is selected", async () => {
    renderList(mixed(), {}, "key-app");
    await screen.findByText("Fix the build");
    expect(screen.queryByRole("button", { name: "Group by" })).toBeNull();
    expect(screen.queryByText("Write notes")).toBeNull();
    expect(screen.queryByText("App")).toBeNull();
  });
});
