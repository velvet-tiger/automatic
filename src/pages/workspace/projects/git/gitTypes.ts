/**
 * The Git area's data, as the `git_*` commands report it. Each parser
 * checks a reply and throws with what was wrong, so the views only see
 * well-formed values.
 */

import { parseDiffBody, type DiffBody } from "../../../utilities/agent-sessions/changes/changes";
import type { FolderTrust, RepoSetting, SettingKind } from "../../../../lib/agentSessions";

export type EntryKind = "added" | "modified" | "deleted" | "renamed" | "copied" | "typeChanged" | "untracked" | "conflicted";
export type Operation = "merge" | "rebase" | "cherryPick" | "revert";
export type RefKind = "head" | "branch" | "remote" | "tag" | "other";

export interface StatusEntry {
  /** From the top of the repository. */
  path: string;
  /** The path before a rename or copy. */
  origPath: string | null;
  kind: EntryKind;
}

export interface GitStatus {
  root: string;
  /** Null on a detached HEAD. */
  branch: string | null;
  /** Null before the first commit. */
  head: string | null;
  upstream: string | null;
  upstreamGone: boolean;
  ahead: number | null;
  behind: number | null;
  staged: StatusEntry[];
  unstaged: StatusEntry[];
  untracked: StatusEntry[];
  conflicted: StatusEntry[];
  truncated: boolean;
  operation: Operation | null;
  /** Seconds since 1970. Null when this checkout never fetched. */
  lastFetchSecs: number | null;
  /** The upstream is a branch of the same name, so a push goes there. */
  upstreamSameName: boolean;
  /** The remote the header's Push would use, when there is one. */
  pushRemote: string | null;
  /** Why Automatic will not push to that remote. Null when it may. */
  pushBlock: PushBlock | null;
}

/**
 * Why Automatic will not push to a remote: it is a folder on this
 * computer, or Automatic could not check where a push would go.
 */
export type PushBlock = { kind: "localFolder" } | { kind: "unknown"; reason: string };

export interface LocalBranch {
  name: string;
  fullRef: string;
  head: string;
  date: string;
  upstream: string | null;
  upstreamGone: boolean;
  ahead: number | null;
  behind: number | null;
  current: boolean;
  merged: boolean;
  /** The worktree it is checked out in, when that is not this folder. */
  worktree: string | null;
  sessionWorktree: boolean;
}

export interface RemoteBranch {
  name: string;
  fullRef: string;
  remote: string;
  head: string;
  date: string;
}

export interface Branches {
  local: LocalBranch[];
  remote: RemoteBranch[];
  current: string | null;
  mainBranch: string | null;
  /** Why no branch names the worktree it is checked out in, as on a git too old to list them safely. Null when they do. */
  worktreesUnavailable: string | null;
}

export interface RemoteInfo {
  name: string;
  fetchUrl: string | null;
  pushUrl: string | null;
  github: { owner: string; name: string } | null;
  /** Why Automatic will not push to it. Null when it may. */
  pushBlock: PushBlock | null;
}

export interface RefLabel {
  kind: RefKind;
  name: string;
  fullRef: string;
  head: boolean;
}

export interface LogCommit {
  hash: string;
  parents: string[];
  author: string;
  timestamp: string;
  subject: string;
  refs: RefLabel[];
}

export interface LogPage {
  commits: LogCommit[];
  hasMore: boolean;
  capped: boolean;
}

export interface CommitFile {
  path: string;
  kind: EntryKind;
}

export interface CommitDetail {
  hash: string;
  parents: string[];
  author: string;
  authorEmail: string;
  authorDate: string;
  committer: string;
  commitDate: string;
  message: string;
  files: CommitFile[];
  filesTruncated: boolean;
}

export interface GitFileDiff {
  path: string;
  body: DiffBody;
}

export interface StashEntry {
  hash: string;
  message: string;
  branch: string | null;
  timestamp: string;
  files: number;
}

