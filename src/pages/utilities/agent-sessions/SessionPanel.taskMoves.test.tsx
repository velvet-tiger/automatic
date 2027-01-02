/** The box beside each merge of a session, and what came of it. */
import { invokeMock, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../../test/tauriMock";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AGENT_SESSION_EVENT, EMPTY_SESSION, type MergePress, type SessionSummary } from "../../../lib/agentSessions";
import { setUi2 } from "../../../lib/ui2";
import { detailOf, link, moveOffer, projectStatuses, shownMove, STATUS_NAMES, task, taskError, TRACKER } from "../../../plugins/tasks/fixtures";
import { clearTasks } from "../../../plugins/tasks/tasksStore";
import type { MoveOffer, ShownMove } from "../../../plugins/tasks/types";
import { H1, H2, statusReply, trustReply } from "../../workspace/projects/git/fixtures";
import { forgetNextStep } from "./nextStepCache";
import { DIRECTORY, mockRail, PROJECT_KEY, SESSION_ID } from "./rail/railFixtures";

vi.mock("./AgentSessionsProvider", () => ({ useAgentSessions: () => ({ sessions: [] }) }));

import SessionPanel from "./SessionPanel";

const WORKTREE = "/work/app/.automatic/worktrees/s1";
const TICK = moveOffer().moveTask!;
const BOX = `Also move SHOP-142 to ${STATUS_NAMES.done} after the merge`;
const session: SessionSummary = {
  id: SESSION_ID,
  agent: "claude",
  project: PROJECT_KEY,
  folder: WORKTREE,
  worktreeBranch: "session/s1",
  taskLink: link("SHOP-142"),
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};
const unmerged = {
  state: "unmerged",
  folder: WORKTREE,
  inWorktree: true,
  branch: "session/s1",
  mainBranch: "main",
  uncommittedFiles: 0,
  beforeSessionFiles: [],
  aheadOfMain: 1,
  sessionCommits: null,
  head: "50a2b9ea",
};
const uncommitted = { ...unmerged, state: "uncommitted", uncommittedFiles: 2 };
const PREVIEW = {
  folder: DIRECTORY,
  preview: {
    action: "merge",
    branch: "session/s1",
    branchHead: H2,
    current: "main",
    currentHead: H1,
    commits: [],
    total: 1,
    replayed: 0,
    fastForward: false,
    conflicts: [],
    blocked: null,
    stranded: [],
    strandedTotal: 0,
  },
};
const always = moveOffer({ show: false, mode: "always", moveTask: null });
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const box = () => screen.findByRole("checkbox", { name: BOX });
const fail = (error: unknown) => () => Promise.reject(error);

/** The panel of a linked session with commits to merge. Returns what it sends to the agent. */
async function show({ offer = moveOffer(), moves = [], plugins = ["tasks", "git"], over = {}, sessionOver = {}, reply = "Done." }: {
  offer?: MoveOffer | null;
  moves?: ShownMove[];
  plugins?: string[];
  over?: Record<string, InvokeRoute>;
  sessionOver?: Partial<SessionSummary>;
  /** The agent's last reply. */
  reply?: string;
} = {}) {
  await act(() =>
    mockRail({
      list_app_plugins: plugins.map((id) => ({ id, enabled: true })),
      agent_session_models: [],
      check_installed_editors: [],
      agent_session_next_step: unmerged,
      git_status: statusReply({ root: WORKTREE, branch: "session/s1" }),
      git_trust: trustReply({ trusted: true, folderTrusted: true }),
      git_remotes: [],
      git_session_merge_preview: PREVIEW,
      read_project_task_tracker: TRACKER,
      read_project_task: detailOf(task("SHOP-142", "started")),
      project_task_statuses: projectStatuses(),
      task_move_offer: offer,
      session_task_moves: moves,
      ...over,
    }),
  );
  const onSend = vi.fn((_text: string, _files: string[], _press?: MergePress) => Promise.resolve(true));
  const noop = () => {};
  render(
    <SessionPanel
      session={{ ...session, ...sessionOver }}
      agents={[]}
      projectName="App"
      projectDirectory={DIRECTORY}
      onOpenProject={noop}
      view={{ ...EMPTY_SESSION, entries: [{ kind: "user", text: "Fix it", attachments: [] }, { kind: "assistant", text: reply }] }}
      loading={false}
      error={null}
      onDismissError={noop}
      onSend={onSend}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
      onAnswerSessionRequest={() => Promise.resolve()}
      onSetMode={noop}
      onSetChoice={noop}
      onSwitchAgent={noop}
      onResume={() => Promise.resolve()}
      onRestartTurn={noop}
      onArchive={noop}
      onRename={noop}
    />,
  );
  await screen.findByRole("region", { name: "Next step" });
  return onSend;
}
const press = (onSend: Awaited<ReturnType<typeof show>>) => onSend.mock.calls.map(([, , sent]) => sent);

beforeEach(() => {
  resetInvokeMock();
  clearTasks();
  localStorage.clear();
  vi.mocked(listen).mockClear();
});
afterEach(() => {
  cleanup();
  forgetNextStep(SESSION_ID);
  act(() => setUi2(false));
});

describe.each([false, true])("the box beside Merge, UI 2.0 %s", (ui2) => {
  beforeEach(() => act(() => setUi2(ui2)));

  it.each([true, false])("goes with the message to the agent only when ticked: %s", async (ticked) => {
    const onSend = await show({ plugins: ["tasks"] });
    const tick = await box();
    expect(tick).toBeChecked();
    if (!ticked) fireEvent.click(tick);
    fireEvent.click(button("Merge to main"));
    expect(press(onSend)).toEqual([ticked ? { moveTask: TICK } : {}]);
  });

  it.each([true, false])("goes with Automatic's own merge only when ticked: %s", async (ticked) => {
    await show({ over: { git_session_merge: { kind: "done", operation: "merge", branch: "main", before: H1, after: H2, notUndoable: null } } });
    if (!ticked) fireEvent.click(await box());
    else await box();
    fireEvent.click(button("Merge to main…"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge into main" }));
    await waitFor(() => expect(calls("git_session_merge")).toHaveLength(1));
    expect(calls("git_session_merge")[0]!.moveTask).toEqual(ticked ? TICK : undefined);
    expect("moveTask" in calls("git_session_merge")[0]!).toBe(ticked);
  });

  it.each([true, false])("goes with the merge queue only when ticked: %s", async (ticked) => {
    await show();
    if (!ticked) fireEvent.click(await box());
    else await box();
    fireEvent.click(await screen.findByRole("button", { name: "Add to merge queue" }));
    await waitFor(() => expect(calls("session_merge_queue_add")).toHaveLength(1));
    expect(calls("session_merge_queue_add")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, archiveAfter: false, ...(ticked && { moveTask: TICK }) });
  });
});

describe("the box beside Merge", () => {
  it.each([true, false])("goes with a merge of several repositories only when ticked: %s", async (ticked) => {
    const names = ["crm", "web"];
    const merge = (name: string, state: string) => ({ name, branch: "session/x", into: "main", head: H1, state, commits: 1 });
    await show({
      sessionOver: { worktreeBranch: null, repositories: names.map((name) => ({ name, folder: `${WORKTREE}/${name}`, branch: "session/x" })) },
      over: {
        agent_session_next_step: { ...unmerged, repositories: names.map((name) => ({ ...unmerged, name })) },
        git_session_merge_set_preview: names.map((name) => merge(name, "ready")),
        git_session_merge_set: names.map((name) => merge(name, "merged")),
      },
    });
    if (!ticked) fireEvent.click(await box());
    else await box();
    fireEvent.click(button("Merge to main…"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge 2 repositories" }));
    await waitFor(() => expect(calls("git_session_merge_set")).toHaveLength(1));
    expect(calls("git_session_merge_set")[0]!.moveTask).toEqual(ticked ? TICK : undefined);
  });

  it("marks the request on Always too, and says what will happen in place of a box", async () => {
    const onSend = await show({ offer: always, plugins: ["tasks"] });
    expect(await screen.findByText(`SHOP-142 moves to ${STATUS_NAMES.done} after the merge.`)).toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).toBeNull();
    fireEvent.click(button("Merge to main"));
    expect(press(onSend)).toEqual([{}]);
  });

  it("marks \"Ask the agent instead\", and never a squash or any other request", async () => {
    const onSend = await show();
    await box();
    fireEvent.click(button("Merge to main…"));
    await screen.findByRole("button", { name: "Merge into main" });
    fireEvent.click(button("Ask the agent instead"));
    fireEvent.click(button("Other ways to merge to main…"));
    const squash = screen.getByRole("menuitem", { name: /Squash and merge/ });
    expect(squash).toHaveTextContent("Does not move SHOP-142");
    fireEvent.click(squash);
    fireEvent.click(button("Explain changes"));
    expect(press(onSend)).toEqual([{ moveTask: TICK }, undefined, undefined]);
  });

  it("starts unticked with the reason, and still sends a tick of the user", async () => {
    const offer = moveOffer({ ticked: false, reason: "ownWorkLeft", moveTask: { ...TICK, evenIfOthersOpen: true } });
    const onSend = await show({ offer, plugins: ["tasks"], over: { agent_session_next_step: uncommitted } });
    const tick = await box();
    expect(tick).not.toBeChecked();
    expect(screen.getByText("Not ticked: this session still has work that is not committed or merged.")).toBeInTheDocument();
    fireEvent.click(tick);
    fireEvent.click(button("Other ways to commit"));
    fireEvent.click(screen.getByRole("menuitem", { name: /Commit and merge/ }));
    expect(press(onSend)).toEqual([{ moveTask: { ...TICK, evenIfOthersOpen: true } }]);
  });

  it("is not offered while there are no commits to merge, so no tick is lost", async () => {
    const onSend = await show({ plugins: ["tasks"], over: { agent_session_next_step: { ...uncommitted, aheadOfMain: 0 } } });
    fireEvent.click(button("Other ways to commit"));
    fireEvent.click(screen.getByRole("menuitem", { name: /Commit and merge/ }));
    expect(press(onSend)).toEqual([{}]);
    expect(calls("task_move_offer")).toEqual([]);
    expect(screen.queryByRole("checkbox")).toBeNull();
  });

  it("sends the offer that was on screen while another one is read", async () => {
    let answer: (value: unknown) => void = () => {};
    let reads = 0;
    const onSend = await show({
      plugins: ["tasks"],
      over: { task_move_offer: () => (reads++ === 0 ? moveOffer() : new Promise((resolve) => (answer = resolve))), session_task_moves: [] },
    });
    await box();
    // A change that reached the tracker makes the panel read the offer again.
    invokeMock.mockImplementation(((before) => (name: string, args: InvokeArgs) =>
      name === "session_task_moves" ? Promise.resolve([shownMove({ id: "other", step: "undone" })]) : before!(name, args))(invokeMock.getMockImplementation()));
    await changed();
    await waitFor(() => expect(reads).toBe(2));
    fireEvent.click(button("Merge to main"));
    await act(async () => answer(moveOffer({ to: task("X", "canceled").status, moveTask: { ...TICK, statusId: "s-canceled" } })));
    expect(press(onSend)).toEqual([{ moveTask: TICK }]);
  });

  it("keeps an untick when the offer changes", async () => {
    let offer = moveOffer();
    let moves: ShownMove[] = [];
    const onSend = await show({ plugins: ["tasks"], over: { task_move_offer: () => offer, session_task_moves: () => moves } });
    fireEvent.click(await box());
    for (const next of [moveOffer({ ticked: false, reason: "ownWorkLeft" }), moveOffer()]) {
      offer = next;
      moves = [shownMove({ id: `m${moves.length}${next.ticked}`, step: "undone" })];
      const before = calls("task_move_offer").length;
      await changed();
      await waitFor(() => expect(calls("task_move_offer").length).toBeGreaterThan(before));
      await act(async () => {});
    }
    expect(await box()).not.toBeChecked();
    fireEvent.click(button("Merge to main"));
    expect(press(onSend)).toEqual([{}]);
  });

  it("keeps an untick when the user leaves the session and comes back", async () => {
    await show({ plugins: ["tasks"] });
    fireEvent.click(await box());
    cleanup();
    const onSend = await show({ plugins: ["tasks"] });
    expect(await box()).not.toBeChecked();
    fireEvent.click(button("Merge to main"));
    expect(press(onSend)).toEqual([{}]);
  });

  it("reads the offer again when a rate limit ends", async () => {
    let limited = true;
    await show({
      plugins: ["tasks"],
      over: { task_move_offer: () => (limited ? Promise.reject(taskError("rate_limited", "Linear asks to wait.", new Date(Date.now() + 200).toISOString())) : moveOffer()) },
    });
    expect(await screen.findByText(/Linear asks to wait/)).toBeInTheDocument();
    limited = false;
    expect(await screen.findByRole("checkbox", { name: BOX }, { timeout: 4000 })).toBeChecked();
  });

  it("lets the user's own Try again end a keychain failure", async () => {
    let locked = true;
    await show({ plugins: ["tasks"], over: { task_move_offer: () => (locked ? Promise.reject(taskError("secret_store", "The keychain said no.")) : moveOffer()) } });
    const again = await screen.findByRole("button", { name: "Check SHOP-142 again" });
    locked = false;
    fireEvent.click(again);
    expect(await box()).toBeChecked();
  });

  it("shows the box in a merge panel opened from the chat, also before the preview is read", async () => {
    let opening = false;
    const onSend = await show({
      reply: "Merge it.\n\n```automatic-git\nmerge\n```",
      over: { git_session_merge_preview: () => (opening ? new Promise(() => {}) : PREVIEW) },
    });
    await box();
    // The chat has the buttons while the bar, and its box, are hidden.
    fireEvent.click(button("Hide until the next reply"));
    expect(screen.queryByRole("checkbox")).toBeNull();
    const card = within(await screen.findByRole("group", { name: "Git: Merge this branch into the main branch" }));
    const open = await card.findByRole("button", { name: "Merge to main…" });
    await waitFor(() => expect(open).toBeEnabled());
    opening = true;
    fireEvent.click(open);
    expect(await card.findByText("Reading what the merge would do")).toBeInTheDocument();
    const tick = await card.findByRole("checkbox", { name: BOX });
    fireEvent.click(tick);
    fireEvent.click(card.getByRole("button", { name: "Ask the agent instead" }));
    expect(press(onSend)).toEqual([{}]);
  });

  it("says why there is no box after a failed read, and merges without one", async () => {
    const onSend = await show({ plugins: ["tasks"], over: { task_move_offer: fail(taskError("unreachable", "Linear cannot be reached.")) } });
    expect(await screen.findByText(/cannot offer to move SHOP-142 now. Linear cannot be reached./)).toBeInTheDocument();
    fireEvent.click(button("Merge to main"));
    expect(press(onSend)).toEqual([{}]);
  });

  it("reads and sends nothing while the Tasks plugin is off", async () => {
    const onSend = await show({ plugins: ["git"], moves: [shownMove({ canUndo: true })] });
    fireEvent.click(button("Merge to main…"));
    fireEvent.click(await screen.findByRole("button", { name: "Merge into main" }));
    await waitFor(() => expect(calls("git_session_merge")).toHaveLength(1));
    expect("moveTask" in calls("git_session_merge")[0]!).toBe(false);
    for (const command of ["task_move_offer", "session_task_moves", "project_task_statuses", "read_project_task", "read_project_task_tracker"]) expect(calls(command)).toEqual([]);
    expect(onSend).not.toHaveBeenCalled();
  });
});

/** Tell the panel that a step of a change was saved. */
async function changed() {
  const handlers = vi.mocked(listen).mock.calls.filter(([name]) => name === AGENT_SESSION_EVENT).map(([, handler]) => handler);
  const payload = { sessionId: SESSION_ID, seq: 9, event: { type: "taskStatusUpdated", ...shownMove() } };
  await act(async () => handlers.forEach((handler) => handler({ event: AGENT_SESSION_EVENT, id: 1, payload })));
}

describe("what came of a change", () => {
  const status = () => screen.findByRole("region", { name: "Status of SHOP-142" });

  it("offers Undo only when the engine allows it", async () => {
    await show({ moves: [shownMove({ canUndo: true })], over: { undo_task_move: null } });
    expect(await status()).toHaveTextContent(`SHOP-142 moved from ${STATUS_NAMES.started} to ${STATUS_NAMES.done}.`);
    fireEvent.click(within(await status()).getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls("undo_task_move")).toEqual([{ sessionId: SESSION_ID, moveId: "move-1" }]));
    cleanup();
    await show({ moves: [shownMove()] });
    expect(within(await status()).queryByRole("button", { name: "Undo" })).toBeNull();
  });

  it("keeps the merge and offers Try again after a failure", async () => {
    await show({ moves: [shownMove({ step: "failed", reason: "unreachable", canRetry: true })], over: { retry_task_move: fail("rateLimited") } });
    expect(await status()).toHaveTextContent("The work is merged, but SHOP-142 was not updated: Linear could not be reached.");
    fireEvent.click(within(await status()).getByRole("button", { name: "Try again" }));
    await waitFor(async () => expect(await status()).toHaveTextContent("Linear is refusing requests for now"));
    expect(calls("retry_task_move")).toEqual([{ sessionId: SESSION_ID, moveId: "move-1" }]);
  });

  it("answers a tick that changed nothing, and hides the line when it is closed", async () => {
    await show({ moves: [shownMove({ step: "skipped", reason: "nothingToMerge" })] });
    expect(await status()).toHaveTextContent("there were no commits to merge when you pressed the button");
    fireEvent.click(within(await status()).getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("region", { name: "Status of SHOP-142" })).toBeNull();
  });

  it("says nothing of a change of another task", async () => {
    await show({ moves: [shownMove({ link: link("SHOP-9") })] });
    await waitFor(() => expect(calls("session_task_moves").length).toBeGreaterThan(0));
    expect(screen.queryByRole("region", { name: /^Status of/ })).toBeNull();
  });

  it("reads the task again when the session's first change is done by the time it is read", async () => {
    let found: ShownMove[] = [];
    await show({ over: { session_task_moves: () => found } });
    await waitFor(() => expect(calls("read_project_task").length).toBeGreaterThan(0));
    const before = calls("read_project_task").length;
    found = [shownMove()];
    await changed();
    await waitFor(() => expect(calls("read_project_task").length).toBe(before + 1));
  });

  it("reads the task again when a change came while the session was closed", async () => {
    await show();
    await waitFor(() => expect(calls("read_project_task").length).toBeGreaterThan(0));
    cleanup();
    invokeMock.mockClear();
    await show({ moves: [shownMove({ atMs: Date.now() + 1000 })] });
    await waitFor(() => expect(calls("read_project_task")).toHaveLength(1));
  });

  it("reads the task again once a change arrives", async () => {
    let found: ShownMove[] = [shownMove({ step: "sending" })];
    await show({ over: { session_task_moves: () => found } });
    expect(await status()).toHaveTextContent("Moving SHOP-142");
    const before = calls("read_project_task").length;
    found = [shownMove()];
    await changed();
    await waitFor(() => expect(calls("read_project_task").length).toBe(before + 1));
  });
});

describe("the question after a pull request opened", () => {
  const asked = shownMove({ id: "pr", trigger: "pullRequest", step: "offered", canAnswer: true, to: { id: "s-review", name: "Tasting" }, reason: "otherSessionOpen" });

  it.each([
    ["Move to Tasting", true],
    ["Not now", false],
  ])("sends the answer of %s", async (name, accept) => {
    await show({ moves: [asked], over: { answer_task_move_offer: null } });
    const card = within(await screen.findByRole("region", { name: "Move SHOP-142?" }));
    expect(card.getByText("Move SHOP-142 to Tasting?")).toBeInTheDocument();
    expect(card.getByText(/Check this first: another session has work that is not merged/)).toBeInTheDocument();
    fireEvent.click(card.getByRole("button", { name }));
    await waitFor(() => expect(calls("answer_task_move_offer")).toEqual([{ sessionId: SESSION_ID, moveId: "pr", accept }]));
  });

  it("says why a failed merge change that is tried again asks first", async () => {
    await show({ moves: [{ ...asked, trigger: "merge", reason: "ownWorkLeft" }] });
    const card = await screen.findByRole("region", { name: "Move SHOP-142?" });
    expect(card).toHaveTextContent("The merge did not change the task so far.");
    expect(card).toHaveTextContent("Check this first: this session still has work that is not committed or merged.");
    expect(card).not.toHaveTextContent("pull request");
  });

  it("is gone once it was answered", async () => {
    await show({ moves: [{ ...asked, step: "declined", canAnswer: false }] });
    await waitFor(() => expect(calls("session_task_moves").length).toBeGreaterThan(0));
    expect(screen.queryByRole("region", { name: "Move SHOP-142?" })).toBeNull();
  });
});
