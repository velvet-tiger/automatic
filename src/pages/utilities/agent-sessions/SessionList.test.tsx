/**
 * The Sessions area's saved sessions: Archive and Delete on every
 * session, archived sessions in a collapsed group, and a confirmation before
 * a delete or an archive that cuts off work in progress. A right-click menu
 * puts a session On hold or takes it off hold, and moves it to another project.
 */
import { describe, it, expect, afterEach, beforeEach } from "vitest";
import { act, render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { mockInvoke, resetInvokeMock, invokeMock, type InvokeArgs, type InvokeRoute } from "../../../test/tauriMock";
import { AgentSessionsProvider } from "./AgentSessionsProvider";
import SessionList from "./SessionList";
import { projectPillClass, type AgentSetup, type SessionSummary } from "../../../lib/agentSessions";
import { agentSetup } from "../../../test/agentSetup";
import { setUi2 } from "../../../lib/ui2";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../../lib/agentSessionsSetting";
import { loadOrchestratorsEnabled, resetOrchestratorsEnabledForTests } from "../../../lib/orchestratorsSetting";

const FIX = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
const REFACTOR = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
const NOTES = "2f6a9d1c-3b8e-4f70-a2c5-8e1d4b7f6a90";

const ready: AgentSetup = agentSetup();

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
  backgroundTasks: 0,
  ...over,
});

/** The sessions the mocked backend holds. Archive and delete change them. */
let saved: SessionSummary[] = [];