export interface TagInfo {
  name: string;
  annotated: boolean;
  target: string;
  date: string;
  subject: string;
}

/** A repository-scope git setting or hook file that git actions would run. */
export interface GitTrustItem {
  kind: "setting" | "hook";
  /** The setting, such as `core.sshcommand`, or the hook's file name. */
  name: string;
  /** The setting's value, or the hook file's path. */
  detail: string;
  /** The submodule's path when the setting or hook is a submodule's. */
  submodule: string | null;
  /** Known to run a program, read other files or send traffic elsewhere. Shown first. */
  risky: boolean;
}

/** A remote whose address is a folder on this computer. */
export interface LocalRemote {
  name: string;
  path: string;
}

export interface GitTrustScan {
  items: GitTrustItem[];
  hooksTruncated: boolean;
  /** Why git actions can never run here, such as a hook too large to check. */
  untrustable: string | null;
  hooksPath: string;
  /** Submodule git folders the scan read. */
  submodules: number;
  /** Remotes that are folders on this computer. */
  localRemotes: LocalRemote[];
  /** Sent back unchanged to trust the folder. */
  fingerprint: string;
}

/** Whether git actions may run in the folder, as `git_trust` reports it. */
export interface GitTrustState {
  trusted: boolean;
  /** Trusted once, but its git settings or hooks changed since. */
  changed: boolean;
  /** Trusted once, but Automatic changed how it checks git settings since then. */
  checkChanged: boolean;
  folder: FolderTrust;
  git: GitTrustScan;
}

/** What "Change the last commit" would change. */
export interface AmendInfo {
  message: string;
  /** A remote branch already has the last commit. */
  onRemote: boolean;
  /** The first few remote branches that have it. */
  remotes: string[];
}

/** What a plain branch delete did. */
export type DeleteOutcome = "deleted" | "notMerged";

/** How a pull brings in commits when both sides have some. Fast-forward is the default. */
export type PullMode = "fastForward" | "merge" | "rebase";

/** What a pull did. */
export type PullOutcome =
  | { kind: "updated"; from: string; to: string; commits: number }
  | { kind: "upToDate" }
  | { kind: "diverged"; upstream: string; ahead: number; behind: number }
  | { kind: "merged"; from: string; to: string }
  | { kind: "rebased"; from: string; to: string }
  | { kind: "stopped"; operation: Operation; conflicts: string[] }
  /** A rebase would rewrite commits these other local branches point at. Nothing changed; pull again with `strandOk` to go ahead. */
  | { kind: "wouldStrand"; branches: string[]; total: number };

/** A commit an operation names, with a branch at it when there is one. */
export interface CommitName {
  hash: string;
  branch: string | null;
  subject: string;
}

/** A file left in conflict, and which sides have a version of it. A side without one deleted it. */
export interface ConflictFile {
  path: string;
  /** The branch HEAD was on; in a rebase, the branch being rebased onto. */
  ours: boolean;
  /** What comes in; in a rebase, the commit being replayed. */
  theirs: boolean;
}

/** A merge, rebase, cherry-pick or revert that stopped part way, from `git_operation`. */
export interface OperationState {
  operation: Operation;
  /** The branch it changes. Null on a detached HEAD. */
  branch: string | null;
  incoming: CommitName | null;
  /** A rebase's new base. */
  onto: CommitName | null;
  step: { current: number; total: number } | null;
  conflicts: ConflictFile[];
  truncated: boolean;
  /** Why Automatic leaves it to the terminal. Null when it can drive it. While set, every conflict action is off. */
  unsupported: string | null;
  /** A cherry-pick or revert with nothing left to commit: Skip or Abort, not Continue. */
  empty: boolean;
}

export type IntegrateAction = "merge" | "rebase";

