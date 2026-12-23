/**
 * Direct git actions in an agent session: the Next Step bar's commit box
 * and merge preview, and the rail Git panel's buttons. With the Git plugin
 * off, both behave exactly as before.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../../../test/tauriMock";
import { refreshPlugins } from "../../../../plugins/usePlugin";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../../lib/agentSessions";
import { H1, H2, statusReply, trustReply } from "../../../workspace/projects/git/fixtures";
import SessionPanel from "../SessionPanel";
import { GitPanel } from "../rail/GitPanel";
import { DIRECTORY, PROJECT_KEY, railRoutes, renderInRail, SESSION_ID } from "../rail/railFixtures";
import { SessionGitProvider } from "./SessionGit";
import { SessionGitResult } from "./SessionGitPanels";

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

const uncommitted = {
  state: "uncommitted",
  folder: WORKTREE,
  inWorktree: true,
  branch: "session/s1",
  mainBranch: "main",
  uncommittedFiles: 2,
  beforeSessionFiles: ["notes.txt"],
  aheadOfMain: 0,
  sessionCommits: null,
  head: "50a2b9ea",
};

const unmerged = { ...uncommitted, state: "unmerged", uncommittedFiles: 0, beforeSessionFiles: [], aheadOfMain: 1 };

const sessionStatus = (over: Record<string, unknown> = {}) =>
  statusReply({ root: WORKTREE, branch: "session/s1", upstream: null, ahead: null, behind: null, upstreamSameName: false, ...over });

function mergePreview(over: Record<string, unknown> = {}) {
  return {
    folder: DIRECTORY,
    preview: {
      action: "merge",
      branch: "session/s1",
      branchHead: H2,
      current: "main",
      currentHead: H1,
      commits: [{ hash: H2, subject: "fix: scroll", author: "Sam", date: "2026-12-10T00:00:00Z" }],
      total: 1,
      replayed: 0,
      fastForward: true,
      conflicts: [],
      blocked: null,
      stranded: [],
      strandedTotal: 0,
      ...over,
    },
  };
}

function calls(command: string): InvokeArgs[] {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args as InvokeArgs);
}

/** The backend for a session in its own worktree, with the Git plugin `on` or off. */
async function backend(on: boolean, over: Record<string, InvokeRoute> = {}) {
  mockInvoke(
    railRoutes({
      list_app_plugins: [{ id: "git", enabled: on }],
      agent_session_models: [],
      agent_session_next_step: uncommitted,
      agent_session_worktree_git_activity: null,
      agent_session_changes: { available: false },
      agent_features_enabled: true,
      git_status: sessionStatus(),
      git_trust: trustReply({ trusted: true, folderTrusted: true }),
      git_remotes: [],
      git_session_merge_preview: mergePreview(),
      ...over,
    }),
  );
  await refreshPlugins();
}

function renderPanel(
  onSend: (text: string, files: string[]) => Promise<boolean> = () => Promise.resolve(true),
  onOpenGitArea?: () => void,
  view: SessionView = ended,
) {
  const noop = () => {};
  return render(
    <SessionPanel
      session={session}
      agents={[]}
      projectName="App"
      projectDirectory={DIRECTORY}
      onOpenProject={noop}
      onOpenGitArea={onOpenGitArea}
      view={view}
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
    />,
  );
}

/** Opens the bar's commit box from the Commit button's menu. */
async function openManualCommit(): Promise<HTMLElement> {
  fireEvent.click(await screen.findByRole("button", { name: "Other ways to commit" }));
  fireEvent.click(within(screen.getByRole("menu", { name: "Commit" })).getByRole("menuitem", { name: "Commit manually…" }));
  return screen.findByRole("region", { name: "Commit this session's changes" });
}

beforeEach(() => localStorage.clear());
afterEach(() => {
  // Unmount first, so no read starts after the backend mock is reset.
  cleanup();
  resetInvokeMock();
  localStorage.clear();
});

