/**
 * The project's merge queue in a session's Next Step bar: when "Add to
 * merge queue" shows, and what a queued session shows instead.
 */
import { invokeMock, resetInvokeMock, type InvokeRoute } from "../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, gitActedNotice, saveQueueArchive, type SessionSummary, type SessionView } from "../../../lib/agentSessions";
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
  agentCanFix: false,
  merging: false,
  archiveAfter: false,
  ...over,
});
const ahead = row("other");

/** Render the panel as {@link renderPanel} does, without waiting for the Next Step bar. */
async function renderSession(
  hasMergeQueue: boolean,
  over: Record<string, InvokeRoute> = {},
  gitPlugin = true,
  shown: { session?: Partial<SessionSummary>; view?: Partial<SessionView> } = {},
  onSend: (message: string, files: string[]) => Promise<boolean> = () => Promise.resolve(true),
) {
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
  const panel = (view: Partial<SessionView> = {}) => (
    <SessionPanel
      session={{ ...session, ...shown.session }}
      hasMergeQueue={hasMergeQueue}
      agents={[]}
      projectName="App"
      projectDirectory={DIRECTORY}
      onOpenProject={noop}
      view={{ ...ended, ...shown.view, ...view }}
      loading={false}
      error={null}
      onDismissError={() => {}}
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
    />
  );
  const { rerender, unmount } = render(panel());
  return { unmount, showView: (view: Partial<SessionView>) => rerender(panel(view)) };
}

async function renderPanel(hasMergeQueue: boolean, over: Record<string, InvokeRoute> = {}, gitPlugin = true) {
  const shown = await renderSession(hasMergeQueue, over, gitPlugin);
  await screen.findByRole("region", { name: "Next step" });
  await waitFor(() => expect(calls("agent_session_next_step").length).toBeGreaterThan(0));
  return shown;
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

describe("Merge and archive", () => {
  const openMenu = async () => fireEvent.click(await screen.findByRole("button", { name: "Other ways to merge to main…" }));

  it("merges and then archives the only open session, from the merge button's menu", async () => {
    let queue: unknown[] = [];
    await renderPanel(true, {
      session_merge_queue_list: () => queue,
      session_merge_queue_add: () => {
        queue = [row(SESSION_ID, { archiveAfter: true })];
        return null;
      },
    });
    await openMenu();
    expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Merge and archive", "Squash and merge"]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Merge and archive" }));
    expect(await screen.findByText("In merge queue · 1st · Archives after merge")).toBeInTheDocument();
    expect(calls("session_merge_queue_add")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID, archiveAfter: true }]);
  });

  it("does not change the queue button's saved choice", async () => {
    await renderPanel(true, { session_merge_queue_list: [], session_merge_queue_add: null });
    await openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Merge and archive" }));
    await waitFor(() => expect(calls("session_merge_queue_add")).toHaveLength(1));
    await act(async () => {});
    expect(addButton()).toBeInTheDocument();
  });

  it("is not offered when the Git plugin is off, because the agent does the merge", async () => {
    await renderPanel(true, {}, false);
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to merge to main" }));
    expect(screen.queryByRole("menuitem", { name: "Merge and archive" })).toBeNull();
  });
});