/** What merging a branch into the current one, or rebasing it onto the current one, would do. */
export interface IntegratePreview {
  action: IntegrateAction;
  branch: string;
  branchHead: string;
  current: string;
  currentHead: string;
  /** The commits that come in, newest first. */
  commits: RemoteCommit[];
  total: number;
  /** A rebase replays this many of the branch's commits. */
  replayed: number;
  fastForward: boolean;
  /** Files predicted to conflict. Null when this git cannot tell. */
  conflicts: string[] | null;
  /** Why it cannot run now. Null when it can. */
  blocked: string | null;
  /** For a rebase, other local branches whose commits it would rewrite, so they would show as not merged. Empty for a merge. */
  stranded: string[];
  /** How many such branches there are in all. */
  strandedTotal: number;
}

/** What a merge, rebase, cherry-pick, revert or continue did. */
export type IntegrateOutcome =
  | { kind: "done"; operation: Operation; branch: string; before: string; after: string; notUndoable: string | null }
  | { kind: "stopped"; operation: Operation; conflicts: string[] }
  | { kind: "upToDate" }
  | { kind: "detached"; operation: Operation };

/** What marking a file resolved did. */
export type MarkOutcome = { kind: "resolved" } | { kind: "hasMarkers"; lines: number };

/** The action "Undo last action" would reverse, and what it would do. */
export interface UndoPreview {
  summary: string;
  /** RFC 3339. Passed back to undo exactly this one. */
  at: string;
  steps: string[];
  /** Why it cannot be undone now. Null when it can. */
  refused: string | null;
  /** Remote branches that already have the commit. Undo never changes them. */
  onRemote: string[];
}

/** The untracked files "Remove untracked files" would delete. */
export interface CleanPreview {
  files: string[];
  /** Folders holding another repository, which are kept. */
  nested: string[];
  tooMany: boolean;
}

/** The top .gitignore, split around Automatic's block. */
export interface GitignoreView {
  exists: boolean;
  before: string;
  /** Automatic's block, markers included, exactly as in the file. */
  block: string | null;
  after: string;
  /** Why the editor cannot change the file. Null when it can. */
  problem: string | null;
  /** The file's hash as read, passed back so a save never overwrites an edit made meanwhile. */
  hash: string;
}

/** A commit on a remote that a replacing push would remove. */
export interface RemoteCommit {
  hash: string;
  subject: string;
  author: string;
}

/** What a push did, or what it needs to go on. */
export type PushOutcome =
  | { kind: "pushed"; remote: string; target: string; setUpstream: boolean }
  | { kind: "chooseRemote"; remotes: string[] }
  | { kind: "rejected"; remote: string; target: string; expected: string; commits: RemoteCommit[]; total: number };

/** One step of a running fetch, pull or push, from the `git-progress` event. */
export interface GitProgress {
  phase: string;
  /** 0 to 100, or null for a step git counts without a total. */
  percent: number | null;
}

// ── Checks ────────────────────────────────────────────────────────────────────

const ENTRY_KINDS: readonly EntryKind[] = ["added", "modified", "deleted", "renamed", "copied", "typeChanged", "untracked", "conflicted"];
const OPERATIONS: readonly Operation[] = ["merge", "rebase", "cherryPick", "revert"];
const REF_KINDS: readonly RefKind[] = ["head", "branch", "remote", "tag", "other"];

type Fields = Record<string, unknown>;

function isFields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function record(value: unknown, what: string): Fields {
  if (!isFields(value)) throw new Error(`The git reply's ${what} is not an object.`);
  return value;
}

function text(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`The git reply's ${what} is not text.`);
  return value;
}

function textOrNull(value: unknown, what: string): string | null {
  return value === null || value === undefined ? null : text(value, what);
}

function count(value: unknown, what: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) throw new Error(`The git reply's ${what} is not a count.`);
  return value;
}

function countOrNull(value: unknown, what: string): number | null {
  return value === null || value === undefined ? null : count(value, what);
}

function flag(value: unknown, what: string): boolean {
  if (typeof value !== "boolean") throw new Error(`The git reply's ${what} flag is missing.`);
  return value;
}

