/**
 * Pure rules for the Git area's git actions: how the trust notice names
 * what a repository would run, what a discard loses, and the labels and
 * names the action controls use.
 */

import type { DiffBody } from "../../../utilities/agent-sessions/changes/changes";
import type { GitStatus, GitTrustItem, RemoteBranch } from "./gitTypes";

/** The reason every git action control gives while the folder is not trusted. */
export const UNTRUSTED_REASON = "Trust this folder to use git actions";

/** git prints setting names in lower case. These show as the docs write them. */
const KEY_PARTS: Record<string, string> = {
  sshcommand: "sshCommand",
  hookspath: "hooksPath",
  askpass: "askPass",
  uploadpack: "uploadPack",
  receivepack: "receivePack",
  insteadof: "insteadOf",
  pushinsteadof: "pushInsteadOf",
  defaultkeycommand: "defaultKeyCommand",
};

/** A setting's name as git's docs write it, such as `core.sshCommand`. */
export function displayKey(key: string): string {
  const dot = key.lastIndexOf(".");
  if (dot < 0) return key;
  const last = key.slice(dot + 1);
  return key.slice(0, dot + 1) + (KEY_PARTS[last] ?? last);
}

/** `items` joined as "a", "a and b" or "a, b and 2 more". */
function joinNames(names: string[], max = 3): string {
  if (names.length <= 1) return names.join("");
  if (names.length <= max) return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
  return `${names.slice(0, max).join(", ")} and ${names.length - max} more`;
}

/**
 * One sentence naming what git actions would run in the repository, such
 * as "This repository sets core.sshCommand and has a pre-commit hook."
 */
export function trustSummary(items: readonly GitTrustItem[]): string {
  const settings = [...new Set(items.filter((i) => i.kind === "setting").map((i) => displayKey(i.name)))];
  const hooks = items.filter((i) => i.kind === "hook").map((i) => i.name);
  const hookPart = hooks.length === 0 ? null : hooks.length === 1 ? `a ${hooks[0]} hook` : `${joinNames(hooks)} hooks`;
  const subject = items.some((i) => i.submodule !== null) ? "This repository and its submodules" : "This repository";
  const verbs = subject === "This repository" ? { set: "sets", have: "has" } : { set: "set", have: "have" };
  if (settings.length > 0 && hookPart !== null) return `${subject} ${verbs.set} ${joinNames(settings)} and ${verbs.have} ${hookPart}.`;
  if (settings.length > 0) return `${subject} ${verbs.set} ${joinNames(settings)}.`;
  if (hookPart !== null) return `${subject} ${verbs.have} ${hookPart}.`;
  return "This repository and its submodules set nothing of their own that runs a program.";
}

/** Lines a discard shows: the ones only in the working tree. */
export const MAX_DISCARD_LINES = 200;

export interface DiscardPreview {
  /** Lines that exist only in the working tree, and go. */
  lost: string[];
  /** How many lines go in all, when more than `lost` holds. */
  lostCount: number;
  /** Lines the discard brings back. */
  restoredCount: number;
  /** The diff could not show lines: a binary or very large file. */
  noLines: boolean;
}

/** What discarding a file's unstaged diff `body` would lose. */
export function discardPreview(body: DiffBody): DiscardPreview {
  if (body.type !== "text") return { lost: [], lostCount: 0, restoredCount: 0, noLines: body.type !== "empty" };
  const lines = body.hunks.flatMap((h) => h.lines);
  const added = lines.filter((l) => l.kind === "added").map((l) => l.text);
  return {
    lost: added.slice(0, MAX_DISCARD_LINES),
    lostCount: added.length,
    restoredCount: lines.filter((l) => l.kind === "removed").length,
    noLines: false,
  };
}

/** Whether the working tree has anything a switch would carry or a stash would save. */
export function hasChanges(status: Pick<GitStatus, "staged" | "unstaged" | "untracked" | "conflicted">): boolean {
  return status.staged.length + status.unstaged.length + status.untracked.length + status.conflicted.length > 0;
}

/** The commit button's label. */
export function commitLabel(staged: number, amend: boolean): string {
  if (amend) return "Change last commit";
  return staged === 1 ? "Commit 1 file" : `Commit ${staged} files`;
}

/** Whether the commit button can be pressed. */
export function canCommit({ message, staged, amend, busy, canWrite }: { message: string; staged: number; amend: boolean; busy: boolean; canWrite: boolean }): boolean {
  return canWrite && !busy && message.trim() !== "" && (staged > 0 || amend);
}

/** The local branch name a remote branch checks out as: its name without the remote. */
export function localNameFor(branch: Pick<RemoteBranch, "name" | "remote">): string {
  const prefix = `${branch.remote}/`;
  return branch.name.startsWith(prefix) ? branch.name.slice(prefix.length) : branch.name;
}

/**
 * Why a new branch or tag name will be refused, or null when it is fine.
 * Mirrors the engine's checks, so the form says so before git does.
 */
export function refNameProblem(name: string): string | null {
  const n = name.trim();
  if (n === "") return "Enter a name";
  if (n.startsWith("-")) return "A name cannot start with -";
  if (/[\s~^:?*[\\\x00-\x1f\x7f]/.test(n) || n.includes("..") || n.includes("@{") || n === "@") return "A name cannot hold spaces, .., @{ or ~ ^ : ? * [ \\";
  if (n.endsWith("/") || n.endsWith(".") || n.endsWith(".lock")) return "A name cannot end with /, . or .lock";
  if (n.split("/").some((part) => part === "" || part.startsWith(".") || part.endsWith(".lock"))) return "Each part of a name must not be empty or start with .";
  return null;
}
