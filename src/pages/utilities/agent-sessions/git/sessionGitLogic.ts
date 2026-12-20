/**
 * Pure rules for direct git actions in an agent session: which files the
 * commit box lists and stages, and why each rail button is off.
 */

import type { GitStatus } from "../../../workspace/projects/git/gitTypes";
import { hasChanges, pushBlockText, UNTRUSTED_REASON } from "../../../workspace/projects/git/writeLogic";

/** One changed file in the session's commit box. */
export interface CommitFile {
  path: string;
  /** Every change to it is staged. */
  staged: boolean;
  /** It was already changed when the session started, and the session left it alone. */
  beforeSession: boolean;
}

/**
 * The changed files the session's commit box lists, sorted by path:
 * staged, not staged and new files, each once. A file with staged and
 * unstaged changes counts as not staged, so staging it takes the rest.
 * Conflicted files are left out: the Git area resolves them.
 *
 * @param status the checkout's status
 * @param beforeSession files that were already changed when the session started
 */
export function commitFiles(status: GitStatus, beforeSession: readonly string[]): CommitFile[] {
  const unstaged = new Set([...status.unstaged, ...status.untracked].map((e) => e.path));
  const all = new Set([...status.staged.map((e) => e.path), ...unstaged]);
  const before = new Set(beforeSession);
  return [...all].sort().map((path) => ({ path, staged: !unstaged.has(path), beforeSession: before.has(path) }));
}

/** The files "Stage this session's files" stages: not staged yet, and the session's own. */
export function sessionFilesToStage(files: readonly CommitFile[]): string[] {
  return files.filter((f) => !f.staged && !f.beforeSession).map((f) => f.path);
}

/** What the rail's git buttons know. */
export interface RailGitState {
  /** The folder is trusted for git actions. Null while it is read. */
  trusted: boolean | null;
  /** The git action running now, such as "Committing". Null when none is. */
  running: string | null;
  /** The checkout's status. Null while it is read or when it cannot be. */
  status: GitStatus | null;
}

/** Why each rail git button is off. Null for a button that is on. */
export interface RailGitBlocks {
  commit: string | null;
  merge: string | null;
  push: string | null;
}

/** Why every git button is off, before each button's own reason. */
function sharedBlock(state: RailGitState): string | null {
  if (state.status === null || state.trusted === null) return "Reading the repository";
  if (!state.trusted) return UNTRUSTED_REASON;
  if (state.running !== null) return `Wait for "${state.running}" to finish`;
  return null;
}

/**
 * Why the rail's Commit, Merge and Push buttons are off: the folder is not
 * trusted, a git action is running, there is nothing to commit, HEAD is
 * not on a branch, or Automatic will not push to the remote.
 */
export function railGitBlocks(state: RailGitState): RailGitBlocks {
  const shared = sharedBlock(state);
  const status = state.status;
  if (shared !== null || status === null) return { commit: shared, merge: shared, push: shared };
  const detached = status.branch === null ? "HEAD is not on a branch" : null;
  return {
    commit: hasChanges(status) ? null : "Nothing to commit",
    merge: detached,
    push: detached ?? pushBlockText(status.pushBlock),
  };
}

/** The session's push: its branch, and whether it should start tracking the remote branch. */
export function sessionPush(status: GitStatus): { branch: string | null; track: boolean } {
  return { branch: status.branch, track: status.upstream === null };
}