function oneOf<T extends string>(value: unknown, allowed: readonly T[], what: string): T {
  const found = allowed.find((item) => item === value);
  if (found === undefined) throw new Error(`The git reply has no known ${what}.`);
  return found;
}

function list<T>(value: unknown, what: string, item: (value: unknown) => T): T[] {
  if (!Array.isArray(value)) throw new Error(`The git reply's ${what} is not a list.`);
  return value.map(item);
}

function texts(value: unknown, what: string): string[] {
  return list(value, what, (v) => text(v, what));
}

/** A reply that is null when the folder has no repository, else parsed. */
function orNull<T>(value: unknown, parse: (value: unknown) => T): T | null {
  return value === null || value === undefined ? null : parse(value);
}

// ── Parsers ───────────────────────────────────────────────────────────────────

function parseEntry(value: unknown): StatusEntry {
  const v = record(value, "file");
  return { path: text(v.path, "file path"), origPath: textOrNull(v.origPath, "original path"), kind: oneOf(v.kind, ENTRY_KINDS, "change kind") };
}

/** `git_status`'s reply. Null when the folder is not in a repository. */
export function parseGitStatus(value: unknown): GitStatus | null {
  return orNull(value, (raw) => {
    const v = record(raw, "status");
    return {
      root: text(v.root, "folder"),
      branch: textOrNull(v.branch, "branch"),
      head: textOrNull(v.head, "head"),
      upstream: textOrNull(v.upstream, "upstream"),
      upstreamGone: flag(v.upstreamGone, "upstream gone"),
      ahead: countOrNull(v.ahead, "ahead count"),
      behind: countOrNull(v.behind, "behind count"),
      staged: list(v.staged, "staged files", parseEntry),
      unstaged: list(v.unstaged, "changed files", parseEntry),
      untracked: list(v.untracked, "new files", parseEntry),
      conflicted: list(v.conflicted, "conflicted files", parseEntry),
      truncated: flag(v.truncated, "truncated"),
      operation: v.operation === null || v.operation === undefined ? null : oneOf(v.operation, OPERATIONS, "operation"),
      lastFetchSecs: countOrNull(v.lastFetchSecs, "fetch time"),
      upstreamSameName: flag(v.upstreamSameName, "upstream same name"),
      pushRemote: textOrNull(v.pushRemote, "push remote"),
      pushBlock: orNull(v.pushBlock, parsePushBlock),
    };
  });
}

function parseLocalBranch(value: unknown): LocalBranch {
  const v = record(value, "branch");
  return {
    name: text(v.name, "branch name"),
    fullRef: text(v.fullRef, "branch ref"),
    head: text(v.head, "branch commit"),
    date: text(v.date, "branch date"),
    upstream: textOrNull(v.upstream, "upstream"),
    upstreamGone: flag(v.upstreamGone, "upstream gone"),
    ahead: countOrNull(v.ahead, "ahead count"),
    behind: countOrNull(v.behind, "behind count"),
    current: flag(v.current, "current"),
    merged: flag(v.merged, "merged"),
    worktree: textOrNull(v.worktree, "worktree"),
    sessionWorktree: flag(v.sessionWorktree, "session worktree"),
  };
}

function parseRemoteBranch(value: unknown): RemoteBranch {
  const v = record(value, "remote branch");
  return {
    name: text(v.name, "remote branch name"),
    fullRef: text(v.fullRef, "remote branch ref"),
    remote: text(v.remote, "remote name"),
    head: text(v.head, "remote branch commit"),
    date: text(v.date, "remote branch date"),
  };
}

/** `git_branches`'s reply. */
export function parseBranches(value: unknown): Branches | null {
  return orNull(value, (raw) => {
    const v = record(raw, "branches");
    return {
      local: list(v.local, "local branches", parseLocalBranch),
      remote: list(v.remote, "remote branches", parseRemoteBranch),
      current: textOrNull(v.current, "current branch"),
      mainBranch: textOrNull(v.mainBranch, "main branch"),
      worktreesUnavailable: textOrNull(v.worktreesUnavailable, "worktree note"),
    };
  });
}

