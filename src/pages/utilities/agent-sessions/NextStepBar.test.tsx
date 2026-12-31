/**
 * The Next Step bar in a session: it shows when a turn ends, its buttons
 * send their message or act in the app, Return in an empty box runs
 * nothing, an untouched worktree shows as a quiet note, and closing the
 * bar hides it. Also covers renaming from the panel's title line, which
 * this harness renders.
 */
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { useNextStep } from "./NextStepBar";
import { DIRECTORY, mockRail } from "./rail/railFixtures";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../lib/agentSessions";
import { parseNextStep } from "./nextStep";
import { forgetNextStep, keepNextStep, noteMerged, startNextStepRead } from "./nextStepCache";

const session: SessionSummary = {
  id: "s1",
  agent: "claude",
  project: "demo",
  folder: "/work/app",
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

const ended: SessionView = {
  ...EMPTY_SESSION,
  entries: [
    { kind: "user", text: "Fix the scroll", attachments: [] },
    { kind: "assistant", text: "Done." },
  ],
};

const unmerged = {
  state: "unmerged",
  folder: "/work/app/.claude/worktrees/scroll",
  inWorktree: true,
  branch: "fix/scroll",
  mainBranch: "main",
  uncommittedFiles: 0,
  beforeSessionFiles: [],
  aheadOfMain: 1,
  sessionCommits: null,
  head: "50a2b9ea",
};

const changesReply = {
  available: true,
  folder: "/work/app",
  inWorktree: false,
  baseKind: "head",
  base: "abc1234",
  mainBranch: null,
  head: "abc1234",
  files: [],
  truncated: false,
  insertions: 0,
  deletions: 0,
};

function renderPanel(
  view: SessionView,
  handlers: {
    onSend?: (text: string, files: string[]) => Promise<boolean>;
    onArchive?: () => void;
    onRename?: (title: string) => void;
    projectDirectory?: string;
    session?: SessionSummary;
  } = {},
) {
  const noop = () => {};
  return render(
    <SessionPanel
      session={handlers.session ?? session}
      agents={[]}
      projectName="demo"
      projectDirectory={handlers.projectDirectory ?? null}
      onOpenProject={noop}
      view={view}
      loading={false}
      error={null}
      onDismissError={() => {}}
      onSend={handlers.onSend ?? (() => Promise.resolve(true))}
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
      onArchive={handlers.onArchive ?? noop}
      onRename={handlers.onRename ?? noop}
    />,
  );
}

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [], agent_session_next_step: unmerged });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
  forgetNextStep("s1");
});

