/**
 * The Git area's data, as the `git_*` commands report it. Each parser
 * checks a reply and throws with what was wrong, so the views only see
 * well-formed values.
 */

import { parseDiffBody, type DiffBody } from "../../../utilities/agent-sessions/changes/changes";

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
}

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
}

export interface RemoteInfo {
  name: string;
  fetchUrl: string | null;
  pushUrl: string | null;
  github: { owner: string; name: string } | null;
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