/** `git_remotes`'s reply. */
export function parseRemotes(value: unknown): RemoteInfo[] | null {
  return orNull(value, (raw) =>
    list(raw, "remotes", (item) => {
      const v = record(item, "remote");
      const github = v.github === null || v.github === undefined ? null : record(v.github, "GitHub repository");
      return {
        name: text(v.name, "remote name"),
        fetchUrl: textOrNull(v.fetchUrl, "fetch address"),
        pushUrl: textOrNull(v.pushUrl, "push address"),
        github: github === null ? null : { owner: text(github.owner, "GitHub owner"), name: text(github.name, "GitHub name") },
        pushBlock: orNull(v.pushBlock, parsePushBlock),
      };
    }),
  );
}

function parseRef(value: unknown): RefLabel {
  const v = record(value, "ref");
  return { kind: oneOf(v.kind, REF_KINDS, "ref kind"), name: text(v.name, "ref name"), fullRef: text(v.fullRef, "full ref"), head: flag(v.head, "head") };
}

function parseCommit(value: unknown): LogCommit {
  const v = record(value, "commit");
  return {
    hash: text(v.hash, "hash"),
    parents: texts(v.parents, "parents"),
    author: text(v.author, "author"),
    timestamp: text(v.timestamp, "date"),
    subject: text(v.subject, "subject"),
    refs: list(v.refs, "refs", parseRef),
  };
}

/** `git_log`'s reply. */
export function parseLogPage(value: unknown): LogPage | null {
  return orNull(value, (raw) => {
    const v = record(raw, "history");
    return { commits: list(v.commits, "commits", parseCommit), hasMore: flag(v.hasMore, "more"), capped: flag(v.capped, "capped") };
  });
}

/** `git_commit_detail`'s reply. */
export function parseCommitDetail(value: unknown): CommitDetail | null {
  return orNull(value, (raw) => {
    const v = record(raw, "commit");
    return {
      hash: text(v.hash, "hash"),
      parents: texts(v.parents, "parents"),
      author: text(v.author, "author"),
      authorEmail: text(v.authorEmail, "author email"),
      authorDate: text(v.authorDate, "author date"),
      committer: text(v.committer, "committer"),
      commitDate: text(v.commitDate, "commit date"),
      message: text(v.message, "message"),
      files: list(v.files, "files", (item) => {
        const f = record(item, "file");
        return { path: text(f.path, "file path"), kind: oneOf(f.kind, ENTRY_KINDS, "change kind") };
      }),
      filesTruncated: flag(v.filesTruncated, "files truncated"),
    };
  });
}

/** `git_file_diff`'s reply. */
export function parseGitFileDiff(value: unknown): GitFileDiff | null {
  return orNull(value, (raw) => {
    const v = record(raw, "diff");
    return { path: text(v.path, "file path"), body: parseDiffBody(v.body) };
  });
}

/** `git_stashes`'s reply. */
export function parseStashes(value: unknown): StashEntry[] | null {
  return orNull(value, (raw) =>
    list(raw, "stashes", (item) => {
      const v = record(item, "stash");
      return {
        hash: text(v.hash, "stash hash"),
        message: text(v.message, "stash message"),
        branch: textOrNull(v.branch, "stash branch"),
        timestamp: text(v.timestamp, "stash date"),
        files: count(v.files, "stash file count"),
      };
    }),
  );
}

/** `git_tags`'s reply. */
export function parseTags(value: unknown): TagInfo[] | null {
  return orNull(value, (raw) =>
    list(raw, "tags", (item) => {
      const v = record(item, "tag");
      return {
        name: text(v.name, "tag name"),
        annotated: flag(v.annotated, "annotated"),
        target: text(v.target, "tag target"),
        date: text(v.date, "tag date"),
        subject: text(v.subject, "tag subject"),
      };
    }),
  );
}