describe("Next Step bar with the Git plugin off", () => {
  it("sends Commit to the agent as before, and reads no git state", async () => {
    await backend(false);
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes"), []);
    expect(screen.queryByRole("region", { name: "Commit this session's changes" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Other ways to commit" }));
    expect(within(screen.getByRole("menu", { name: "Commit" })).getAllByRole("menuitem").map((i) => i.textContent)).toEqual([
      "Commit",
      "Commit and merge to main",
      "Commit and open PR",
    ]);
    for (const command of ["git_status", "git_trust", "git_session_merge_preview"]) expect(calls(command)).toEqual([]);
  });

  it("leaves the rail Git panel as it was", async () => {
    await backend(false, {
      agent_session_worktree_git_activity: {
        repo: { branch: "session/s1", uncommitted_files: 2, upstream: null, ahead: null, behind: null, has_commits: true },
        commits: [],
        truncated: false,
        history_days: 30,
        line_stats: true,
      },
    });
    const spies = renderInRail(
      <SessionGitProvider enabled={false} projectKey={PROJECT_KEY} sessionId={SESSION_ID} turnActive={false} openGitArea={() => {}} onChanged={() => {}}>
        <GitPanel />
      </SessionGitProvider>,
      { branch: "session/s1", folder: WORKTREE },
    );
    fireEvent.click(await screen.findByRole("button", { name: "Ask the agent to review these changes" }));
    expect(spies.insert).toHaveBeenCalledWith("Review the uncommitted changes in this worktree for correctness before we commit.");
    for (const name of ["Commit manually…", "Merge to main…", "Push", "Open the Git area →"]) {
      expect(screen.queryByRole("button", { name })).toBeNull();
    }
    for (const command of ["git_status", "git_trust"]) expect(calls(command)).toEqual([]);
  });
});

describe("Next Step bar with the Git plugin on", () => {
  it("sends Commit to the agent, with Commit manually… second in its menu", async () => {
    await backend(true);
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes in the worktree"), []);
    expect(screen.queryByRole("region", { name: "Commit this session's changes" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Other ways to commit" }));
    expect(within(screen.getByRole("menu", { name: "Commit" })).getAllByRole("menuitem").map((i) => i.textContent)).toEqual([
      "Commit",
      "Commit manually…",
      "Commit and merge to main",
      "Commit and open PR",
    ]);
    expect(calls("git_stage")).toEqual([]);
  });

  it("opens the commit box with the session's files staged and a message written, so Commit is one click", async () => {
    let staged = false;
    await backend(true, {
      git_status: () =>
        sessionStatus(
          staged
            ? { staged: [{ path: "src/lib.rs", origPath: null, kind: "modified" }, { path: "src/new.rs", origPath: null, kind: "added" }], unstaged: [] }
            : {},
        ),
      git_stage: () => {
        staged = true;
        return null;
      },
      git_commit: { hash: H2, subject: "fix: scroll" },
      git_ai_commit_message: "fix: scroll",
    });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    const box = await openManualCommit();
    expect(onSend).not.toHaveBeenCalled();
    expect(await within(box).findByText("notes.txt")).toBeInTheDocument();
    expect(within(box).getByText("from before")).toBeInTheDocument();

    // Staged on open, without the files from before the session.
    await waitFor(() => expect(calls("git_stage")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, paths: ["src/lib.rs"] }));
    expect(calls("git_stage")).toHaveLength(1);
    await waitFor(() => expect(within(box).getByRole("textbox", { name: "Commit message" })).toHaveValue("fix: scroll"));
    expect(calls("git_ai_commit_message")).toEqual([{ project: PROJECT_KEY, session: SESSION_ID }]);

    fireEvent.click(within(box).getByRole("button", { name: "Commit 2 files" }));
    await waitFor(() => expect(calls("git_commit")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, message: "fix: scroll", amend: false }));
    // The bar reads the step again after the commit.
    await waitFor(() => expect(calls("agent_session_next_step").length).toBeGreaterThan(1));
  });

  it("keeps a message the user typed while the AI was writing one", async () => {
    let reply: (text: string) => void = () => {};
    await backend(true, {
      git_status: sessionStatus({ staged: [{ path: "src/lib.rs", origPath: null, kind: "modified" }], unstaged: [], untracked: [] }),
      git_ai_commit_message: () => new Promise((resolve) => (reply = resolve)),
    });
    renderPanel();
    const box = await openManualCommit();
    await waitFor(() => expect(calls("git_ai_commit_message")).toHaveLength(1));
    const message = within(box).getByRole("textbox", { name: "Commit message" });
    fireEvent.change(message, { target: { value: "fix: my words" } });
    reply("fix: the AI's words");
    await waitFor(() => expect(within(box).getByRole("button", { name: "Write message with AI" })).toBeEnabled());
    expect(message).toHaveValue("fix: my words");
    // Asked once: a later status read does not write again.
    expect(calls("git_ai_commit_message")).toHaveLength(1);
  });

  it("writes no message while agent features are off", async () => {
    await backend(true, {
      agent_features_enabled: false,
      git_status: sessionStatus({ staged: [{ path: "src/lib.rs", origPath: null, kind: "modified" }], unstaged: [], untracked: [] }),
    });
    renderPanel();
    const box = await openManualCommit();
    expect(await within(box).findByRole("button", { name: "Commit 1 file" })).toBeInTheDocument();
    expect(within(box).getByRole("textbox", { name: "Commit message" })).toHaveValue("");
    expect(calls("git_ai_commit_message")).toEqual([]);
  });

  it("sends the old Commit message from Ask the agent instead", async () => {
    await backend(true);
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    const box = await openManualCommit();
    fireEvent.click(within(box).getByRole("button", { name: "Ask the agent instead" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes in the worktree"), []);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining('`"notes.txt"`'), []);
    expect(onSend).not.toHaveBeenCalledWith(expect.stringContaining("[object"), []);
    expect(screen.queryByRole("region", { name: "Commit this session's changes" })).toBeNull();
  });

  it("shows the trust notice for the session's folder and keeps the commit box read-only", async () => {
    await backend(true, { git_trust: trustReply({ folderTrusted: true }) });
    renderPanel();
    const box = await openManualCommit();
    expect(await within(box).findByRole("region", { name: "Folder trust" })).toHaveTextContent("This folder is not trusted, so this session's folder is read-only.");
    expect(within(box).getByRole("textbox", { name: "Commit message" })).toBeDisabled();
    expect(within(box).getByRole("checkbox", { name: "Stage src/lib.rs" })).toBeDisabled();
    expect(calls("git_stage")).toEqual([]);
  });

  it("shows the merge preview, then merges in the main checkout", async () => {
    await backend(true, {
      agent_session_next_step: unmerged,
      git_session_merge_preview: mergePreview(),
      git_session_merge: { kind: "done", operation: "merge", branch: "main", before: H1, after: H2, notUndoable: null },
      git_status: sessionStatus({ staged: [], unstaged: [], untracked: [] }),
    });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    const panel = await screen.findByRole("region", { name: "Merge to main" });
    expect(await within(panel).findByText(/1 commit from session\/s1 come into main/)).toBeInTheDocument();
    expect(within(panel).getByText(DIRECTORY)).toBeInTheDocument();
    expect(within(panel).getByRole("list", { name: "Commits that come in" })).toHaveTextContent("fix: scroll");
    expect(calls("git_session_merge_preview")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID });

    fireEvent.click(within(panel).getByRole("button", { name: "Merge into main" }));
    await waitFor(() =>
      expect(calls("git_session_merge")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, branchHead: H2, mainHead: H1 }),
    );
    expect(await screen.findByText("Merged into main.")).toBeInTheDocument();
  });

  it("scrolls the chat down to the merge preview it opens, after the user scrolled up", async () => {
    await backend(true, { agent_session_next_step: unmerged, git_session_merge_preview: mergePreview() });
    const scrollTo = vi.fn();
    const original = HTMLElement.prototype.scrollTo;
    HTMLElement.prototype.scrollTo = scrollTo;
    try {
      renderPanel();
      const merge = await screen.findByRole("button", { name: "Merge to main…" });
      // The user scrolls up to read earlier text.
      const conversation = merge.closest(".overflow-y-auto");
      if (!(conversation instanceof HTMLElement)) throw new Error("no conversation scroller");
      conversation.scrollTop = 100;
      fireEvent.wheel(conversation, { deltaY: -50 });
      expect(screen.getByRole("button", { name: "Jump to latest" })).toBeInTheDocument();
      scrollTo.mockClear();

      fireEvent.click(merge);
      expect(await screen.findByRole("region", { name: "Merge to main" })).toBeInTheDocument();
      expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ behavior: "smooth" }));
      expect(screen.queryByRole("button", { name: "Jump to latest" })).not.toBeInTheDocument();

      // Closing the preview is not a request to see anything.
      conversation.scrollTop = 100;
      fireEvent.wheel(conversation, { deltaY: -50 });
      scrollTo.mockClear();
      fireEvent.click(merge);
      expect(screen.queryByRole("region", { name: "Merge to main" })).not.toBeInTheDocument();
      expect(scrollTo).not.toHaveBeenCalled();
    } finally {
      HTMLElement.prototype.scrollTo = original;
    }
  });

  it("merges with the main checkout's trust while the session's own folder is not trusted", async () => {
    await backend(true, {
      agent_session_next_step: unmerged,
      git_trust: trustReply(),
      git_session_merge: { kind: "done", operation: "merge", branch: "main", before: H1, after: H2, notUndoable: null },
    });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    const panel = await screen.findByRole("region", { name: "Merge to main" });
    const merge = await within(panel).findByRole("button", { name: "Merge into main" });
    expect(within(panel).queryByRole("region", { name: "Folder trust" })).toBeNull();
    expect(merge).toBeEnabled();
    fireEvent.click(merge);
    await waitFor(() => expect(calls("git_session_merge")).toHaveLength(1));
  });

  it("refuses the merge with the reason and keeps Ask the agent instead", async () => {
    const reason = `${DIRECTORY} has changes that are not committed, so main cannot take the merge. Commit or stash them there first, or ask the agent instead.`;
    await backend(true, {
      agent_session_next_step: unmerged,
      git_session_merge_preview: mergePreview({ blocked: reason, conflicts: ["src/lib.rs"], fastForward: false }),
    });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    const panel = await screen.findByRole("region", { name: "Merge to main" });
    expect(await within(panel).findByRole("alert")).toHaveTextContent(reason);
    expect(within(panel).getByRole("list", { name: "Predicted conflicts" })).toHaveTextContent("src/lib.rs");
    expect(within(panel).getByRole("button", { name: "Merge into main" })).toBeDisabled();
    const ask = within(panel).getByRole("button", { name: "Ask the agent instead" });
    expect(ask.className, "a refused merge offers the agent as a full button").toContain("border");
    fireEvent.click(ask);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Merge session/s1 into main"), []);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining(`Automatic could not merge it: ${reason}`), []);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Git predicts conflicts in src/lib.rs."), []);
    expect(calls("git_session_merge")).toEqual([]);
  });

  it("keeps Ask the agent instead a small link, with the plain message, when the merge can run", async () => {
    await backend(true, { agent_session_next_step: unmerged, git_session_merge_preview: mergePreview() });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main…" }));
    const panel = await screen.findByRole("region", { name: "Merge to main" });
    await within(panel).findByText(/1 commit from session\/s1 come into main/);
    const ask = within(panel).getByRole("button", { name: "Ask the agent instead" });
    expect(ask.className).toContain("underline");
    fireEvent.click(ask);
    expect(onSend).toHaveBeenCalledWith(`Merge session/s1 into main and run the project's checks on main. Then delete the worktree ${WORKTREE} and the branch session/s1.`, []);
  });

  it("keeps sending messages for a worktree the agent made itself", async () => {
    await backend(true);
    const onSend = vi.fn(() => Promise.resolve(true));
    const noop = () => {};
    render(
      <SessionPanel
        session={{ ...session, folder: DIRECTORY, worktreeBranch: undefined }}
        agents={[]}
        projectName="App"
        projectDirectory={DIRECTORY}
        onOpenProject={noop}
        view={ended}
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
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes"), []);
  });
});

describe("rail Git panel with the Git plugin on", () => {
  const activity = {
    repo: { branch: "session/s1", uncommitted_files: 2, upstream: null, ahead: null, behind: null, has_commits: true },
    commits: [],
    truncated: false,
    history_days: 30,
    line_stats: true,
  };

  function renderRail(
    over: {
      onOpenGitArea?: () => void;
      onChanged?: () => void;
      beforeSession?: string[] | null;
      mainBranch?: string | null;
      askCommit?: (() => void) | null;
    } = {},
  ) {
    const onOpenGitArea = over.onOpenGitArea ?? vi.fn();
    renderInRail(
      <SessionGitProvider
        enabled
        projectKey={PROJECT_KEY}
        sessionId={SESSION_ID}
        turnActive={false}
        beforeSession={over.beforeSession ?? null}
        mainBranch={over.mainBranch === undefined ? "main" : over.mainBranch}
        openGitArea={onOpenGitArea}
        askCommit={over.askCommit ?? null}
        onChanged={over.onChanged ?? (() => {})}
      >
        <GitPanel />
        {/* Where the Next Step bar shows its results. */}
        <section aria-label="Bar results">
          <SessionGitResult origin="bar" />
        </section>
      </SessionGitProvider>,
      { branch: "session/s1", folder: WORKTREE },
    );
    return onOpenGitArea;
  }

  it("offers Commit, Commit manually, Merge into main, Push and Ask the agent to review", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_push: { kind: "pushed", remote: "origin", target: "session/s1", setUpstream: true } });
    const askCommit = vi.fn();
    renderRail({ askCommit });
    const ask = await screen.findByRole("button", { name: "Commit" });
    await waitFor(() => expect(ask).toBeEnabled());
    expect(ask.className).toContain("bg-brand");
    fireEvent.click(ask);
    expect(askCommit).toHaveBeenCalledTimes(1);
    expect(calls("git_stage")).toEqual([]);
    const commit = await screen.findByRole("button", { name: "Commit manually…" });
    await waitFor(() => expect(commit).toBeEnabled());
    await waitFor(() => expect(screen.getByRole("button", { name: "Merge to main…" })).toBeEnabled());
    expect(screen.getByRole("button", { name: "Ask the agent to review" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Push" }));
    await waitFor(() =>
      expect(calls("git_push")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, branch: "session/s1", remote: null, track: true, expected: null }),
    );
    // The result shows once, in the rail where the push started.
    expect(await screen.findAllByRole("status")).toHaveLength(1);
    expect(screen.getByRole("region", { name: "Bar results" })).toBeEmptyDOMElement();
    fireEvent.click(commit);
    expect(await screen.findByRole("region", { name: "Commit this session's changes" })).toBeInTheDocument();
  });

  it("turns Commit manually and Push off, with the reason, while the folder is not trusted", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_trust: trustReply() });
    renderRail({ askCommit: () => {} });
    expect(await screen.findByRole("region", { name: "Folder trust" })).toHaveTextContent("so this session's folder is read-only.");
    // Asking the agent runs nothing in the folder, so trust does not turn it off.
    expect(screen.getByRole("button", { name: "Commit" })).toBeEnabled();
    for (const name of ["Commit manually…", "Push"]) {
      const button = screen.getByRole("button", { name });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute("title", "Trust this folder to use git actions");
    }
    // Merge runs in main's folder, with that folder's own trust.
    await waitFor(() => expect(screen.getByRole("button", { name: "Merge to main…" })).toBeEnabled());
    expect(screen.getByRole("button", { name: "Ask the agent to review" })).toBeEnabled();
  });

  it("names the real main branch and keeps Merge on, with the panel saying there is nothing to merge", async () => {
    await backend(true, {
      agent_session_worktree_git_activity: activity,
      git_session_merge_preview: mergePreview({ current: "trunk", total: 0, commits: [] }),
    });
    renderRail({ mainBranch: "trunk" });
    // The label comes from the Next Step bar's read. The button never waits
    // on the preview, which is read only once the panel opens.
    const merge = await screen.findByRole("button", { name: "Merge to trunk…" });
    expect(merge).toBeEnabled();
    expect(calls("git_session_merge_preview")).toEqual([]);
    fireEvent.click(merge);
    const panel = await screen.findByRole("region", { name: "Merge to main" });
    const run = await within(panel).findByRole("button", { name: "Merge into trunk" });
    expect(run).toBeDisabled();
    expect(run).toHaveAttribute("title", "There is nothing to merge");
  });

  it("turns Merge off for a session on main itself without reading a preview", async () => {
    await backend(true, {
      agent_session_worktree_git_activity: activity,
      git_status: sessionStatus({ branch: "main" }),
    });
    renderRail();
    const merge = await screen.findByRole("button", { name: "Merge to main…" });
    await waitFor(() => expect(merge).toHaveAttribute("title", "This session works on main itself, so there is nothing to merge."));
    expect(merge).toBeDisabled();
    expect(calls("git_session_merge_preview")).toEqual([]);
  });

  it("reads the merge preview only when the merge panel opens while main is not known", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity });
    renderRail({ mainBranch: null });
    const merge = await screen.findByRole("button", { name: "Merge to main…" });
    await waitFor(() => expect(merge).toBeEnabled());
    expect(calls("git_session_merge_preview")).toEqual([]);
    fireEvent.click(merge);
    expect(await screen.findByRole("region", { name: "Merge to main" })).toBeInTheDocument();
    await waitFor(() => expect(calls("git_session_merge_preview").length).toBeGreaterThan(0));
  });

  it("says there is nothing to commit, and refuses a push to a local-folder remote", async () => {
    await backend(true, {
      agent_session_worktree_git_activity: activity,
      git_status: sessionStatus({ staged: [], unstaged: [], untracked: [], pushBlock: { kind: "localFolder" } }),
    });
    renderRail({ askCommit: () => {} });
    for (const name of ["Commit", "Commit manually…"]) {
      const commit = await screen.findByRole("button", { name });
      await waitFor(() => expect(commit).toHaveAttribute("title", "Nothing to commit"));
      expect(commit).toBeDisabled();
    }
    const push = screen.getByRole("button", { name: "Push" });
    expect(push).toBeDisabled();
    expect(push).toHaveAttribute("title", "This remote is a folder on this computer. Push to it from the Terminal.");
    // Neither reason reaches Merge, which has its own.
    await waitFor(() => expect(screen.getByRole("button", { name: "Merge to main…" })).toBeEnabled());
  });

  it("marks files from before the session and does not stage them", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_stage: null });
    renderRail({ beforeSession: ["notes.txt"] });
    const commit = await screen.findByRole("button", { name: "Commit manually…" });
    await waitFor(() => expect(commit).toBeEnabled());
    fireEvent.click(commit);
    const box = await screen.findByRole("region", { name: "Commit this session's changes" });
    expect(await within(box).findByText("from before")).toBeInTheDocument();
    await waitFor(() => expect(calls("git_stage")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, paths: ["src/lib.rs"] }));
  });

  it("stages every file when it does not know which are from before the session", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_stage: null });
    renderRail({ beforeSession: null });
    const commit = await screen.findByRole("button", { name: "Commit manually…" });
    await waitFor(() => expect(commit).toBeEnabled());
    fireEvent.click(commit);
    const box = await screen.findByRole("region", { name: "Commit this session's changes" });
    expect(await within(box).findByRole("button", { name: "Stage all (2)" })).toBeInTheDocument();
    await waitFor(() => expect(calls("git_stage")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, paths: ["notes.txt", "src/lib.rs"] }));
  });

  it("reads the remotes of the session's folder when a push asks which remote", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_push: { kind: "chooseRemote", remotes: ["a", "b"] } });
    renderRail();
    const push = await screen.findByRole("button", { name: "Push" });
    await waitFor(() => expect(push).toBeEnabled());
    fireEvent.click(push);
    expect(await screen.findByRole("alertdialog", { name: "Choose a remote" })).toBeInTheDocument();
    await waitFor(() => expect(calls("git_remotes")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID }));
  });

  it("reads the session's git state, the rail and the next step again after an action", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_push: { kind: "pushed", remote: "origin", target: "session/s1", setUpstream: true } });
    const onChanged = vi.fn();
    renderRail({ onChanged });
    const push = await screen.findByRole("button", { name: "Push" });
    await waitFor(() => expect(push).toBeEnabled());
    const before = { status: calls("git_status").length, rail: calls("agent_session_worktree_git_activity").length };
    fireEvent.click(push);
    await waitFor(() => expect(onChanged).toHaveBeenCalled());
    await waitFor(() => expect(calls("git_status").length).toBeGreaterThan(before.status));
    await waitFor(() => expect(calls("agent_session_worktree_git_activity").length).toBeGreaterThan(before.rail));
  });

  it("turns the git buttons off while a git action runs", async () => {
    let finish: (value: unknown) => void = () => {};
    await backend(true, {
      agent_session_worktree_git_activity: activity,
      git_push: () => new Promise((resolve) => (finish = resolve)),
    });
    renderRail();
    const push = await screen.findByRole("button", { name: "Push" });
    await waitFor(() => expect(push).toBeEnabled());
    fireEvent.click(push);
    await waitFor(() => expect(screen.getByRole("button", { name: "Commit manually…" })).toBeDisabled());
    expect(screen.getByRole("button", { name: "Commit manually…" })).toHaveAttribute("title", 'Wait for "Pushing session/s1" to finish');
    expect(screen.getByRole("button", { name: "Merge to main…" })).toBeDisabled();
    finish({ kind: "pushed", remote: "origin", target: "session/s1", setUpstream: true });
    await waitFor(() => expect(screen.getByRole("button", { name: "Commit manually…" })).toBeEnabled());
  });

  it("opens the project's Git area", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity });
    const open = renderRail();
    fireEvent.click(await screen.findByRole("button", { name: "Open the Git area →" }));
    expect(open).toHaveBeenCalled();
  });
});