describe("Next Step bar", () => {
  it("shows the git state and sends the primary button's message on its own", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    const merge = await screen.findByRole("button", { name: /Merge to main/ });
    expect(screen.getByText("1 commit not in main")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("agent_session_next_step", { sessionId: "s1" });

    fireEvent.change(screen.getByLabelText("Message"), { target: { value: "half typed" } });
    fireEvent.click(merge);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Merge fix/scroll into main"), []);
    // What the user typed stays.
    expect(screen.getByLabelText("Message")).toHaveValue("half typed");
  });

  it("marks only the buttons that message the agent", async () => {
    renderPanel(ended);
    const marked = (button: HTMLElement) => button.querySelector("[data-agent-mark]") !== null;
    expect(marked(await screen.findByRole("button", { name: "Merge to main" }))).toBe(true);
    expect(marked(screen.getByRole("button", { name: "Explain changes" }))).toBe(true);
    expect(marked(screen.getByRole("button", { name: "Archive chat" }))).toBe(false);
  });

  it("sends a squash merge from the Merge button's menu", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to merge to main" }));
    const menu = screen.getByRole("menu", { name: "Merge to main" });
    expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual(["Merge", "Squash and merge"]);

    fireEvent.click(within(menu).getByRole("menuitem", { name: "Squash and merge" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Squash-merge fix/scroll into main"), []);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });

  it("sends commit and open PR from the Commit button's menu", async () => {
    mockInvoke({
      agent_session_models: [],
      agent_session_next_step: { ...unmerged, state: "uncommitted", uncommittedFiles: 2, aheadOfMain: 0 },
    });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to commit" }));
    const menu = screen.getByRole("menu", { name: "Commit" });
    expect(within(menu).getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Commit",
      "Commit and merge to main",
      "Commit and open PR",
    ]);

    fireEvent.click(within(menu).getByRole("menuitem", { name: "Commit and open PR" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("open a pull request from fix/scroll into main"), []);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });

  it("remembers the last commit choice in each project, and falls back when it is not offered", async () => {
    const uncommitted = { ...unmerged, state: "uncommitted", uncommittedFiles: 2, aheadOfMain: 0 };
    mockInvoke({ agent_session_models: [], agent_session_next_step: uncommitted });
    const first = renderPanel(ended);
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to commit" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Commit and open PR" }));
    expect(screen.getByRole("button", { name: "Commit and open PR" })).toBeInTheDocument();
    first.unmount();

    const onSend = vi.fn(() => Promise.resolve(true));
    const second = renderPanel(ended, { onSend });
    fireEvent.click(await screen.findByRole("button", { name: "Commit and open PR" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("open a pull request from fix/scroll into main"), []);
    fireEvent.click(screen.getByRole("button", { name: "Other ways to commit and open pr" }));
    expect(screen.getAllByRole("menuitem").map((item) => item.textContent)).toEqual([
      "Commit",
      "Commit and merge to main",
      "Commit and open PR",
    ]);
    second.unmount();

    const other = renderPanel(ended, { session: { ...session, project: "other" } });
    expect(await screen.findByRole("button", { name: "Commit" })).toBeInTheDocument();
    other.unmount();

    forgetNextStep("s1");
    mockInvoke({ agent_session_models: [], agent_session_next_step: { ...uncommitted, branch: "main" } });
    renderPanel(ended);
    expect(await screen.findByRole("button", { name: "Commit" })).toBeInTheDocument();
  });

  it("closes the Merge menu on Escape without sending", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to merge to main" }));
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(onSend).not.toHaveBeenCalled();
  });

  it("runs nothing on Return in an empty message box", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    await screen.findByRole("button", { name: /Merge to main/ });
    fireEvent.keyDown(screen.getByLabelText("Message"), { key: "Enter" });
    expect(onSend).not.toHaveBeenCalled();
  });

  it("shows an untouched worktree as a quiet note with a Delete button", async () => {
    mockInvoke({ agent_session_models: [], agent_session_next_step: { ...unmerged, state: "untouched", aheadOfMain: 0 } });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    const remove = await screen.findByRole("button", { name: "Delete" });
    expect(screen.getByText("This worktree has not changed and can be deleted at any time.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Hide until the next reply" })).not.toBeInTheDocument();
    fireEvent.keyDown(screen.getByLabelText("Message"), { key: "Enter" });
    expect(onSend).not.toHaveBeenCalled();
    fireEvent.click(remove);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Delete the worktree /work/app/.claude/worktrees/scroll"), []);
  });

  it("offers Merge and Explain changes, and no Review or Rework", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(ended, { onSend });
    fireEvent.click(await screen.findByRole("button", { name: "Explain changes" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Do not change any files."), []);
    expect(screen.queryByRole("button", { name: "Review" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Rework" })).not.toBeInTheDocument();
  });

  it("opens the Changes panel from the uncommitted file count", async () => {
    mockInvoke({
      agent_session_models: [],
      agent_session_next_step: { ...unmerged, state: "uncommitted", uncommittedFiles: 2, aheadOfMain: 0 },
      agent_session_changes: changesReply,
    });
    renderPanel(ended);
    const count = await screen.findByRole("button", { name: "2 files" });
    expect(screen.getByRole("button", { name: "Commit" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Explain changes" })).toBeInTheDocument();
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();
    fireEvent.click(count);
    const sidebar = await screen.findByRole("complementary", { name: "Session details" });
    expect(within(sidebar).getByRole("region", { name: "Changes" })).toBeInTheDocument();
  });

  it("pins the Changes panel from the file count when the session has a rail", async () => {
    await mockRail({
      agent_session_models: [],
      agent_session_next_step: { ...unmerged, state: "uncommitted", uncommittedFiles: 2, aheadOfMain: 0 },
      agent_session_changes: changesReply,
    });
    renderPanel(ended, { projectDirectory: DIRECTORY });
    const count = await screen.findByRole("button", { name: "2 files" });
    expect(screen.queryByRole("complementary", { name: "Session details" })).not.toBeInTheDocument();
    fireEvent.click(count);
    const sidebar = await screen.findByRole("complementary", { name: "Session details" });
    expect(await within(sidebar).findByRole("region", { name: "Changes" })).toBeInTheDocument();
    expect(within(sidebar).getByRole("button", { name: "Unpin Changes" })).toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem("automatic.agentSessions.rail.pinnedPanels") ?? "[]")).toContain("changes");
  });

  it("shows work done on main as a quiet note with Archive chat", async () => {
    mockInvoke({
      agent_session_models: [],
      agent_session_next_step: {
        ...unmerged,
        state: "clean",
        inWorktree: false,
        folder: "/work/app",
        branch: "main",
        aheadOfMain: 0,
        sessionCommits: 1,
        beforeSessionFiles: [".gitignore"],
      },
    });
    renderPanel(ended);
    expect(await screen.findByText("Done · 1 commit in main")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Archive chat/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Commit" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Hide until the next reply" })).not.toBeInTheDocument();
  });

  it("archives a clean session in the app", async () => {
    mockInvoke({ agent_session_models: [], agent_session_next_step: { ...unmerged, state: "clean", inWorktree: false, folder: "/work/app" } });
    const onArchive = vi.fn();
    renderPanel(ended, { onArchive });
    const archive = await screen.findByRole("button", { name: /Archive chat/ });
    // Return does not archive: it would end the session by accident.
    fireEvent.keyDown(screen.getByLabelText("Message"), { key: "Enter" });
    expect(onArchive).not.toHaveBeenCalled();
    fireEvent.click(archive);
    expect(onArchive).toHaveBeenCalled();
  });

  it("archives a finished session from its quiet note, never from Return", async () => {
    mockInvoke({ agent_session_models: [], agent_session_next_step: { ...unmerged, state: "finished" } });
    const onArchive = vi.fn();
    renderPanel(ended, { onArchive });
    const archive = await screen.findByRole("button", { name: "Archive" });
    expect(screen.getByText("This session's worktree has been removed. The chat can be archived.")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByLabelText("Message"), { key: "Enter" });
    expect(onArchive).not.toHaveBeenCalled();
    fireEvent.click(archive);
    expect(onArchive).toHaveBeenCalled();
  });

  it("hides when closed", async () => {
    renderPanel(ended);
    await screen.findByRole("button", { name: /Merge to main/ });
    expect(screen.getByRole("region", { name: "Next step" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Hide until the next reply" }));
    expect(screen.queryByRole("region", { name: "Next step" })).not.toBeInTheDocument();
  });

  it("shows the step kept from the turn's end at once, then the fresh one", async () => {
    keepNextStep("s1", parseNextStep({ ...unmerged, aheadOfMain: 9 }), startNextStepRead());
    let answer: (reply: unknown) => void = () => {};
    mockInvoke({
      agent_session_models: [],
      agent_session_next_step: () => new Promise((resolve) => (answer = resolve)),
    });
    renderPanel(ended);
    expect(await screen.findByText("9 commits not in main")).toBeInTheDocument();
    answer(unmerged);
    expect(await screen.findByText("1 commit not in main")).toBeInTheDocument();
  });

  it("turns green as soon as a merge is recorded, while every git read is still running", async () => {
    keepNextStep("s1", parseNextStep(unmerged), startNextStepRead());
    let answer: (reply: unknown) => void = () => {};
    mockInvoke({
      agent_session_models: [],
      agent_session_next_step: () => new Promise((resolve) => (answer = resolve)),
    });
    renderPanel(ended);
    expect(await screen.findByText("1 commit not in main")).toBeInTheDocument();
    act(() => noteMerged("s1", "fix/scroll", "main"));
    expect(screen.getByText("Merged into main")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Merge to main/ })).not.toBeInTheDocument();
    // The read that started before the merge ends late.
    await act(async () => answer(unmerged));
    expect(screen.getByText("Merged into main")).toBeInTheDocument();
  });

  it("waits for open background tasks instead of showing the bar", async () => {
    renderPanel(
      { ...ended, entries: [...ended.entries, { kind: "assistant", text: "```automatic-git\nmerge\n```" }] },
      { session: { ...session, activity: "waiting", activitySince: "2026-12-10T00:00:00Z", backgroundTasks: 2 } },
    );
    expect(await screen.findByText("Waiting on 2 background tasks")).toBeInTheDocument();
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("agent_session_models", expect.anything()));
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_next_step", expect.anything());
    expect(screen.queryByRole("region", { name: "Next step" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Merge to main/ })).not.toBeInTheDocument();
  });

  it("shows the bar beside servers left running, and lists what they are", async () => {
    renderPanel(ended, {
      session: {
        ...session,
        activity: "waiting",
        activitySince: "2026-12-10T00:00:00Z",
        backgroundTasks: 2,
        awaitedBackgroundTasks: 0,
        backgroundTaskDescriptions: ["Start the app", "Start the worker"],
      },
    });
    expect(await screen.findByRole("region", { name: "Next step" })).toBeInTheDocument();
    expect(screen.getByText("2 background tasks running")).toBeInTheDocument();
    expect(screen.queryByText(/Waiting on/)).not.toBeInTheDocument();
    expect(screen.getByText("Archiving this chat stops them.")).toBeInTheDocument();
    expect(screen.getByText("Start the worker")).toBeInTheDocument();
  });

  it("does not read git while a turn runs or before the first message", async () => {
    renderPanel({ ...ended, turnActive: true });
    renderPanel(EMPTY_SESSION);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("agent_session_models", expect.anything()));
    expect(invokeMock).not.toHaveBeenCalledWith("agent_session_next_step", expect.anything());
  });
});

describe("useNextStep with slow git reads", () => {
  /** Replies for each `agent_session_next_step` call, sent when the test says so. */
  function heldReads() {
    const replies: ((value: unknown) => void)[] = [];
    mockInvoke({ agent_session_next_step: () => new Promise((resolve) => replies.push(resolve)) });
    return replies;
  }
  const renderStep = () =>
    renderHook(({ enabled, refresh }) => useNextStep("s1", enabled, refresh), {
      initialProps: { enabled: true, refresh: 0 },
    });

  it("shows a read that outlasts a refresh, then runs one follow-up for all the refreshes", async () => {
    const replies = heldReads();
    const { result, rerender } = renderStep();
    rerender({ enabled: true, refresh: 1 });
    rerender({ enabled: true, refresh: 2 });
    expect(replies).toHaveLength(1);

    await act(async () => replies[0](unmerged));
    expect(result.current?.state).toBe("unmerged");
    await waitFor(() => expect(replies).toHaveLength(2));

    await act(async () => replies[1]({ ...unmerged, state: "merged" }));
    expect(result.current?.state).toBe("merged");
    expect(replies).toHaveLength(2);
  });

  it("drops a read that a new turn overtook", async () => {
    const replies = heldReads();
    const { result, rerender } = renderStep();
    rerender({ enabled: false, refresh: 0 });
    act(() => forgetNextStep("s1"));
    rerender({ enabled: true, refresh: 0 });

    await act(async () => replies[0](unmerged));
    expect(result.current).toBeNull();
    await waitFor(() => expect(replies).toHaveLength(2));
    await act(async () => replies[1]({ ...unmerged, state: "merged" }));
    expect(result.current?.state).toBe("merged");
  });

  it("shows the step read at the turn's end while its own read still runs", () => {
    heldReads();
    const { result } = renderStep();
    expect(result.current).toBeNull();
    act(() => keepNextStep("s1", parseNextStep(unmerged), startNextStepRead()));
    expect(result.current?.state).toBe("unmerged");
  });

  it("starts no follow-up after the bar closes", async () => {
    const replies = heldReads();
    const { rerender, unmount } = renderStep();
    rerender({ enabled: true, refresh: 1 });
    unmount();
    await act(async () => replies[0](unmerged));
    expect(replies).toHaveLength(1);
  });
});

describe("Panel title", () => {
  it("renames the session on double-click, and saves once on Enter", async () => {
    const onRename = vi.fn();
    renderPanel(ended, { onRename });
    fireEvent.doubleClick(screen.getByText("Demo"));
    const box = screen.getByLabelText("Session name");
    expect(box).toHaveValue("Demo");
    fireEvent.change(box, { target: { value: "Scroll fix" } });
    fireEvent.keyDown(box, { key: "Enter" });
    expect(onRename).toHaveBeenCalledTimes(1);
    expect(onRename).toHaveBeenCalledWith("Scroll fix");
    expect(screen.queryByLabelText("Session name")).not.toBeInTheDocument();
  });
});
