/**
 * Direct git actions in an agent session: the Next Step bar's commit box
 * and merge preview, and the rail Git panel's buttons. With the Git plugin
 * off, both behave exactly as before.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../../../test/tauriMock";
import { refreshPlugins } from "../../../../plugins/usePlugin";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../../lib/agentSessions";
import { H1, H2, statusReply, trustReply } from "../../../workspace/projects/git/fixtures";
import SessionPanel from "../SessionPanel";
import { GitPanel } from "../rail/GitPanel";
import { DIRECTORY, PROJECT_KEY, railRoutes, renderInRail, SESSION_ID } from "../rail/railFixtures";
import { SessionGitProvider } from "./SessionGit";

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
      ...over,
    }),
  );
  await refreshPlugins();
}

function renderPanel(onSend: (text: string, files: string[]) => Promise<boolean> = () => Promise.resolve(true), onOpenGitArea?: () => void) {
  const noop = () => {};
  return render(
    <SessionPanel
      session={session}
      agents={[]}
      projectName="App"
      projectDirectory={DIRECTORY}
      onOpenProject={noop}
      onOpenGitArea={onOpenGitArea}
      view={ended}
      loading={false}
      error={null}
      onSend={onSend}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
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

beforeEach(() => localStorage.clear());
afterEach(() => {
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
    for (const name of ["Commit…", "Merge into main…", "Push", "Open the Git area →"]) {
      expect(screen.queryByRole("button", { name })).toBeNull();
    }
    for (const command of ["git_status", "git_trust"]) expect(calls(command)).toEqual([]);
  });
});

describe("Next Step bar with the Git plugin on", () => {
  it("opens the commit box, stages the session's files and commits in the session's checkout", async () => {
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
    });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    expect(onSend).not.toHaveBeenCalled();
    const box = await screen.findByRole("region", { name: "Commit this session's changes" });
    expect(await within(box).findByText("notes.txt")).toBeInTheDocument();
    expect(within(box).getByText("from before")).toBeInTheDocument();

    fireEvent.click(within(box).getByRole("button", { name: "Stage this session's files (1)" }));
    await waitFor(() => expect(calls("git_stage")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, paths: ["src/lib.rs"] }));
    await waitFor(() => expect(within(box).getByRole("button", { name: "Commit 2 files" })).toBeInTheDocument());

    fireEvent.change(within(box).getByRole("textbox", { name: "Commit message" }), { target: { value: "fix: scroll" } });
    fireEvent.click(within(box).getByRole("button", { name: "Commit 2 files" }));
    await waitFor(() => expect(calls("git_commit")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, message: "fix: scroll", amend: false }));
    // The bar reads the step again after the commit.
    await waitFor(() => expect(calls("agent_session_next_step").length).toBeGreaterThan(1));
  });

  it("writes the message with AI from the session's staged changes", async () => {
    await backend(true, { git_ai_commit_message: "fix: keep the scroll position" });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    const box = await screen.findByRole("region", { name: "Commit this session's changes" });
    fireEvent.click(await within(box).findByRole("button", { name: "Write message with AI" }));
    await waitFor(() => expect(within(box).getByRole("textbox", { name: "Commit message" })).toHaveValue("fix: keep the scroll position"));
    expect(calls("git_ai_commit_message")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID });
  });

  it("sends the old Commit message from Ask the agent instead", async () => {
    await backend(true);
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    const box = await screen.findByRole("region", { name: "Commit this session's changes" });
    fireEvent.click(within(box).getByRole("button", { name: "Ask the agent instead" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Commit this session's changes in the worktree"), []);
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining('`"notes.txt"`'), []);
    expect(screen.queryByRole("region", { name: "Commit this session's changes" })).toBeNull();
  });

  it("shows the trust notice for the session's folder and keeps the commit box read-only", async () => {
    await backend(true, { git_trust: trustReply({ folderTrusted: true }) });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Commit" }));
    const box = await screen.findByRole("region", { name: "Commit this session's changes" });
    expect(await within(box).findByRole("region", { name: "Folder trust" })).toHaveTextContent("This folder is not trusted, so this session's checkout is read-only.");
    expect(within(box).getByRole("textbox", { name: "Commit message" })).toBeDisabled();
    expect(within(box).getByRole("checkbox", { name: "Stage src/lib.rs" })).toBeDisabled();
  });

  it("shows the merge preview, then merges in the main checkout", async () => {
    await backend(true, {
      agent_session_next_step: unmerged,
      git_session_merge_preview: mergePreview(),
      git_session_merge: { kind: "done", operation: "merge", branch: "main", before: H1, after: H2, notUndoable: null },
      git_status: sessionStatus({ staged: [], unstaged: [], untracked: [] }),
    });
    renderPanel();
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main" }));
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

  it("refuses the merge with the reason and keeps Ask the agent instead", async () => {
    const reason = `${DIRECTORY} has changes that are not committed, so main cannot take the merge. Commit or stash them there first, or ask the agent instead.`;
    await backend(true, {
      agent_session_next_step: unmerged,
      git_session_merge_preview: mergePreview({ blocked: reason, conflicts: ["src/lib.rs"], fastForward: false }),
    });
    const onSend = vi.fn(() => Promise.resolve(true));
    renderPanel(onSend);
    fireEvent.click(await screen.findByRole("button", { name: "Merge to main" }));
    const panel = await screen.findByRole("region", { name: "Merge to main" });
    expect(await within(panel).findByRole("alert")).toHaveTextContent(reason);
    expect(within(panel).getByRole("list", { name: "Predicted conflicts" })).toHaveTextContent("src/lib.rs");
    expect(within(panel).getByRole("button", { name: "Merge into main" })).toBeDisabled();
    fireEvent.click(within(panel).getByRole("button", { name: "Ask the agent instead" }));
    expect(onSend).toHaveBeenCalledWith(expect.stringContaining("Merge session/s1 into main"), []);
    expect(calls("git_session_merge")).toEqual([]);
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
        onSend={onSend}
        onCancel={noop}
        onCompact={noop}
        onAnswer={noop}
        onAnswerQuestion={noop}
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

  function renderRail(onOpenGitArea = vi.fn()) {
    renderInRail(
      <SessionGitProvider enabled projectKey={PROJECT_KEY} sessionId={SESSION_ID} turnActive={false} openGitArea={onOpenGitArea} onChanged={() => {}}>
        <GitPanel />
      </SessionGitProvider>,
      { branch: "session/s1", folder: WORKTREE },
    );
    return onOpenGitArea;
  }

  it("offers Commit, Merge into main, Push and Ask the agent to review", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_push: { kind: "pushed", remote: "origin", target: "session/s1", setUpstream: true } });
    renderRail();
    const commit = await screen.findByRole("button", { name: "Commit…" });
    await waitFor(() => expect(commit).toBeEnabled());
    expect(screen.getByRole("button", { name: "Merge into main…" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Ask the agent to review" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "Push" }));
    await waitFor(() =>
      expect(calls("git_push")[0]).toEqual({ project: PROJECT_KEY, session: SESSION_ID, branch: "session/s1", remote: null, track: true, expected: null }),
    );
    fireEvent.click(commit);
    expect(await screen.findByRole("region", { name: "Commit this session's changes" })).toBeInTheDocument();
  });

  it("turns the git buttons off, with the reason, while the folder is not trusted", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity, git_trust: trustReply() });
    renderRail();
    expect(await screen.findByRole("region", { name: "Folder trust" })).toBeInTheDocument();
    for (const name of ["Commit…", "Merge into main…", "Push"]) {
      const button = screen.getByRole("button", { name });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute("title", "Trust this folder to use git actions");
    }
    expect(screen.getByRole("button", { name: "Ask the agent to review" })).toBeEnabled();
  });

  it("says there is nothing to commit, and refuses a push to a local-folder remote", async () => {
    await backend(true, {
      agent_session_worktree_git_activity: activity,
      git_status: sessionStatus({ staged: [], unstaged: [], untracked: [], pushBlock: { kind: "localFolder" } }),
    });
    renderRail();
    const commit = await screen.findByRole("button", { name: "Commit…" });
    await waitFor(() => expect(commit).toHaveAttribute("title", "Nothing to commit"));
    expect(commit).toBeDisabled();
    const push = screen.getByRole("button", { name: "Push" });
    expect(push).toBeDisabled();
    expect(push).toHaveAttribute("title", "This remote is a folder on this computer. Push to it from the Terminal.");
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
    await waitFor(() => expect(screen.getByRole("button", { name: "Commit…" })).toBeDisabled());
    expect(screen.getByRole("button", { name: "Commit…" })).toHaveAttribute("title", 'Wait for "Pushing session/s1" to finish');
    finish({ kind: "pushed", remote: "origin", target: "session/s1", setUpstream: true });
    await waitFor(() => expect(screen.getByRole("button", { name: "Commit…" })).toBeEnabled());
  });

  it("opens the project's Git area", async () => {
    await backend(true, { agent_session_worktree_git_activity: activity });
    const open = renderRail();
    fireEvent.click(await screen.findByRole("button", { name: "Open the Git area →" }));
    expect(open).toHaveBeenCalled();
  });
});