const SETTING_KINDS: readonly SettingKind[] = ["hook", "mcpServer", "helper", "allowedTool", "permissionMode", "providerSwitch", "env", "other", "unreadable"];

function parseRepoSetting(value: unknown): RepoSetting {
  const v = record(value, "folder setting");
  return {
    file: text(v.file, "setting file"),
    kind: oneOf(v.kind, SETTING_KINDS, "setting kind"),
    detail: text(v.detail, "setting detail"),
    addedByAutomatic: flag(v.addedByAutomatic, "added by Automatic"),
  };
}

/** `git_trust`'s reply. Null when the folder is not in a repository. */
export function parseGitTrust(value: unknown): GitTrustState | null {
  return orNull(value, (raw) => {
    const v = record(raw, "trust");
    const folder = record(v.folder, "folder trust");
    const git = record(v.git, "git trust");
    return {
      trusted: flag(v.trusted, "trusted"),
      changed: flag(v.changed, "changed"),
      checkChanged: flag(v.checkChanged, "check changed"),
      folder: {
        folder: text(folder.folder, "folder"),
        trusted: flag(folder.trusted, "folder trusted"),
        settings: list(folder.settings, "folder settings", parseRepoSetting),
        fingerprint: text(folder.fingerprint, "folder fingerprint"),
      },
      git: {
        items: list(git.items, "git settings", (item) => {
          const i = record(item, "git setting");
          return {
            kind: oneOf(i.kind, ["setting", "hook"] as const, "git setting kind"),
            name: text(i.name, "setting name"),
            detail: text(i.detail, "setting value"),
            submodule: textOrNull(i.submodule, "submodule"),
            risky: flag(i.risky, "risky"),
          };
        }),
        hooksTruncated: flag(git.hooksTruncated, "hooks truncated"),
        untrustable: textOrNull(git.untrustable, "untrustable reason"),
        hooksPath: text(git.hooksPath, "hooks folder"),
        submodules: count(git.submodules, "submodule count"),
        localRemotes: list(git.localRemotes, "local remotes", (item) => {
          const r = record(item, "local remote");
          return { name: text(r.name, "local remote name"), path: text(r.path, "local remote path") };
        }),
        fingerprint: text(git.fingerprint, "git fingerprint"),
      },
    };
  });
}

/** `git_amend_info`'s reply. Null before the first commit or outside a repository. */
export function parseAmendInfo(value: unknown): AmendInfo | null {
  return orNull(value, (raw) => {
    const v = record(raw, "last commit");
    return { message: text(v.message, "last commit message"), onRemote: flag(v.onRemote, "on a remote"), remotes: texts(v.remotes, "remote branches") };
  });
}

/** `git_commit`'s reply: the new commit's hash. */
export function parseCommitResult(value: unknown): string {
  return text(record(value, "commit").hash, "commit hash");
}

/** `git_delete_branch`'s reply. */
export function parseDeleteOutcome(value: unknown): DeleteOutcome {
  return oneOf(value, ["deleted", "notMerged"] as const, "delete outcome");
}

/** A reply that is plain text, such as a stash hash or an AI message. */
export function parseText(value: unknown): string {
  return text(value, "reply");
}

/** A reply with nothing in it. */
export function parseNothing(): null {
  return null;
}

/** A push refusal's reason. */
function parsePushBlock(value: unknown): PushBlock {
  const v = record(value, "push block");
  const kind = oneOf(v.kind, ["localFolder", "unknown"] as const, "push block");
  return kind === "localFolder" ? { kind } : { kind, reason: text(v.reason, "push check reason") };
}