/** Render the sidebar with `list` saved. `over` replaces canned responses. `project` is the open project. */
function renderList(list: SessionSummary[], over: Record<string, InvokeRoute> = {}, project: string | null = null) {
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
      return null;
    },
    agent_session_delete: (args: InvokeArgs) => {
      saved = saved.filter((s) => s.id !== args?.sessionId);
    },
    ...over,
  });
  return render(
    <AgentSessionsProvider active project={project}>
      <SessionList />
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
        return null;
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(screen.queryByText("Stops the session first.")).toBeNull();
    await waitFor(() => expect(screen.queryByText("Fix the build")).toBeNull());
    expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true, from: "sessionList" }]);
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
    await waitFor(() => expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true, from: "sessionList" }]));
  });

  it("asks before archiving a session with a background task open", async () => {
    renderList([session({ running: true, activity: "waiting", backgroundTasks: 1 })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(screen.getByText("Stops the session first.")).toBeTruthy();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);
  });

  it("says the worktree may go too when archiving a running session that has one", async () => {
    renderList([session({ running: true, activity: "working", worktreeBranch: "session/x", workState: "merged" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(screen.getByText("Stops the session first. Its worktree may also be removed.")).toBeTruthy();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);
  });

  it("asks before archiving an idle worktree session whose work is not merged", async () => {
    renderList([session({ running: true, activity: "waiting", worktreeBranch: "session/x", workState: "unmerged" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(
      screen.getByText("Its work is not merged yet. Its worktree may be removed, but the branch is kept."),
    ).toBeTruthy();
    expect(screen.queryByText(/Stops the session first/)).toBeNull();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Archive" }));
    await waitFor(() =>
      expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true, from: "sessionList" }]),
    );
  });

  it("asks before archiving a worktree session whose work was never checked", async () => {
    renderList([session({ worktreeBranch: "session/x" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(
      screen.getByText("Its work has not been checked yet. Its worktree may be removed, but the branch is kept."),
    ).toBeTruthy();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);
  });

  it("asks before archiving a worktree session whose work git cannot place", async () => {
    renderList([session({ worktreeBranch: "session/x", workState: "none" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(
      screen.getByText("Automatic cannot tell whether its work is merged. Its worktree may be removed, but the branch is kept."),
    ).toBeTruthy();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);
  });

  it("asks before archiving a worktree session with uncommitted changes", async () => {
    renderList([session({ worktreeBranch: "session/x", workState: "uncommitted" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(screen.getByText("It has uncommitted changes.")).toBeTruthy();
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);
  });

  it("archives a worktree session whose work is merged without asking", async () => {
    renderList([session({ worktreeBranch: "session/x", workState: "merged" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    await waitFor(() =>
      expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true, from: "sessionList" }]),
    );
  });

  it("asks before deleting a mid-turn session, and says it stops the session first", async () => {
    renderList([session({ running: true, activity: "working" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Delete session" }));
    expect(screen.getByText("Stops the session first.")).toBeTruthy();
    expect(argsTo("agent_session_delete")).toHaveLength(0);
  });

  it("asks before deleting a waiting session without saying it stops a busy session", async () => {
    renderList([session({ running: true, activity: "waiting" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Delete session" }));
    expect(screen.getByText("Are you sure?")).toBeTruthy();
    expect(screen.queryByText(/Stops the session first/)).toBeNull();
    expect(argsTo("agent_session_delete")).toHaveLength(0);
  });

  it("says a mid-turn worktree session stops first before naming its unmerged work", async () => {
    renderList([session({ running: true, activity: "working", worktreeBranch: "session/x", workState: "unmerged" })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archive session" }));
    expect(
      screen.getByText("Stops the session first. Its work is not merged yet. Its worktree may be removed, but the branch is kept."),
    ).toBeTruthy();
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
    expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: FIX, archived: true, from: "sessionList" }]);

    fireEvent.click(screen.getByRole("button", { name: "Archived (1)" }));
    expect(screen.getByText("Fix the build")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Unarchive session" })).toBeTruthy();
  });

  it("lists the newest ten archived sessions and counts them all", async () => {
    renderList(Array.from({ length: 12 }, (_, i) => session({ id: `old-${i}`, title: `Old ${i}`, archived: true })));
    fireEvent.click(await screen.findByRole("button", { name: "Archived (12)" }));
    expect(screen.getAllByText(/^Old \d+$/).map((e) => e.textContent)).toEqual(Array.from({ length: 10 }, (_, i) => `Old ${i}`));
    expect(screen.getByRole("button", { name: "View all archived sessions" })).toBeTruthy();
  });

  it("unarchives a session from the Archived group and lists it again", async () => {
    renderList([session({ id: NOTES, title: "Old notes", archived: true })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archived (1)" }));
    fireEvent.click(screen.getByRole("button", { name: "Unarchive session" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Archived (1)" })).toBeNull());
    expect(argsTo("agent_session_set_archived")).toEqual([{ sessionId: NOTES, archived: false, from: "sessionList" }]);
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
    // Each status heading takes the colour of its rows' dot.
    const tones = Array.from(container.querySelectorAll("p.uppercase")).map(
      (p) => p.className.match(/text-(warning|brand|text-muted)\b/)?.[0],
    );
    expect(tones).toEqual(["text-warning", "text-brand", "text-text-muted"]);
    await waitFor(() => expect(container.querySelectorAll("[data-project-pill]")).toHaveLength(3));
    expect(screen.getAllByText("App")).toHaveLength(2);
    expect(screen.getByText("Docs")).toHaveClass(projectPillClass("key-docs"));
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

  it("lists a session saved under the open project's name, before keys existed", async () => {
    renderList([session({ title: "Saved by name", project: "App" }), session({ id: NOTES, title: "Write notes", project: "key-docs" })], {}, "key-app");
    expect(await screen.findByText("Saved by name")).toBeTruthy();
    expect(screen.queryByText("Write notes")).toBeNull();
    expect(screen.queryByText("No sessions in this project")).toBeNull();
  });

  it("hides Group by and the pill when one project is selected", async () => {
    renderList(mixed(), {}, "key-app");
    await screen.findByText("Fix the build");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Group by" })).toBeNull());
    expect(screen.queryByText("Write notes")).toBeNull();
    expect(screen.queryByText("App")).toBeNull();
  });
});

describe("SessionList linked orchestrator work", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  const REVIEW = "5c3d2e1f-0a9b-4c8d-b7e6-f5a4b3c2d1e0";

  /** The session ids of the rows, in order, with "^" before a nested one. */
  const rowOrder = (container: HTMLElement) =>
    Array.from(container.querySelectorAll("[data-session-row]")).map(
      (li) => `${li.getAttribute("data-nested") ? "^" : ""}${li.getAttribute("data-session-row")}`,
    );

  /** The heading texts, in order. */
  const headings = (container: HTMLElement) =>
    Array.from(container.querySelectorAll("p.uppercase")).map((p) => p.textContent);

  it("nests a reviewer under its author, whatever the reviewer's own status", async () => {
    const { container } = renderList([
      session({ id: REVIEW, title: "Review: Fix the build", reviews: FIX, running: true, activity: "working" }),
      session({ id: FIX, running: true, activity: "waiting", workStage: "review" }),
      session({ id: NOTES, title: "Write notes" }),
    ]);
    await screen.findByText("Review: Fix the build");
    // The author waits on its review, not the user, so it sits in Working.
    expect(headings(container)).toEqual(["Working", "Earlier"]);
    expect(rowOrder(container)).toEqual([FIX, `^${REVIEW}`, NOTES]);
    const nested = container.querySelector(`[data-session-row="${REVIEW}"]`)!;
    expect(nested.querySelector("[data-connector]")).not.toBeNull();
    expect(nested.textContent).toContain("Claude Code · reviewing this work");
    for (const id of [FIX, NOTES]) {
      const top = container.querySelector(`[data-session-row="${id}"]`)!;
      expect(top.querySelector("[data-connector]")).toBeNull();
      expect(top.querySelector("[data-reviewing]")).toBeNull();
    }
    // Staged work shows the Working dot, as its heading does.
    expect(container.querySelector(`[data-session-row="${FIX}"] [data-session-state]`)?.getAttribute("data-session-state")).toBe("working");
  });

  it("lists a reviewer on its own when its author is archived", async () => {
    const { container } = renderList([
      session({ id: REVIEW, title: "Review: Fix the build", reviews: FIX, running: true, activity: "working" }),
      session({ id: FIX, archived: true }),
    ]);
    await screen.findByText("Review: Fix the build");
    expect(rowOrder(container)).toEqual([REVIEW]);
    expect(headings(container)).toEqual(["Working"]);
    expect(container.querySelector("[data-connector]")).toBeNull();
    expect(container.querySelector("[data-reviewing]")).toBeNull();
  });

  it("shows the work's reference before its title, and its stage after the project pill", async () => {
    const { container } = renderList([
      session({ id: FIX, externalRef: "AIK-12", running: true, activity: "waiting", workStage: "review" }),
      session({ id: REFACTOR, title: "Refactor", running: true, activity: "waiting", workStage: "mergeQueue" }),
      session({ id: NOTES, title: "Write notes", workStage: "done" }),
    ]);
    await screen.findByText("Write notes");
    expect(container.querySelector("[data-external-ref]")?.textContent).toBe("AIK-12");
    const badges = Array.from(container.querySelectorAll("[data-work-stage]")).map((b) => b.textContent);
    expect(badges).toEqual(["In review", "Ready to merge", "Merged"]);
    await waitFor(() => expect(container.querySelectorAll("[data-project-pill]")).toHaveLength(3));
    const row = container.querySelector(`[data-session-row="${FIX}"]`)!;
    const pill = row.querySelector("[data-project-pill]")!;
    const badge = row.querySelector("[data-work-stage]")!;
    expect(pill.compareDocumentPosition(badge) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("does not cut a project's pill short, so its whole name shows", async () => {
    // jsdom has no layout, so this pins the classes that clipped the name:
    // `truncate` ellipsed it, and `max-w-[60%]` capped it at a share of its own width.
    const { container } = renderList([session({ id: FIX, running: true, activity: "working" })]);
    await screen.findByText("Fix the build");
    await waitFor(() => expect(container.querySelector("[data-project-pill]")).not.toBeNull());
    const pill = container.querySelector("[data-project-pill]")!;
    expect(pill).not.toHaveClass("truncate");
    expect(pill).not.toHaveClass("max-w-[60%]");
    expect(pill).toHaveClass("whitespace-normal", "break-words");
  });

  it("highlights the author and its reviewers while either row is hovered", async () => {
    const { container } = renderList([
      session({ id: FIX, running: true, activity: "working" }),
      session({ id: REVIEW, title: "Review: Fix the build", reviews: FIX, running: true, activity: "working" }),
      session({ id: NOTES, title: "Write notes" }),
    ]);
    await screen.findByText("Review: Fix the build");
    const linked = () => Array.from(container.querySelectorAll("[data-linked]")).map((li) => li.getAttribute("data-session-row"));
    fireEvent.mouseEnter(container.querySelector(`[data-session-row="${REVIEW}"]`)!);
    expect(linked()).toEqual([FIX, REVIEW]);
    fireEvent.mouseLeave(container.querySelector(`[data-session-row="${REVIEW}"]`)!);
    expect(linked()).toEqual([]);
    fireEvent.mouseEnter(container.querySelector(`[data-session-row="${NOTES}"]`)!);
    expect(linked()).toEqual([]);
  });

  it("offers no Orchestrator grouping while orchestrators are off, and falls back to Status", async () => {
    localStorage.setItem("automatic.agentSessions.grouping", "orchestrator");
    const { container } = renderList([session({ id: FIX, running: true, activity: "working" })]);
    await screen.findByText("Fix the build");
    expect(headings(container)).toEqual(["Working"]);
    fireEvent.click(screen.getByRole("button", { name: "Group by" }));
    expect(screen.queryByRole("option", { name: "Orchestrator" })).toBeNull();
    expect(screen.getByRole("option", { name: "Project" })).toBeTruthy();
  });
});

describe("SessionList pauses", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  /** Records a pause and a restart on the saved sessions, as the backend does. */
  const pausing: Record<string, InvokeRoute> = {
    agent_session_pause: () => {
      saved = saved.map((s) => ({ ...s, paused: true }));
      return "sent";
    },
    agent_session_restart_paused: () => {
      saved = saved.map((s) => ({ ...s, paused: false }));
      return "sent";
    },
  };

  it("pauses a working session from its menu and restarts it", async () => {
    renderList([session({ running: true, activity: "working" })], pausing);
    fireEvent.contextMenu(await screen.findByText("Fix the build"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Pause" }));
    await waitFor(() => expect(screen.getByText("Paused").className).toContain("text-paused"));
    expect(argsTo("agent_session_pause")).toEqual([{ sessionId: FIX }]);

    fireEvent.contextMenu(screen.getByText("Fix the build"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Restart" }));
    await waitFor(() => expect(screen.queryByText("Paused")).toBeNull());
    expect(argsTo("agent_session_restart_paused")).toEqual([{ sessionId: FIX }]);
  });

  it("offers no Pause for a session that waits for the user", async () => {
    renderList([session({ running: true, activity: "waiting" })]);
    fireEvent.contextMenu(await screen.findByText("Fix the build"));
    expect(screen.queryByRole("menuitem", { name: "Pause" })).toBeNull();
  });
});

describe("SessionList holds", () => {
  afterEach(() => {
    act(() => setUi2(false));
  });

  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  /** Records each hold on the saved sessions, as the backend does. */
  const holding: Record<string, InvokeRoute> = {
    agent_session_set_on_hold: (args: InvokeArgs) => {
      saved = saved.map((s) => (s.id === args?.sessionId ? { ...s, onHold: args?.onHold === true } : s));
    },
  };

  /** Right-clicks a row, and returns its open menu. */
  function openMenu(title: string) {
    fireEvent.contextMenu(screen.getByText(title));
    return screen.getByRole("menu", { name: "Session actions" });
  }

  it("puts an idle session on hold from its right-click menu, without asking", async () => {
    renderList([session({})], holding);
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    fireEvent.click(screen.getByRole("menuitem", { name: "Put on hold" }));
    await waitFor(() => expect(screen.getByText("On hold")).toBeTruthy());
    expect(argsTo("agent_session_set_on_hold")).toEqual([{ sessionId: FIX, onHold: true }]);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("asks before putting a busy session on hold, and holds it only when confirmed", async () => {
    renderList([session({ running: true, activity: "working" })], holding);
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    fireEvent.click(screen.getByRole("menuitem", { name: "Put on hold" }));
    expect(screen.getByText("Stops the session first.")).toBeTruthy();
    expect(argsTo("agent_session_set_on_hold")).toHaveLength(0);

    fireEvent.click(screen.getByRole("button", { name: "Put on hold" }));
    await waitFor(() => expect(argsTo("agent_session_set_on_hold")).toEqual([{ sessionId: FIX, onHold: true }]));
  });

  it("takes a held session off hold from its menu, without asking", async () => {
    renderList([session({ onHold: true })], holding);
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    fireEvent.click(screen.getByRole("menuitem", { name: "Remove from hold" }));
    await waitFor(() => expect(screen.queryByText("On hold")).toBeNull());
    expect(argsTo("agent_session_set_on_hold")).toEqual([{ sessionId: FIX, onHold: false }]);
  });

  /** Records each move on the saved sessions, as the backend does. */
  const moving: Record<string, InvokeRoute> = {
    agent_session_move_project: (args: InvokeArgs) => {
      saved = saved.map((s) => (s.id === args?.sessionId ? { ...s, project: String(args?.project) } : s));
    },
  };

  it("moves a session to another project from its right-click menu", async () => {
    renderList([session({})], moving, "key-app");
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    fireEvent.click(screen.getByRole("menuitem", { name: "Move to project…" }));
    const picker = screen.getByRole("menu", { name: "Move to project" });
    // Only the other project is offered.
    expect(within(picker).getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["Docs"]);
    fireEvent.click(within(picker).getByRole("menuitem", { name: "Docs" }));
    await waitFor(() => expect(screen.queryByText("Fix the build")).toBeNull());
    expect(argsTo("agent_session_move_project")).toEqual([{ sessionId: FIX, project: "key-docs" }]);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("does not offer a move while the agent is working, or for an orchestrator's session", async () => {
    renderList([
      session({ running: true, activity: "working" }),
      session({ id: REFACTOR, title: "Refactor", orchestratorId: "o1" }),
    ]);
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    expect(screen.queryByRole("menuitem", { name: "Move to project…" })).toBeNull();
    fireEvent.keyDown(document, { key: "Escape" });
    openMenu("Refactor");
    expect(screen.queryByRole("menuitem", { name: "Move to project…" })).toBeNull();
  });

  /** Records each complete mark on the saved sessions, as the backend does. */
  const completing: Record<string, InvokeRoute> = {
    agent_session_set_complete: (args: InvokeArgs) => {
      saved = saved.map((s) =>
        s.id === args?.sessionId ? { ...s, completeOverride: args?.complete as boolean | null } : s,
      );
    },
  };

  it("offers Mark not complete on a finished session, and the list moves it to Earlier", async () => {
    renderList([session({ workState: "finished" })], completing);
    await screen.findByText("Complete");
    openMenu("Fix the build");
    expect(screen.queryByRole("menuitem", { name: "Mark complete" })).toBeNull();
    fireEvent.click(screen.getByRole("menuitem", { name: "Mark not complete" }));
    await waitFor(() => expect(screen.queryByText("Complete")).toBeNull());
    expect(screen.getByText("Earlier")).toBeTruthy();
    expect(argsTo("agent_session_set_complete")).toEqual([{ sessionId: FIX, complete: false }]);
  });

  it("offers Mark complete on an open session, and the list moves it to Complete", async () => {
    renderList([session({ workState: "unmerged" })], completing);
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    expect(screen.queryByRole("menuitem", { name: "Mark not complete" })).toBeNull();
    fireEvent.click(screen.getByRole("menuitem", { name: "Mark complete" }));
    await waitFor(() => expect(screen.getByText("Complete")).toBeTruthy());
    expect(argsTo("agent_session_set_complete")).toEqual([{ sessionId: FIX, complete: true }]);
  });

  it("checks finished sessions once when the list first loads", async () => {
    renderList([session({ worktreeBranch: "session/fix" })]);
    await screen.findByText("Fix the build");
    await waitFor(() => expect(argsTo("agent_session_sweep_complete")).toHaveLength(1));
  });

  /** Records each rename on the saved sessions, as the backend does. */
  const renaming: Record<string, InvokeRoute> = {
    agent_session_rename: (args: InvokeArgs) => {
      saved = saved.map((s) => (s.id === args?.sessionId ? { ...s, title: String(args?.title) } : s));
    },
  };

  it("renames a session from its right-click menu, and keeps a running one running", async () => {
    renderList([session({ running: true, activity: "working" })], renaming);
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    fireEvent.click(screen.getByRole("menuitem", { name: "Rename" }));
    const box = screen.getByLabelText("Session name");
    expect(box).toHaveValue("Fix the build");
    expect(box).toHaveFocus();

    fireEvent.change(box, { target: { value: "  Release notes  " } });
    fireEvent.keyDown(box, { key: "Enter" });
    await screen.findByText("Release notes");
    expect(argsTo("agent_session_rename")).toEqual([{ sessionId: FIX, title: "Release notes" }]);
    expect(argsTo("agent_session_set_archived")).toHaveLength(0);
    expect(argsTo("agent_session_set_on_hold")).toHaveLength(0);
    expect(screen.queryByLabelText("Session name")).toBeNull();
  });

  it("cancels a rename on Escape, and saves nothing for an empty or unchanged name", async () => {
    renderList([session({})], renaming);
    await screen.findByText("Fix the build");
    for (const finish of ["Escape", "empty", "unchanged"]) {
      openMenu("Fix the build");
      fireEvent.click(screen.getByRole("menuitem", { name: "Rename" }));
      const box = screen.getByLabelText("Session name");
      if (finish === "Escape") {
        fireEvent.change(box, { target: { value: "Other" } });
        fireEvent.keyDown(box, { key: "Escape" });
      } else {
        if (finish === "empty") fireEvent.change(box, { target: { value: "   " } });
        fireEvent.blur(box);
      }
      expect(screen.queryByLabelText("Session name")).toBeNull();
    }
    expect(screen.getByText("Fix the build")).toBeTruthy();
    expect(argsTo("agent_session_rename")).toHaveLength(0);
  });

  it("keeps the old name when a rename fails", async () => {
    renderList([session({})], {
      agent_session_rename: () => {
        throw "A session name must be one line of text";
      },
    });
    await screen.findByText("Fix the build");
    openMenu("Fix the build");
    fireEvent.click(screen.getByRole("menuitem", { name: "Rename" }));
    const box = screen.getByLabelText("Session name");
    fireEvent.change(box, { target: { value: "New name" } });
    fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(argsTo("agent_session_rename")).toHaveLength(1));
    expect(screen.getByText("Fix the build")).toBeTruthy();
  });

  it("shows the On hold group only while a session is held", async () => {
    const { unmount } = renderList([session({})]);
    await screen.findByText("Fix the build");
    expect(screen.queryByText("On hold")).toBeNull();
    unmount();

    renderList([session({ onHold: true, title: "Parked" })]);
    await screen.findByText("Parked");
    expect(screen.getByText("On hold")).toBeTruthy();
  });

  it("lists a session waiting on its background task under Working, and says what it waits on", async () => {
    renderList([
      session({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z", backgroundTasks: 1 }),
    ]);
    await screen.findByText("Fix the build");
    expect(screen.getByText("Working")).toBeTruthy();
    expect(screen.queryByText("Your turn")).toBeNull();
    expect(screen.getByText("Waiting on background task ·")).toBeTruthy();
  });

  it.each([false, true])("lists sessions that wait on an orchestrator apart from the user's turn (UI 2.0: %s)", async (ui2) => {
    setUi2(ui2);
    const wait = { on: "orchestrator", orchestratorId: "o", name: "Test Manager", since: "2026-12-07T00:00:00Z" } as const;
    const idle = { running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z" } as const;
    const { container } = renderList([
      session({ ...idle, id: "s-asked", title: "Asked", wait }),
      session({ ...idle, id: "s-lost", title: "Lost", wait, waitLost: "paused" }),
      session({ ...idle, id: "s-says", title: "Says why", wait: { on: "user", reason: "Waiting for your merges to land" } }),
    ]);
    await screen.findByText("Asked");
    // UI 2.0 headings carry no tone. The dots do.
    expect(screen.getByText("Your turn").className.includes("text-success")).toBe(!ui2);
    expect(screen.getByText("Waiting on others").className.includes("text-on-others")).toBe(!ui2);
    const row = (id: string) => container.querySelector(`[data-session-row="${id}"]`)!;
    const shown = (id: string) => [
      row(id).querySelector("[data-session-state]")?.getAttribute("data-session-state"),
      row(id).querySelector("[data-session-wait]")?.textContent,
    ];
    expect(shown("s-asked")).toEqual(["onOthers", "Waiting on Test Manager"]);
    expect(shown("s-lost")).toEqual(["waiting", "Test Manager is paused"]);
    expect(shown("s-says")).toEqual(["waiting", "Agent: “Waiting for your merges to land”"]);
    // Your turn comes first, and the wait on others after it.
    const order = [...container.querySelectorAll("[data-session-row]")].map((r) => r.getAttribute("data-session-row"));
    expect(order).toEqual(["s-lost", "s-says", "s-asked"]);
  });

  it.each([false, true])("lists a queued session under Waiting on others with its place (UI 2.0: %s)", async (ui2) => {
    setUi2(ui2);
    const wait = { on: "queue", queueId: "q", name: "Tests and builds", since: "2026-12-07T00:00:00Z" } as const;
    const { container } = renderList([
      session({ running: true, activity: "waiting", activitySince: "2026-12-07T00:00:00Z", wait, queuePlace: 1 }),
    ]);
    await screen.findByText("Fix the build");
    expect(screen.getByText("Waiting on others")).toBeInTheDocument();
    expect(screen.queryByText("Your turn")).toBeNull();
    expect(container.querySelector("[data-session-wait]")?.textContent).toBe("First in Tests and builds");
    expect(container.querySelector('[data-session-state="onOthers"]')).not.toBeNull();
  });

  it("colours the On hold heading and keeps the row free of visible On hold text", async () => {
    const { container } = renderList([session({ onHold: true })]);
    await screen.findByText("Fix the build");
    expect(screen.getByText("On hold").className).toContain("text-on-hold");
    // The row says On hold only to screen readers, beside the hidden dot.
    const rowLabel = screen.getByText("On hold:");
    expect(rowLabel.className).toContain("sr-only");
    expect(container.querySelector('[data-session-state="onHold"]')).toBeTruthy();
  });

  it("marks a held row for screen readers when grouped by project, with no On hold heading", async () => {
    localStorage.setItem("automatic.agentSessions.grouping", "project");
    const { container } = renderList([session({ onHold: true })]);
    await screen.findByText("Fix the build");
    expect(screen.queryByText("On hold")).toBeNull();
    expect(screen.getByText("On hold:").className).toContain("sr-only");
    expect(container.querySelector('[data-session-state="onHold"]')).toBeTruthy();
  });

  it("opens the menu from the keyboard with Shift+F10, and closes it with Escape", async () => {
    renderList([session({})]);
    await screen.findByText("Fix the build");
    fireEvent.keyDown(screen.getByText("Fix the build").closest("li")!, { key: "F10", shiftKey: true });
    expect(screen.getByRole("menu", { name: "Session actions" })).toBeTruthy();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("offers no menu on an archived session", async () => {
    renderList([session({ archived: true })]);
    fireEvent.click(await screen.findByRole("button", { name: "Archived (1)" }));
    fireEvent.contextMenu(screen.getByText("Fix the build"));
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

describe("SessionList in UI 2.0", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    setUi2(true);
  });

  afterEach(() => {
    act(() => {
      setUi2(false);
      resetOrchestratorsEnabledForTests();
      resetAgentSessionsEnabledForTests();
    });
    localStorage.clear();
  });

  const row = (id: string) => document.querySelector<HTMLElement>(`[data-session-row="${id}"]`)!;

  it("names the agent only when the listed sessions use more than one", async () => {
    renderList([session({}), session({ id: NOTES, title: "Write notes", project: "key-docs" })]);
    await screen.findByText("Fix the build");
    expect(row(FIX)).not.toHaveTextContent("Claude Code");
    expect(row(FIX)).toHaveTextContent("App");
    expect(row(NOTES)).toHaveTextContent("Docs");
  });

  it("shows each row's project as a coloured pill, but not inside one project", async () => {
    const mine = [session({}), session({ id: NOTES, title: "Write notes", project: "key-docs" })];
    const { unmount } = renderList(mine);
    await screen.findByText("Fix the build");
    await waitFor(() => expect(row(NOTES).querySelector("[data-project-pill]")).toHaveTextContent(/^Docs$/));
    expect(row(FIX).querySelector("[data-project-pill]")).toHaveClass(projectPillClass("key-app"));
    expect(row(NOTES).querySelector("[data-project-pill]")).toHaveClass(projectPillClass("key-docs"));
    unmount();
    renderList(mine, {}, "key-app");
    await screen.findByText("Fix the build");
    await waitFor(() => expect(document.querySelectorAll("[data-project-pill]")).toHaveLength(0));
  });

  it("names every agent once two agents are listed", async () => {
    renderList([session({}), session({ id: NOTES, title: "Write notes", agent: "codex" })], {
      agent_session_list_agents: [ready, agentSetup({ agent: "codex", label: "Codex" })],
    });
    await screen.findByText("Fix the build");
    expect(row(FIX)).toHaveTextContent("Claude Code");
    expect(row(NOTES)).toHaveTextContent("Codex");
  });

  it("ignores the agents of archived sessions until they are shown", async () => {
    renderList([session({}), session({ id: NOTES, title: "Write notes", agent: "codex", archived: true })]);
    await screen.findByText("Fix the build");
    expect(row(FIX)).not.toHaveTextContent("Claude Code");
    fireEvent.click(screen.getByRole("button", { name: "Archived 1" }));
    expect(row(FIX)).toHaveTextContent("Claude Code");
  });

  it("counts the rows under each heading, reviews included", async () => {
    renderList([
      session({ running: true, activity: "working" }),
      session({ id: REFACTOR, title: "Review: Fix the build", reviews: FIX, running: true, activity: "working" }),
      session({ id: NOTES, title: "Write notes" }),
    ]);
    await screen.findByText("Fix the build");
    expect(screen.getByText("Working", { selector: "p > span" }).parentElement).toHaveTextContent(/^Working2$/);
    expect(screen.getByText("Earlier", { selector: "p > span" }).parentElement).toHaveTextContent(/^Earlier1$/);
  });

  it.each([
    ["a project's list", "key-app"],
    ["the View all list", null],
  ])("puts the dot on the title line in %s", async (_name, project) => {
    renderList([session({ running: true, activity: "working" })], {}, project);
    const title = await screen.findByText("Fix the build");
    const dots = row(FIX).querySelectorAll("[data-session-state]");
    expect(dots).toHaveLength(1);
    expect(dots[0].parentElement?.parentElement).toContainElement(title);
    expect(dots[0].compareDocumentPosition(title) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("keeps the second line's height in a project's list, as in View all", async () => {
    renderList([session({ running: true, activity: "working" })], {}, "key-app");
    await screen.findByText("Fix the build");
    expect(row(FIX).querySelector("button")?.children).toHaveLength(2);
    expect(row(FIX).querySelector("button")?.lastElementChild).toHaveClass("min-h-4");
  });

  it("keeps the second line's height for every row grouped by project", async () => {
    renderList([session({ running: true, activity: "working" })]);
    await screen.findByText("Fix the build");
    fireEvent.click(screen.getByRole("button", { name: "Group by" }));
    fireEvent.click(await screen.findByRole("option", { name: "Project" }));
    await waitFor(() => expect(row(FIX).querySelector("[data-project-pill]")).toBeNull());
    expect(row(FIX).querySelector("button")?.children).toHaveLength(2);
    expect(row(FIX).querySelector("button")?.lastElementChild).toHaveClass("min-h-4");
  });

  it("still says On hold to screen readers when a held row's second line is empty", async () => {
    renderList([session({ onHold: true, running: true, activity: "working" })], {}, "key-app");
    await screen.findByText("Fix the build");
    expect(screen.getByText("On hold:", { selector: "li *" })).toHaveClass("sr-only");
    expect(row(FIX).querySelector('[data-session-state="onHold"]')).toBeInTheDocument();
  });

  it("still says Paused to screen readers when a paused row's second line is empty", async () => {
    renderList([session({ paused: true, running: true, activity: "waiting" })], {}, "key-app");
    await screen.findByText("Fix the build");
    expect(screen.getByText("Paused:", { selector: "li *" })).toHaveClass("sr-only");
    expect(row(FIX).querySelector('[data-session-state="paused"]')).toBeInTheDocument();
  });

  it("shows a session as Pausing until its turn ends", async () => {
    renderList([
      session({ running: true, activity: "working", paused: true }),
      session({ id: NOTES, title: "Write notes", running: true, activity: "waiting", paused: true }),
    ]);
    await screen.findByText("Fix the build");
    expect(row(FIX)).toHaveTextContent("Pausing");
    expect(row(NOTES)).not.toHaveTextContent("Pausing");
    expect(row(NOTES)).toHaveTextContent("Paused:");
    expect(row(NOTES).querySelector('[data-session-state="paused"]')).not.toBeNull();
  });

  it("changes the look without closing an open menu", async () => {
    act(() => setUi2(false));
    renderList([session({})]);
    fireEvent.contextMenu(await screen.findByText("Fix the build"));
    act(() => setUi2(true));
    expect(screen.getByRole("menu", { name: "Session actions" })).toBeInTheDocument();
  });

  it("puts New session above the orchestrators", async () => {
    renderList([session({})], {
      read_settings: { agent_sessions_enabled: true, orchestrators_enabled: true },
      orchestrator_list: [],
    });
    await act(async () => {
      await loadAgentSessionsEnabled();
      await loadOrchestratorsEnabled();
    });
    const button = await screen.findByRole("button", { name: "New session" });
    const heading = await screen.findByText("Orchestrators");
    expect(button.compareDocumentPosition(heading) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    act(() => setUi2(false));
    expect(
      screen.getByRole("button", { name: "New session" }).compareDocumentPosition(screen.getByText("Orchestrators")) &
        Node.DOCUMENT_POSITION_PRECEDING,
    ).toBeTruthy();
  });
});