/** A finished session whose last reply is `text`. */
function replying(text: string): SessionView {
  return { ...EMPTY_SESSION, entries: [{ kind: "user", text: "Ship it", attachments: [] }, { kind: "assistant", text }] };
}

/** A finished session with two replies, `first` and then `last`. */
function twoReplies(first: string, last: string): SessionView {
  return {
    ...EMPTY_SESSION,
    entries: [
      { kind: "user", text: "Fix it", attachments: [] },
      { kind: "assistant", text: first },
      { kind: "user", text: "Now ship it", attachments: [] },
      { kind: "assistant", text: last },
    ],
  };
}

/** Closes the Next Step bar, so the newest reply's git card gets its buttons. */
async function hideBar() {
  fireEvent.click(await screen.findByRole("button", { name: "Hide until the next reply" }));
}

describe("git cards in the chat", () => {
  it("shows an automatic-git block as the session's buttons, with the step first, and pushes from the card", async () => {
    await backend(true, { git_push: { kind: "pushed", remote: "origin", target: "session/s1", setUpstream: true } });
    renderPanel(undefined, undefined, replying("Push the branch when ready.\n\n```automatic-git\npush\n```"));
    await hideBar();
    const card = await screen.findByRole("group", { name: "Git: Push this branch" });
    const push = await within(card).findByRole("button", { name: "Push" });
    await waitFor(() => expect(push).toBeEnabled());
    expect(push.className).toContain("bg-brand");
    expect(within(card).getByRole("button", { name: "Commit" }).className).not.toContain("bg-brand");
    expect(card.textContent).not.toContain("automatic-git");
    expect(calls("git_session_merge_preview").length, "only the rail reads the merge preview ahead").toBeLessThanOrEqual(1);
    fireEvent.click(push);
    await waitFor(() =>
      expect(calls("git_push")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, branch: "session/s1", remote: null, track: true, expected: null }),
    );
  });

  it("asks the agent to commit from a commit card", async () => {
    await backend(true);
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend, undefined, replying("Ready to commit.\n\n```automatic-git\ncommit\n```"));
    await hideBar();
    const card = await screen.findByRole("group", { name: "Git: Commit the session's changes" });
    const commit = within(card).getByRole("button", { name: "Commit" });
    expect(commit.className).toContain("bg-brand");
    await waitFor(() => expect(commit).toBeEnabled());
    fireEvent.click(commit);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes in the worktree"), []);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining('`"notes.txt"`'), []);
    expect(within(card).queryByRole("region", { name: "Commit this session's changes" })).toBeNull();
  });

  it("offers Ask the agent instead on a merge card whose merge is refused, with the reason and the conflicts", async () => {
    const reason = `${DIRECTORY} has changes that are not committed, so main cannot take the merge.`;
    await backend(true, {
      agent_session_next_step: unmerged,
      git_status: sessionStatus({ staged: [], unstaged: [], untracked: [] }),
      git_session_merge_preview: mergePreview({ blocked: reason, conflicts: ["src/a.ts", "src/b.ts"], fastForward: false }),
    });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend, undefined, replying("Merge it.\n\n```automatic-git\nmerge\n```"));
    await hideBar();
    const card = await screen.findByRole("group", { name: "Git: Merge this branch into the main branch" });
    // On once the preview and the last next step are read, though the merge itself is refused.
    const open = await within(card).findByRole("button", { name: "Merge to main…" });
    await waitFor(() => expect(open).toBeEnabled());
    fireEvent.click(open);
    const panel = await within(card).findByRole("region", { name: "Merge to main" });
    expect(await within(panel).findByRole("alert")).toHaveTextContent(reason);
    fireEvent.click(within(panel).getByRole("button", { name: "Ask the agent instead" }));
    await waitFor(() => expect(onSend).toHaveBeenCalledTimes(1));
    const message = (onSend.mock.calls[0] as unknown as [string])[0];
    expect(message).toContain("Merge session/s1 into main and run the project's checks on main.");
    expect(message).toContain(`Automatic could not merge it: ${reason}`);
    expect(message).toContain("Git predicts conflicts in src/a.ts, src/b.ts.");
    expect(within(card).queryByRole("region", { name: "Merge to main" })).toBeNull();
    expect(calls("git_session_merge")).toEqual([]);
  });

  it("offers Ask the agent instead in a card's commit box", async () => {
    await backend(true);
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend, undefined, replying("Ready to commit.\n\n```automatic-git\ncommit\n```"));
    await hideBar();
    const card = await screen.findByRole("group", { name: "Git: Commit the session's changes" });
    const manual = within(card).getByRole("button", { name: "Commit manually…" });
    await waitFor(() => expect(manual).toBeEnabled());
    fireEvent.click(manual);
    const box = await within(card).findByRole("region", { name: "Commit this session's changes" });
    fireEvent.click(within(box).getByRole("button", { name: "Ask the agent instead" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes in the worktree"), []);
    expect(within(card).queryByRole("region", { name: "Commit this session's changes" })).toBeNull();
  });

  it("shows the step as a line of text while the Git plugin is off", async () => {
    await backend(false);
    renderPanel(undefined, undefined, replying("Next:\n\n```automatic-git\ncommit\n```"));
    expect(await screen.findByText("Git step: commit the session's changes.")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Git:/ })).toBeNull();
    expect(screen.queryByText("automatic-git")).toBeNull();
  });

  it("turns a bash push of the session's branch into a Push card that shows the command", async () => {
    await backend(true);
    renderPanel(undefined, undefined, replying("Then push:\n\n```bash\ngit push -u origin session/s1\n```"));
    await hideBar();
    const card = await screen.findByRole("group", { name: "Git: Push this branch" });
    expect(card.textContent).toContain("git push -u origin session/s1");
    expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
  });

  it("keeps a code block for a force push, another branch, or with the Git plugin off", async () => {
    await backend(true);
    const { unmount } = renderPanel(undefined, undefined, replying("```bash\ngit push --force origin session/s1\n```\n\n```bash\ngit push origin main\n```"));
    expect(await screen.findAllByRole("button", { name: "Copy" })).toHaveLength(2);
    expect(screen.queryByRole("group", { name: /^Git:/ })).toBeNull();
    unmount();
    resetInvokeMock();
    await backend(false);
    renderPanel(undefined, undefined, replying("```bash\ngit push origin session/s1\n```"));
    expect(await screen.findByRole("button", { name: "Copy" })).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Git:/ })).toBeNull();
  });
  it("shows the newest card as a line of text while the Next Step bar shows, and as buttons once the bar is closed", async () => {
    await backend(true);
    renderPanel(undefined, undefined, replying("Ready to commit.\n\n```automatic-git\ncommit\n```"));
    expect(await screen.findByText("Git step: commit the session's changes.")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Git:/ })).toBeNull();
    await hideBar();
    expect(await screen.findByRole("group", { name: "Git: Commit the session's changes" })).toBeInTheDocument();
    expect(screen.queryByText("Git step: commit the session's changes.")).toBeNull();
  });

  it("shows a card in an earlier reply as a line of text, and keeps the newest reply's card", async () => {
    await backend(true);
    renderPanel(undefined, undefined, twoReplies("Ready to commit.\n\n```automatic-git\ncommit\n```", "Merge it.\n\n```automatic-git\nmerge\n```"));
    await hideBar();
    expect(await screen.findByRole("group", { name: "Git: Merge this branch into the main branch" })).toBeInTheDocument();
    expect(screen.getByText("Git step: commit the session's changes.")).toBeInTheDocument();
    expect(screen.getAllByRole("group", { name: /^Git:/ })).toHaveLength(1);
  });

  it("shows the newest card as a line of text once a notice says the step is done", async () => {
    await backend(true);
    const session = replying("Merge it.\n\n```automatic-git\nmerge\n```");
    session.entries.push({
      kind: "notice",
      topic: "git",
      text: "Merged session/s1 into main.",
      git: { action: "merge", branch: "session/s1", into: "main", hash: "acdac51", note: null },
    });
    renderPanel(undefined, undefined, session);
    await hideBar();
    expect(await screen.findByText("Git step: merge this branch into the main branch.")).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Git:/ })).toBeNull();
  });

  it("keeps a code block for a push of the session's branch in an earlier reply", async () => {
    await backend(true);
    renderPanel(undefined, undefined, twoReplies("Then push:\n\n```bash\ngit push -u origin session/s1\n```", "Done."));
    await hideBar();
    expect(await screen.findByRole("button", { name: "Copy" })).toBeInTheDocument();
    expect(screen.queryByRole("group", { name: /^Git:/ })).toBeNull();
  });
});