/** `git_pull`'s reply. */
export function parsePullOutcome(value: unknown): PullOutcome {
  const v = record(value, "pull");
  const kind = oneOf(v.kind, ["updated", "upToDate", "diverged", "merged", "rebased", "stopped", "wouldStrand"] as const, "pull outcome");
  if (kind === "updated") return { kind, from: text(v.from, "old commit"), to: text(v.to, "new commit"), commits: count(v.commits, "pulled commits") };
  if (kind === "diverged") return { kind, upstream: text(v.upstream, "upstream"), ahead: count(v.ahead, "commits here"), behind: count(v.behind, "commits there") };
  if (kind === "merged" || kind === "rebased") return { kind, from: text(v.from, "old commit"), to: text(v.to, "new commit") };
  if (kind === "stopped") return { kind, operation: oneOf(v.operation, OPERATIONS, "operation"), conflicts: texts(v.conflicts, "conflicts") };
  if (kind === "wouldStrand") return { kind, branches: texts(v.branches, "stranded branches"), total: count(v.total, "stranded branch count") };
  return { kind };
}

function parseRemoteCommit(item: unknown): RemoteCommit {
  const c = record(item, "commit");
  return { hash: text(c.hash, "hash"), subject: text(c.subject, "subject"), author: text(c.author, "author") };
}

function parseCommitName(value: unknown): CommitName {
  const v = record(value, "commit");
  return { hash: text(v.hash, "commit hash"), branch: textOrNull(v.branch, "commit branch"), subject: text(v.subject, "commit subject") };
}

/** `git_operation`'s reply: the operation in progress, or null for none or no repository. */
export function parseOperationState(value: unknown): OperationState | null {
  return orNull(value, (raw) => {
    const v = record(raw, "operation");
    const step = v.step === null || v.step === undefined ? null : record(v.step, "rebase step");
    return {
      operation: oneOf(v.operation, OPERATIONS, "operation"),
      branch: textOrNull(v.branch, "operation branch"),
      incoming: orNull(v.incoming, parseCommitName),
      onto: orNull(v.onto, parseCommitName),
      step: step === null ? null : { current: count(step.current, "rebase step"), total: count(step.total, "rebase steps") },
      conflicts: list(v.conflicts, "conflicts", (item) => {
        const c = record(item, "conflict");
        return { path: text(c.path, "conflict path"), ours: flag(c.ours, "ours"), theirs: flag(c.theirs, "theirs") };
      }),
      truncated: flag(v.truncated, "truncated"),
      unsupported: textOrNull(v.unsupported, "unsupported reason"),
      empty: flag(v.empty, "empty"),
    };
  });
}

/** `git_integrate_preview`'s reply. */
export function parseIntegratePreview(value: unknown): IntegratePreview | null {
  return orNull(value, (raw) => {
    const v = record(raw, "preview");
    return {
      action: oneOf(v.action, ["merge", "rebase"] as const, "action"),
      branch: text(v.branch, "branch"),
      branchHead: text(v.branchHead, "branch commit"),
      current: text(v.current, "current branch"),
      currentHead: text(v.currentHead, "current commit"),
      commits: list(v.commits, "commits", parseRemoteCommit),
      total: count(v.total, "commit count"),
      replayed: count(v.replayed, "replayed count"),
      fastForward: flag(v.fastForward, "fast-forward"),
      conflicts: v.conflicts === null || v.conflicts === undefined ? null : texts(v.conflicts, "predicted conflicts"),
      blocked: textOrNull(v.blocked, "blocked reason"),
      stranded: texts(v.stranded, "stranded branches"),
      strandedTotal: count(v.strandedTotal, "stranded branch count"),
    };
  });
}

/** The reply of a merge, rebase, cherry-pick, revert or continue. */
export function parseIntegrateOutcome(value: unknown): IntegrateOutcome {
  const v = record(value, "outcome");
  const kind = oneOf(v.kind, ["done", "stopped", "upToDate", "detached"] as const, "outcome");
  if (kind === "done") {
    return {
      kind,
      operation: oneOf(v.operation, OPERATIONS, "operation"),
      branch: text(v.branch, "branch"),
      before: text(v.before, "old commit"),
      after: text(v.after, "new commit"),
      notUndoable: textOrNull(v.notUndoable, "undo note"),
    };
  }
  if (kind === "stopped") return { kind, operation: oneOf(v.operation, OPERATIONS, "operation"), conflicts: texts(v.conflicts, "conflicts") };
  if (kind === "detached") return { kind, operation: oneOf(v.operation, OPERATIONS, "operation") };
  return { kind };
}

