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
 * Why Commit, which asks the agent, is off: the status is still read,
 * there is nothing to commit, or the agent cannot take a message now. It
 * runs nothing in the folder itself, so trust and running git actions do
 * not turn it off. Null when it is on.
 *
 * @param status the checkout's status
 * @param canAsk the agent can take a message
 */
export function askCommitBlock(status: GitStatus | null, canAsk: boolean): string | null {
  if (status === null) return "Reading the repository";
  if (!hasChanges(status)) return "Nothing to commit";
  return canAsk ? null : "The agent cannot take a message right now";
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
 *
 * With `canAsk`, the preview's own reason leaves the button on: the merge
 * panel shows the reason, keeps its Merge button off, and offers to ask
 * the agent, which can clear the reason itself.
 */
export function mergeBlockText(
  preview: { total: number; current: string; blocked: string | null } | null,
  previewError: string | null,
  canAsk = false,
): string | null {
  if (previewError !== null) return previewError;
  if (preview === null) return "Reading what the merge would do";
  if (preview.total === 0) return `Nothing to merge into ${preview.current}`;
  return canAsk ? null : preview.blocked;
}

/** The session's push: its branch, and whether it should start tracking the remote branch. */
export function sessionPush(status: GitStatus): { branch: string | null; track: boolean } {
  return { branch: status.branch, track: status.upstream === null };
}

/** A git step the chat can show as a card with the session's own buttons. */
export type GitTask = "commit" | "merge" | "push";

/**
 * The words an `automatic-git` block may hold. The session instructions
 * name the same three (`WINDOW_GIT` in `agent_sessions/instructions.rs`).
 */
export const GIT_TASKS: readonly GitTask[] = ["commit", "merge", "push"];

/** The fence language an agent uses to ask for a git card. */
export const GIT_TASK_LANG = "automatic-git";

/**
 * The step an `automatic-git` block asks for, or null when `lang` is
 * another language or the block holds anything but one known word.
 */
export function gitTaskMarker(lang: string, code: string): GitTask | null {
  if (lang.trim().toLowerCase() !== GIT_TASK_LANG) return null;
  const word = code.trim().toLowerCase();
  return GIT_TASKS.find((task) => task === word) ?? null;
}

/** An opening or closing code fence: up to three spaces, then three or more backticks or tildes, then the info string. */
const FENCE = /^ {0,3}(`{3,}|~{3,})(.*)$/;

/**
 * `markdown` with only its first git card block kept. Every card holds
 * all of Commit, Merge and Push, so a second `automatic-git` block in the
 * same reply would only repeat the same buttons. Later blocks that hold a
 * known step word are removed, lines and all. Other fenced blocks, and
 * `automatic-git` blocks the card does not read, stay as written. An
 * unclosed fence runs to the end of the text, as in CommonMark.
 */
export function keepFirstGitTask(markdown: string): string {
  const lines = markdown.split("\n");
  const kept: string[] = [];
  let seenTask = false;
  let i = 0;
  while (i < lines.length) {
    const open = FENCE.exec(lines[i]);
    if (open === null) {
      kept.push(lines[i]);
      i += 1;
      continue;
    }
    const end = closingFence(lines, i + 1, open[1]);
    const block = lines.slice(i, end + 1);
    const lang = open[2].trim().split(/\s+/)[0] ?? "";
    const task = gitTaskMarker(lang, lines.slice(i + 1, end).join("\n"));
    if (task === null || !seenTask) kept.push(...block);
    if (task !== null) seenTask = true;
    i = end + 1;
  }
  return kept.join("\n");
}

/** The index of the line that closes a fence opened with `marker`, or `lines.length` when none does. */
function closingFence(lines: string[], from: number, marker: string): number {
  for (let j = from; j < lines.length; j += 1) {
    const close = FENCE.exec(lines[j]);
    if (close !== null && close[1][0] === marker[0] && close[1].length >= marker.length && close[2].trim() === "") return j;
  }
  return lines.length;
}

/** A `git push` command an agent wrote, with the remote and branch it names. */
export interface PushCommand {
  remote: string | null;
  branch: string | null;
}

/** Characters that make a command more than one plain push: chaining, quoting, expansion or redirection. */
const SHELL_SYNTAX = /[;&|<>`$(){}[\]'"\\*?~!#]/;

/** The only `git push` options the card's Push matches: it starts tracking on its own when there is no upstream. */
const TRACK_FLAGS = new Set(["-u", "--set-upstream"]);

/**
 * The push in `command`, when it is exactly `git push`, an optional `-u`
 * or `--set-upstream`, an optional remote, and an optional branch. Null
 * for anything else, such as force flags, tags, a refspec with `:`,
 * several commands, or shell syntax. The card only replaces a command it
 * can run exactly; the rest stay as Run blocks.
 */
export function parsePushCommand(command: string): PushCommand | null {
  const text = command.trim();
  if (text === "" || text.includes("\n") || SHELL_SYNTAX.test(text)) return null;
  const [git, verb, ...rest] = text.split(/[ \t]+/);
  if (git !== "git" || verb !== "push") return null;
  const positional = rest.filter((word) => !TRACK_FLAGS.has(word));
  if (positional.length > 2 || positional.some((word) => word.startsWith("-") || word.includes(":"))) return null;
  return { remote: positional[0] ?? null, branch: positional[1] ?? null };
}

/**
 * Whether the session's Push does what `push` asks: the branch is the
 * session's own (or `HEAD`), and the remote is the one Push would use.
 * A named remote must match that remote exactly, so an unknown push
 * remote never matches one.
 */
export function pushMatchesSession(push: PushCommand, status: GitStatus): boolean {
  if (status.branch === null) return false;
  if (push.branch !== null && push.branch !== "HEAD" && push.branch !== status.branch) return false;
  if (status.upstream !== null && !status.upstreamSameName) return false;
  return push.remote === null || push.remote === status.pushRemote;
}

/**
 * What the merge preview already knows, for the message that asks the
 * agent to merge instead: why Automatic refused the merge, or the files
 * git predicts will conflict. Null when there is neither.
 *
 * @param preview the "Merge to main" preview
 * @param folder the folder the main branch is checked out in
 */
export function mergeAskNote(preview: { current: string; conflicts: string[] | null; blocked: string | null }, folder: string): string | null {
  const notes: string[] = [];
  if (preview.blocked !== null) {
    notes.push(
      `Automatic could not merge it: ${preview.blocked} ` +
        `Do not discard or overwrite any uncommitted work in ${folder}. If you cannot merge without that, stop and tell me why.`,
    );
  }
  if (preview.conflicts !== null && preview.conflicts.length > 0) {
    notes.push(
      `Git predicts conflicts in ${preview.conflicts.join(", ")}. ` +
        `Resolve them so both sides' changes still work, and tell me how you resolved each one.`,
    );
  }
  return notes.length === 0 ? null : notes.join(" ");
}

/** `message` with `note` after it, when there is one. */
export function withNote(message: string, note: string | null): string {
  return note === null ? message : `${message} ${note}`;
}
