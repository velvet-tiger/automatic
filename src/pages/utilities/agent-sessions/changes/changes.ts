import { uiText } from "../../../../lib/i18n";
/**
 * The Changes view's data: the files a session changed and each file's
 * diff, as `agent_session_changes` and `agent_session_file_diff` report
 * them. The parsers check each reply and throw with what was wrong.
 */

export type ChangeKind = "added" | "modified" | "deleted" | "typeChanged" | "conflicted" | "untracked";
export type BaseKind = "forkPoint" | "sessionStart" | "head" | "noCommits";
export type LineKind = "context" | "added" | "removed";

export interface ChangedFile {
  path: string;
  kind: ChangeKind;
  /** Null for a binary file, or an untracked file too large to count. */
  insertions: number | null;
  deletions: number | null;
  /** The file has no uncommitted difference from HEAD: its whole change is in commits. */
  committed: boolean;
  /** The file was already uncommitted when the session started, and the session has not changed it. */
  beforeSession: boolean;
}

export interface SessionChanges {
  /** False when git is missing or the folder is not a repository. */
  available: boolean;
  folder: string;
  inWorktree: boolean;
  baseKind: BaseKind;
  base: string | null;
  mainBranch: string | null;
  /** The short hash of the HEAD commit. Null with no commits. */
  head: string | null;
  files: ChangedFile[];
  truncated: boolean;
  insertions: number;
  deletions: number;
}

export interface DiffLine {
  kind: LineKind;
  text: string;
  oldLine: number | null;
  newLine: number | null;
}

export interface Hunk {
  header: string;
  lines: DiffLine[];
}

export type DiffBody = { type: "text"; hunks: Hunk[] } | { type: "binary" } | { type: "tooLarge" } | { type: "empty" };

export interface FileDiff {
  path: string;
  kind: ChangeKind;
  body: DiffBody;
}

const CHANGE_KINDS: readonly ChangeKind[] = ["added", "modified", "deleted", "typeChanged", "conflicted", "untracked"];
const BASE_KINDS: readonly BaseKind[] = ["forkPoint", "sessionStart", "head", "noCommits"];
const LINE_KINDS: readonly LineKind[] = ["context", "added", "removed"];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function oneOf<T extends string>(value: unknown, allowed: readonly T[], what: string): T {
  if (typeof value !== "string" || !allowed.includes(value as T)) throw new Error(`The changes reply has no known ${what}.`);
  return value as T;
}

function text(value: unknown, what: string): string {
  if (typeof value !== "string") throw new Error(`The changes reply's ${what} is not text.`);
  return value;
}

function textOrNull(value: unknown, what: string): string | null {
  return value === null || value === undefined ? null : text(value, what);
}

function count(value: unknown, what: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0) {
    throw new Error(`The changes reply's ${what} is not a count.`);
  }
  return value;
}

function countOrNull(value: unknown, what: string): number | null {
  return value === null || value === undefined ? null : count(value, what);
}

function flag(value: unknown, what: string): boolean {
  if (typeof value !== "boolean") throw new Error(`The changes reply's ${what} flag is missing.`);
  return value;
}

function parseFile(value: unknown): ChangedFile {
  if (!isRecord(value)) throw new Error("A changed file in the reply is not an object.");
  return {
    path: text(value.path, "file path"),
    kind: oneOf(value.kind, CHANGE_KINDS, "change kind"),
    insertions: countOrNull(value.insertions, "added line count"),
    deletions: countOrNull(value.deletions, "removed line count"),
    committed: flag(value.committed, "committed"),
    beforeSession: flag(value.beforeSession, "before session"),
  };
}

/** `agent_session_changes`'s reply, checked. */
export function parseSessionChanges(value: unknown): SessionChanges {
  if (!isRecord(value)) throw new Error("The changes reply is not an object.");
  if (typeof value.available !== "boolean" || typeof value.inWorktree !== "boolean" || typeof value.truncated !== "boolean") {
    throw new Error("The changes reply is missing its flags.");
  }
  if (!Array.isArray(value.files)) throw new Error("The changes reply has no file list.");
  return {
    available: value.available,
    folder: text(value.folder, "folder"),
    inWorktree: value.inWorktree,
    baseKind: oneOf(value.baseKind, BASE_KINDS, "base"),
    base: textOrNull(value.base, "base commit"),
    mainBranch: textOrNull(value.mainBranch, "main branch"),
    head: textOrNull(value.head, "head commit"),
    files: value.files.map(parseFile),
    truncated: value.truncated,
    insertions: count(value.insertions, "added line total"),
    deletions: count(value.deletions, "removed line total"),
  };
}