/** `git_mark_resolved`'s reply. */
export function parseMarkOutcome(value: unknown): MarkOutcome {
  const v = record(value, "outcome");
  const kind = oneOf(v.kind, ["resolved", "hasMarkers"] as const, "outcome");
  return kind === "resolved" ? { kind } : { kind, lines: count(v.lines, "marker lines") };
}

/** `git_undo_preview`'s reply: null when there is nothing to undo or no repository. */
export function parseUndoPreview(value: unknown): UndoPreview | null {
  return orNull(value, (raw) => {
    const v = record(raw, "undo");
    const action = record(v.action, "undone action");
    return {
      summary: text(action.summary, "action"),
      at: text(action.at, "action time"),
      steps: texts(v.steps, "undo steps"),
      refused: textOrNull(v.refused, "undo refusal"),
      onRemote: texts(v.onRemote, "remote branches"),
    };
  });
}

/** `git_clean_preview`'s reply. */
export function parseCleanPreview(value: unknown): CleanPreview | null {
  return orNull(value, (raw) => {
    const v = record(raw, "clean");
    return { files: texts(v.files, "untracked files"), nested: texts(v.nested, "nested repositories"), tooMany: flag(v.tooMany, "too many") };
  });
}

/** `git_gitignore`'s reply. */
export function parseGitignore(value: unknown): GitignoreView | null {
  return orNull(value, (raw) => {
    const v = record(raw, ".gitignore");
    return {
      exists: flag(v.exists, "exists"),
      before: text(v.before, "text before the block"),
      block: textOrNull(v.block, "managed block"),
      after: text(v.after, "text after the block"),
      problem: textOrNull(v.problem, ".gitignore problem"),
      hash: text(v.hash, ".gitignore hash"),
    };
  });
}

/** A reply that is a count, such as the files a clean removed. */
export function parseCount(value: unknown): number {
  return count(value, "count");
}

/** `git_push`'s and the tag pushes' reply. */
export function parsePushOutcome(value: unknown): PushOutcome {
  const v = record(value, "push");
  const kind = oneOf(v.kind, ["pushed", "chooseRemote", "rejected"] as const, "push outcome");
  if (kind === "pushed") return { kind, remote: text(v.remote, "remote"), target: text(v.target, "pushed branch"), setUpstream: flag(v.setUpstream, "set upstream") };
  if (kind === "chooseRemote") return { kind, remotes: texts(v.remotes, "remotes") };
  return {
    kind,
    remote: text(v.remote, "remote"),
    target: text(v.target, "remote branch"),
    expected: text(v.expected, "remote commit"),
    commits: list(v.commits, "remote commits", parseRemoteCommit),
    total: count(v.total, "remote commit count"),
  };
}

/** A `git-progress` event's payload for `project`, or null when it is for another project or malformed. */
export function parseGitProgress(value: unknown, project: string): GitProgress | null {
  if (!isFields(value) || value.project !== project || typeof value.phase !== "string") return null;
  const percent = typeof value.percent === "number" && value.percent >= 0 && value.percent <= 100 ? Math.round(value.percent) : null;
  return { phase: value.phase, percent };
}

/** "Merge to main" from an agent session: the folder it runs in, and what it would do. */
export interface SessionMergePreview {
  /** The folder the main branch is checked out in. */
  folder: string;
  preview: IntegratePreview;
}

/** `git_session_merge_preview`'s reply. */
export function parseSessionMergePreview(value: unknown): SessionMergePreview {
  const v = record(value, "merge preview");
  const preview = parseIntegratePreview(v.preview);
  if (preview === null) throw new Error("The git reply has no merge preview.");
  return { folder: text(v.folder, "folder"), preview };
}
