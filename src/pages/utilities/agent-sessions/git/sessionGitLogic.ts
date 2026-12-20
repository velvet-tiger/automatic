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
  /**
   * Why "Merge to main" cannot run, from its preview: nothing to merge,
   * the main checkout's own trust or changes, or a refusal. Null when it can.
   */
  mergeBlock: string | null;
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

/** Why the buttons that act in the session's folder are off, before each button's own reason. */
function folderBlock(state: RailGitState): string | null {
  if (state.status === null || state.trusted === null) return "Reading the repository";
  if (!state.trusted) return UNTRUSTED_REASON;
  return runningBlock(state);
}

function runningBlock(state: RailGitState): string | null {
  return state.running === null ? null : `Wait for "${state.running}" to finish`;
}

/**
 * Why the rail's Commit, Merge and Push buttons are off. Commit and Push
 * act in the session's folder: off while it is not trusted, while a git
 * action runs, with nothing to commit, on a detached HEAD, or for a remote
 * Automatic will not push to. Merge runs in the folder main is checked out
 * in, with that folder's trust, so only a running action or its preview's
 * reason turns it off.
 */
export function railGitBlocks(state: RailGitState): RailGitBlocks {
  const merge = runningBlock(state) ?? state.mergeBlock;
  const shared = folderBlock(state);
  const status = state.status;
  if (shared !== null || status === null) return { commit: shared, merge, push: shared };
  const detached = status.branch === null ? "HEAD is not on a branch" : null;
  return {
    commit: hasChanges(status) ? null : "Nothing to commit",
    merge,
    push: detached ?? pushBlockText(status.pushBlock),
  };
}

/**
 * Whether the rail reads the "Merge to main" preview before the user asks:
 * only once the session's branch and the main branch are both known and
 * differ. Otherwise the merge panel reads it when it opens.
 */
export function mergePreviewWanted(branch: string | null, main: string | null): boolean {
  return branch !== null && main !== null && branch !== main;
}

/** Why "Merge to main" cannot run before any preview: the session works on main itself. Null when that is not known. */
export function onMainBlock(branch: string | null, main: string | null): string | null {
  return branch !== null && branch === main ? `This session works on ${main} itself, so there is nothing to merge.` : null;
}

/**
 * Why "Merge to main" cannot run, read from its preview: `previewError`
 * when it could not be read (such as a session on main itself), nothing
 * to merge, or the preview's own reason. Null when it can run.
 */
export function mergeBlockText(preview: { total: number; current: string; blocked: string | null } | null, previewError: string | null): string | null {
  if (previewError !== null) return previewError;
  if (preview === null) return "Reading what the merge would do";
  if (preview.total === 0) return `Nothing to merge into ${preview.current}`;
  return preview.blocked;
}

/** The session's push: its branch, and whether it should start tracking the remote branch. */
export function sessionPush(status: GitStatus): { branch: string | null; track: boolean } {
  return { branch: status.branch, track: status.upstream === null };
}
