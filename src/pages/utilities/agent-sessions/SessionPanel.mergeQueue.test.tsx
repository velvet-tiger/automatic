/**
 * The project's merge queue in a session's Next Step bar: when "Add to
 * merge queue" shows, and what a queued session shows instead.
 */
import { invokeMock, resetInvokeMock, type InvokeRoute } from "../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../lib/agentSessions";
import { statusReply, trustReply } from "../../workspace/projects/git/fixtures";
import { MERGE_QUEUE_EVENT } from "./mergeQueue";
import { forgetNextStep } from "./nextStepCache";
import { DIRECTORY, mockRail, PROJECT_KEY, SESSION_ID } from "./rail/railFixtures";

const WORKTREE = "/work/app/.automatic/worktrees/s1";

const session: SessionSummary = {
  id: SESSION_ID,
  agent: "claude",
  project: PROJECT_KEY,
  folder: WORKTREE,
  worktreeBranch: "session/s1",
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

const row = (sessionId: string, over: Record<string, unknown> = {}) => ({
  sessionId,
  branch: `session/${sessionId}`,
  into: "main",
  waiting: null,
  merging: false,
  ...over,
});
const ahead = row("other");

async function renderPanel(openSessions: number | undefined, over: Record<string, InvokeRoute> = {}, gitPlugin = true) {
  await mockRail({
    list_app_plugins: [{ id: "git", enabled: gitPlugin }],
    agent_session_models: [],
    agent_session_next_step: unmerged,
    git_status: statusReply({ root: WORKTREE, branch: "session/s1" }),
    git_trust: trustReply({ trusted: true, folderTrusted: true }),
    git_remotes: [],
    ...over,
  });
  const noop = () => {};
  render(
    <SessionPanel
      session={session}
      openSessions={openSessions}
      agents={[]}
      projectName="App"
      projectDirectory={DIRECTORY}
      onOpenProject={noop}
      view={ended}
      loading={false}
      error={null}
      onSend={() => Promise.resolve(true)}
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
  await waitFor(() => expect(calls("agent_session_next_step").length).toBeGreaterThan(0));
}

const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args);
const addButton = () => screen.queryByRole("button", { name: "Add to merge queue" });
const mergeButton = () => screen.queryByRole("button", { name: /^Merge to main/ });

/** Send the backend's "the queue changed" event. */
async function queueChanged() {
  const handlers = vi.mocked(listen).mock.calls.filter(([name]) => name === MERGE_QUEUE_EVENT).map(([, handler]) => handler);
  expect(handlers.length).toBeGreaterThan(0);
  await act(async () => handlers[handlers.length - 1]({ event: MERGE_QUEUE_EVENT, id: 1, payload: { project: PROJECT_KEY } }));
}

beforeEach(() => {
  localStorage.clear();
  vi.mocked(listen).mockClear();
});

afterEach(() => {
  resetInvokeMock();
  forgetNextStep(SESSION_ID);
});

describe("Add to merge queue", () => {
  it("shows after the merge button when the project has another open session", async () => {
    await renderPanel(2);
    await waitFor(() => expect(addButton()).toBeInTheDocument());
    const labels = screen.getAllByRole("button").map((b) => b.textContent);
    expect(labels.indexOf("Merge to main…")).toBeGreaterThanOrEqual(0);
    expect(labels.indexOf("Merge to main…")).toBeLessThan(labels.indexOf("Add to merge queue"));
    expect(labels.indexOf("Add to merge queue")).toBeLessThan(labels.indexOf("Explain changes"));
  });

  it.each([
    ["this is the only open session", 1, {}, true],
    ["the count is not given", undefined, {}, true],
    ["the Git plugin is off", 2, {}, false],
    ["the work is not committed", 2, { agent_session_next_step: { ...unmerged, state: "uncommitted", uncommittedFiles: 1 } }, true],
    ["the agent made the worktree itself", 2, { agent_session_next_step: { ...unmerged, inWorktree: false } }, true],
  ] as const)("does not show when %s", async (_why, count, over, gitPlugin) => {
    await renderPanel(count, over, gitPlugin);
    await waitFor(() => expect(calls("session_merge_queue_list").length).toBeGreaterThan(0));
    await screen.findByRole("button", { name: "Explain changes" });
    expect(addButton()).toBeNull();
  });

  it("adds the session by its ids only, then shows its place", async () => {
    let queue = [ahead];
    await renderPanel(2, {
      session_merge_queue_list: () => queue,
      session_merge_queue_add: () => {
        queue = [ahead, row(SESSION_ID)];
        return null;
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Add to merge queue" }));
    expect(await screen.findByText("In merge queue · 2nd")).toBeInTheDocument();
    expect(calls("session_merge_queue_add")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID }]);
    expect(addButton()).toBeNull();
    expect(mergeButton()).toBeNull();
    expect(screen.getByRole("button", { name: "Explain changes" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Archive chat" })).toBeInTheDocument();
  });

  it("shows why it could not be added", async () => {
    await renderPanel(2, { session_merge_queue_add: () => Promise.reject("This session is archived.") });
    fireEvent.click(await screen.findByRole("button", { name: "Add to merge queue" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("This session is archived.");
    expect(addButton()).toBeInTheDocument();
  });

  it("shows a queue that cannot be read, and a reply it does not know", async () => {
    await renderPanel(2, { session_merge_queue_list: () => Promise.reject("The merge queue file is damaged.") });
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not read the merge queue: The merge queue file is damaged.");
    expect(addButton()).toBeNull();
  });

  it("rejects a reply it does not know", async () => {
    await renderPanel(2, { session_merge_queue_list: { items: [] } });
    expect(await screen.findByRole("alert")).toHaveTextContent("The merge queue reply is not a list.");
  });
});

describe("a queued session", () => {
  it("shows its place, why it waits and Remove, even as the last open session", async () => {
    let queue = [row(SESSION_ID, { waiting: "The agent is working on a turn." })];
    await renderPanel(1, {
      session_merge_queue_list: () => queue,
      session_merge_queue_remove: () => {
        queue = [];
        return null;
      },
    });
    expect(await screen.findByText("In merge queue · 1st")).toBeInTheDocument();
    expect(screen.getByText("The agent is working on a turn.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove from queue" }));
    await waitFor(() => expect(screen.queryByText("In merge queue · 1st")).toBeNull());
    expect(calls("session_merge_queue_remove")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID }]);
    expect(mergeButton()).toBeInTheDocument();
  });

  it("cannot be removed while it merges, and reads the git step again once it leaves", async () => {
    let queue = [row(SESSION_ID)];
    let step: Record<string, unknown> = unmerged;
    await renderPanel(2, { session_merge_queue_list: () => queue, agent_session_next_step: () => step });
    await screen.findByText("In merge queue · 1st");
    queue = [row(SESSION_ID, { merging: true })];
    await queueChanged();
    expect(await screen.findByText("Merging now")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Remove from queue" })).toBeDisabled();

    queue = [];
    step = { ...unmerged, state: "merged", aheadOfMain: 0 };
    await queueChanged();
    expect(await screen.findByText("Merged into main")).toBeInTheDocument();
    expect(screen.queryByText("Merging now")).toBeNull();
  });
});