describe("Add to merge queue", () => {
  it("shows after the merge button for unmerged work", async () => {
    await renderPanel(true);
    await waitFor(() => expect(addButton()).toBeInTheDocument());
    const labels = screen.getAllByRole("button").map((b) => b.textContent);
    expect(labels.indexOf("Merge to main…")).toBeGreaterThanOrEqual(0);
    expect(labels.indexOf("Merge to main…")).toBeLessThan(labels.indexOf("Add to merge queue"));
    expect(labels.indexOf("Add to merge queue")).toBeLessThan(labels.indexOf("Explain changes"));
    // Automatic runs the merge and the queue itself, so neither has the agent's mark.
    expect(mergeButton()?.querySelector("[data-agent-mark]")).toBeNull();
    expect(addButton()?.querySelector("[data-agent-mark]")).toBeNull();
  });

  it.each([
    ["the Git plugin is off", {}, false],
    ["the work is not committed", { agent_session_next_step: { ...unmerged, state: "uncommitted", uncommittedFiles: 1 } }, true],
    ["the agent made the worktree itself", { agent_session_next_step: { ...unmerged, inWorktree: false } }, true],
  ] as const)("does not show when %s", async (_why, over, gitPlugin) => {
    await renderPanel(true, over, gitPlugin);
    await waitFor(() => expect(calls("session_merge_queue_list").length).toBeGreaterThan(0));
    await screen.findByRole("button", { name: "Explain changes" });
    expect(addButton()).toBeNull();
  });

  it("does not show, or read the queue, for a session with no place in it", async () => {
    await renderPanel(false);
    await screen.findByRole("button", { name: "Explain changes" });
    expect(addButton()).toBeNull();
    expect(calls("session_merge_queue_list")).toEqual([]);
  });

  it("adds the session by its ids only, then shows its place", async () => {
    let queue = [ahead];
    await renderPanel(true, {
      session_merge_queue_list: () => queue,
      session_merge_queue_add: () => {
        queue = [ahead, row(SESSION_ID)];
        return null;
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Add to merge queue" }));
    expect(await screen.findByText("In merge queue · 2nd")).toBeInTheDocument();
    expect(calls("session_merge_queue_add")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID, archiveAfter: false }]);
    expect(addButton()).toBeNull();
    expect(mergeButton()).toBeNull();
    expect(screen.getByRole("button", { name: "Explain changes" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Archive when done" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Archive chat" })).toBeNull();
  });

  it("adds the session to be archived after its merge, from the button's menu", async () => {
    let queue = [ahead];
    await renderPanel(true, {
      session_merge_queue_list: () => queue,
      session_merge_queue_add: () => {
        queue = [ahead, row(SESSION_ID, { archiveAfter: true })];
        return null;
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to add to merge queue" }));
    expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Add to merge queue", "Add to queue and archive"]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Add to queue and archive" }));
    expect(await screen.findByText("In merge queue · 2nd · Archives after merge")).toBeInTheDocument();
    expect(calls("session_merge_queue_add")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID, archiveAfter: true }]);
  });

  it("leads with the way last chosen in this project, and keeps the menu's order", async () => {
    await renderPanel(true, { session_merge_queue_list: [], session_merge_queue_add: null });
    const names = () => screen.getAllByRole("menuitem").map((i) => i.textContent);
    fireEvent.click(await screen.findByRole("button", { name: "Other ways to add to merge queue" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Add to queue and archive" }));
    const archive = await screen.findByRole("button", { name: "Add to queue and archive" });
    await waitFor(() => expect(calls("session_merge_queue_add")).toHaveLength(1));
    await act(async () => {});
    fireEvent.click(archive);
    await waitFor(() => expect(calls("session_merge_queue_add")).toHaveLength(2));
    expect(calls("session_merge_queue_add")[1]).toMatchObject({ archiveAfter: true });
    await act(async () => {});

    fireEvent.click(screen.getByRole("button", { name: "Other ways to add to queue and archive" }));
    expect(names()).toEqual(["Add to merge queue", "Add to queue and archive"]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Add to merge queue" }));
    expect(await screen.findByRole("button", { name: "Add to merge queue" })).toBeInTheDocument();
  });

  it("uses the stored choice in a new chat, and ignores another project's", async () => {
    saveQueueArchive("another-project", true);
    const first = await renderPanel(true);
    await waitFor(() => expect(addButton()).toBeInTheDocument());
    first.unmount();
    saveQueueArchive(PROJECT_KEY, true);
    await renderPanel(true);
    expect(await screen.findByRole("button", { name: "Add to queue and archive" })).toBeInTheDocument();
  });

  it("shows why it could not be added", async () => {
    await renderPanel(true, { session_merge_queue_add: () => Promise.reject("This session is archived.") });
    fireEvent.click(await screen.findByRole("button", { name: "Add to merge queue" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("This session is archived.");
    expect(addButton()).toBeInTheDocument();
  });

  it("shows a queue that cannot be read, and a reply it does not know", async () => {
    await renderPanel(true, { session_merge_queue_list: () => Promise.reject("The merge queue file is damaged.") });
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not read the merge queue: The merge queue file is damaged.");
    expect(addButton()).toBeNull();
  });

  it("rejects a reply it does not know", async () => {
    await renderPanel(true, { session_merge_queue_list: { items: [] } });
    expect(await screen.findByRole("alert")).toHaveTextContent("The merge queue reply is not a list.");
  });
});

describe("Fix with agent", () => {
  const waiting = "The folder main is checked out in has changes that are not committed.";
  const blocked = row(SESSION_ID, { waiting, agentCanFix: true });
  const fixButton = () => screen.queryByRole("button", { name: "Fix with agent" });

  it("asks this chat's agent to clear the block, and keeps the place in the queue", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    await renderSession(true, { session_merge_queue_list: [blocked] }, true, {}, onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Fix with agent" }));
    expect(onSend).toHaveBeenCalledTimes(1);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining(waiting), []);
    expect(calls("session_merge_queue_remove")).toEqual([]);
    expect(screen.getByRole("button", { name: "Remove from queue" })).toBeInTheDocument();
  });

  it("stays when the bar is closed", async () => {
    await renderPanel(true, { session_merge_queue_list: [blocked] });
    await screen.findByRole("button", { name: "Fix with agent" });
    fireEvent.click(screen.getByRole("button", { name: "Hide until the next reply" }));
    expect(screen.getByRole("region", { name: "Merge queue" })).toContainElement(fixButton());
  });

  it("does not show for a wait that passes by itself", async () => {
    await renderPanel(true, { session_merge_queue_list: [{ ...blocked, agentCanFix: false }] });
    await screen.findByText("In merge queue · 1st");
    expect(fixButton()).toBeNull();
  });

  it.each([
    ["stopped", { session: { running: false } }],
    ["paused", { session: { paused: true } }],
    ["in a turn", { view: { turnActive: true } }],
  ] as const)("does not show while the session is %s", async (_state, shown) => {
    await renderSession(true, { session_merge_queue_list: [blocked] }, true, shown);
    await screen.findByText("In merge queue · 1st");
    expect(fixButton()).toBeNull();
  });
});

describe("a queued session", () => {
  it("shows its place, why it waits and Remove, even as the last open session", async () => {
    let queue = [row(SESSION_ID, { waiting: "main is not checked out in any folder." })];
    await renderPanel(true, {
      session_merge_queue_list: () => queue,
      session_merge_queue_remove: () => {
        queue = [];
        return null;
      },
    });
    expect(await screen.findByText("In merge queue · 1st")).toBeInTheDocument();
    expect(screen.getByText("main is not checked out in any folder.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Remove from queue" }));
    await waitFor(() => expect(screen.queryByText("In merge queue · 1st")).toBeNull());
    expect(calls("session_merge_queue_remove")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID }]);
    expect(mergeButton()).toBeInTheDocument();
  });

  it("archives when done, not now, while it merges", async () => {
    let queue = [row(SESSION_ID, { merging: true })];
    await renderPanel(true, {
      session_merge_queue_list: () => queue,
      session_merge_queue_archive_when_done: () => {
        queue = [row(SESSION_ID, { merging: true, archiveAfter: true })];
        return null;
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Archive when done" }));
    expect(await screen.findByText("Merging now · Archives after merge")).toBeInTheDocument();
    expect(calls("session_merge_queue_archive_when_done")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID }]);
    expect(screen.queryByRole("button", { name: /^Archive/ })).toBeNull();
  });

  it("cannot be removed while it merges, and reads the git step again once it leaves", async () => {
    let queue = [row(SESSION_ID)];
    let step: Record<string, unknown> = unmerged;
    await renderPanel(true, { session_merge_queue_list: () => queue, agent_session_next_step: () => step });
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

  it.each([
    ["stopped", { session: { running: false } }],
    ["paused", { session: { paused: true } }],
    ["in a turn", { view: { turnActive: true } }],
    ["waiting on a background task", { session: { backgroundTasks: 1 } }],
  ] as const)("shows only its place in the queue while it is %s", async (_state, shown) => {
    let queue = [ahead, row(SESSION_ID, { waiting: "Another git action is running in this project." })];
    const routes = {
      session_merge_queue_list: () => queue,
      session_merge_queue_remove: () => {
        queue = [ahead];
        return null;
      },
    };
    await renderSession(true, routes, true, shown);
    expect(await screen.findByRole("region", { name: "Merge queue" })).toHaveTextContent("In merge queue · 2nd");
    expect(screen.getByText("Another git action is running in this project.")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Next step" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Remove from queue" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Merge queue" })).toBeNull());
  });

  it("shows nothing for a stopped session that is not queued", async () => {
    await renderSession(true, { session_merge_queue_list: [ahead] }, true, { session: { running: false } });
    await waitFor(() => expect(calls("session_merge_queue_list").length).toBeGreaterThan(1));
    expect(screen.queryByRole("region", { name: "Merge queue" })).toBeNull();
  });

  it("keeps its place when the bar is closed", async () => {
    await renderPanel(true, { session_merge_queue_list: [row(SESSION_ID)] });
    await screen.findByText("In merge queue · 1st");
    fireEvent.click(screen.getByRole("button", { name: "Hide until the next reply" }));
    expect(screen.queryByRole("region", { name: "Next step" })).toBeNull();
    expect(screen.getByRole("region", { name: "Merge queue" })).toHaveTextContent("In merge queue · 1st");
  });

  it("reads again once it hears changes, so one made just before is not missed", async () => {
    let queue = [ahead, row(SESSION_ID)];
    let hears: (stop: () => void) => void = () => {};
    vi.mocked(listen).mockImplementation((name) =>
      name === MERGE_QUEUE_EVENT ? new Promise((resolve) => (hears = resolve)) : Promise.resolve(() => {}),
    );
    try {
      await renderPanel(true, { session_merge_queue_list: () => queue });
      await screen.findByText("In merge queue · 2nd");
      queue = [row(SESSION_ID)];
      await act(async () => hears(() => {}));
      expect(await screen.findByText("In merge queue · 1st")).toBeInTheDocument();
    } finally {
      vi.mocked(listen).mockImplementation(() => Promise.resolve(() => {}));
    }
  });

  it("drops an error about a place the session no longer has", async () => {
    let queue = [ahead, row(SESSION_ID)];
    await renderPanel(true, {
      session_merge_queue_list: () => queue,
      session_merge_queue_remove: () => Promise.reject("This session is being merged now."),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Remove from queue" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("This session is being merged now.");
    queue = [row(SESSION_ID)];
    await queueChanged();
    await screen.findByText("In merge queue · 1st");
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("a merge the panel did not start", () => {
  const merged = { ...unmerged, state: "merged", aheadOfMain: 0 };

  it("shows as merged when the queue finishes before the session is seen in it", async () => {
    let step: Record<string, unknown> = unmerged;
    const { showView } = await renderPanel(true, {
      session_merge_queue_list: [],
      agent_session_next_step: () => step,
      session_merge_queue_add: () => {
        step = merged;
        return null;
      },
    });
    fireEvent.click(await screen.findByRole("button", { name: "Add to merge queue" }));
    await waitFor(() => expect(calls("session_merge_queue_add")).toHaveLength(1));
    showView({ entries: [...ended.entries, gitActedNotice("merge", "session/s1", "main", "43c2359", null)] });
    expect(await screen.findByText("Merged into main")).toBeInTheDocument();
    expect(mergeButton()).toBeNull();
  });

  it("shows as merged when the window gains focus after a merge elsewhere", async () => {
    let step: Record<string, unknown> = unmerged;
    await renderPanel(true, { agent_session_next_step: () => step });
    await waitFor(() => expect(mergeButton()).toBeInTheDocument());
    step = merged;
    fireEvent.focus(window);
    expect(await screen.findByText("Merged into main")).toBeInTheDocument();
  });

  it("does not read git on focus while the bar is closed", async () => {
    await renderPanel(true);
    fireEvent.click(await screen.findByRole("button", { name: "Hide until the next reply" }));
    const before = calls("agent_session_next_step").length;
    fireEvent.focus(window);
    await act(async () => {});
    expect(calls("agent_session_next_step")).toHaveLength(before);
  });
});