function parseLine(value: unknown): DiffLine {
  if (!isRecord(value)) throw new Error("A diff line in the reply is not an object.");
  return {
    kind: oneOf(value.kind, LINE_KINDS, "line kind"),
    text: text(value.text, "line"),
    oldLine: countOrNull(value.oldLine, "old line number"),
    newLine: countOrNull(value.newLine, "new line number"),
  };
}

/** A diff body as the session and Git area diff commands report it, checked. */
export function parseDiffBody(value: unknown): DiffBody {
  if (!isRecord(value)) throw new Error("The diff reply has no body.");
  switch (value.type) {
    case "binary":
    case "tooLarge":
    case "empty":
      return { type: value.type };
    case "text": {
      if (!Array.isArray(value.hunks)) throw new Error("The diff reply has no hunks.");
      return {
        type: "text",
        hunks: value.hunks.map((hunk: unknown) => {
          if (!isRecord(hunk) || !Array.isArray(hunk.lines)) throw new Error("A hunk in the diff reply is malformed.");
          return { header: text(hunk.header, "hunk header"), lines: hunk.lines.map(parseLine) };
        }),
      };
    }
    default:
      throw new Error("The diff reply has no known body type.");
  }
}

/** `agent_session_file_diff`'s reply, checked. */
export function parseFileDiff(value: unknown): FileDiff {
  if (!isRecord(value)) throw new Error("The diff reply is not an object.");
  return {
    path: text(value.path, "file path"),
    kind: oneOf(value.kind, CHANGE_KINDS, "change kind"),
    body: parseDiffBody(value.body),
  };
}

/** One letter for a change kind, as `git status` shows it. */
export const KIND_LETTER: Record<ChangeKind, string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  typeChanged: "T",
  conflicted: "U",
  untracked: "?",
};

export const KIND_LABEL: Record<ChangeKind, string> = {
  added: "Added",
  modified: "Modified",
  deleted: "Deleted",
  typeChanged: "Type changed",
  conflicted: "Conflicted",
  untracked: "New, not added to git",
};

/** What the list is measured from, as one line. */
export function baseLine(changes: SessionChanges): string {
  const at = changes.base ? ` (${changes.base})` : "";
  switch (changes.baseKind) {
    case "forkPoint":
      return `Since the branch left ${changes.mainBranch ?? "main"}${at}`;
    case "sessionStart":
      return `Since the session started${at}`;
    case "head":
      return "Uncommitted changes only. This session's starting commit is not known.";
    case "noCommits":
      return "New files only. The repository has no commits yet.";
  }
}

/** A group of files in the list, with its heading. */
export interface FileGroup {
  heading: string;
  files: ChangedFile[];
}

/**
 * The files in two groups: committed, then not committed. An empty group
 * is left out. Each keeps the list's order.
 */
export function groupFiles(changes: SessionChanges): FileGroup[] {
  const committed = changes.files.filter((f) => f.committed);
  const pending = changes.files.filter((f) => !f.committed);
  const groups: FileGroup[] = [];
  if (committed.length > 0) {
    groups.push({ heading: changes.head ? uiText("Committed · {0}", changes.head) : uiText("Committed"), files: committed });
  }
  if (pending.length > 0) groups.push({ heading: uiText("Not committed"), files: pending });
  return groups;
}

/** The tooltip on a file from before the session. */
export const BEFORE_SESSION_TITLE =
  "This file was already uncommitted when the session started, and the session has not changed it.";

/** The folder part and the file name of `path`, for a row that truncates the folder. */
export function splitPath(path: string): { folder: string; name: string } {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? { folder: "", name: path } : { folder: path.slice(0, slash + 1), name: path.slice(slash + 1) };
}
