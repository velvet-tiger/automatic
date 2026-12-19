/**
 * Pure rules for the Git area's git actions: how the trust notice names
 * what a repository would run, what a discard loses, and the labels and
 * names the action controls use.
 */

import type { DiffBody } from "../../../utilities/agent-sessions/changes/changes";
import type { GitProgress, GitStatus, GitTrustItem, PullOutcome, PushOutcome, RemoteBranch } from "./gitTypes";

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
 * One or two sentences naming what git actions would run in the
 * repository, such as "This repository sets core.sshCommand and has a
 * pre-commit hook." Known risky settings are the ones named; other
 * settings are counted after them.
 */
export function trustSummary(items: readonly GitTrustItem[]): string {
  const names = (list: readonly GitTrustItem[]) => [...new Set(list.filter((i) => i.kind === "setting").map((i) => displayKey(i.name)))];
  const risky = names(items.filter((i) => i.risky));
  const plain = names(items.filter((i) => !i.risky));
  const settings = risky.length > 0 ? risky : plain;
  const others = risky.length > 0 ? plain.length : 0;
  const hooks = items.filter((i) => i.kind === "hook").map((i) => i.name);
  const hookPart = hooks.length === 0 ? null : hooks.length === 1 ? `a ${hooks[0]} hook` : `${joinNames(hooks)} hooks`;
  const subject = items.some((i) => i.submodule !== null) ? "This repository and its submodules" : "This repository";
  const verbs = subject === "This repository" ? { set: "sets", have: "has" } : { set: "set", have: "have" };
  const more = others === 0 ? "" : ` ${others === 1 ? "1 other setting is" : `${others} other settings are`} in the list too.`;
  if (settings.length > 0 && hookPart !== null) return `${subject} ${verbs.set} ${joinNames(settings)} and ${verbs.have} ${hookPart}.${more}`;
  if (settings.length > 0) return `${subject} ${verbs.set} ${joinNames(settings)}.${more}`;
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

/** "1 commit" or "3 commits". */
export function commitsText(n: number): string {
  return n === 1 ? "1 commit" : `${n} commits`;
}

/** Whether the branch's upstream has the branch's own name, as in main tracking origin/main. */
export function upstreamMatches(status: Pick<GitStatus, "upstream" | "branch">): boolean {
  return status.upstream !== null && status.branch !== null && status.upstream.endsWith(`/${status.branch}`);
}

/**
 * The header Push button's label: the count to push, when there is one.
 * A branch whose upstream has another name pushes to its own name, so the
 * upstream's count does not apply.
 */
export function pushLabel(status: Pick<GitStatus, "ahead" | "upstream" | "branch">): string {
  const ahead = upstreamMatches(status) ? (status.ahead ?? 0) : 0;
  return ahead > 0 ? `Push ${ahead}` : "Push";
}

/** What the running notice says while the header push runs, such as "Pushing 2 commits to origin/main". */
export function pushingText(status: Pick<GitStatus, "ahead" | "upstream" | "branch">): string {
  const ahead = status.ahead ?? 0;
  const branch = status.branch ?? "the branch";
  if (status.upstream !== null && !upstreamMatches(status)) return `Pushing ${branch} to a branch of the same name. It will track that branch instead of ${status.upstream}`;
  if (status.upstream !== null && ahead > 0) return `Pushing ${commitsText(ahead)} to ${status.upstream}`;
  if (status.upstream !== null) return `Pushing to ${status.upstream}`;
  return `Pushing ${branch}`;
}

/** Why Pull is off, or null when it can run. */
export function pullBlocked(status: Pick<GitStatus, "branch" | "upstream" | "upstreamGone">): string | null {
  if (status.branch === null) return "HEAD is not on a branch";
  if (status.upstream === null) return "This branch has no upstream. Push it first to set one.";
  if (status.upstreamGone) return "The upstream branch is gone from the remote";
  return null;
}

/** The line a pull leaves. */
export function pullNotice(outcome: PullOutcome): string {
  switch (outcome.kind) {
    case "updated":
      return `Pulled ${commitsText(outcome.commits)}.`;
    case "upToDate":
      return "Already up to date.";
    case "diverged":
      return `Pull can only fast-forward, and both sides have changed: this branch has ${commitsText(outcome.ahead)} that ${outcome.upstream} lacks, and ${outcome.upstream} has ${commitsText(outcome.behind)} this branch lacks. Nothing was changed.`;
  }
}

/** The line a finished push leaves. `branch` is the local branch, when one was pushed. */
export function pushedNotice(outcome: Extract<PushOutcome, { kind: "pushed" }>, branch: string | null): string {
  const tracks = outcome.setUpstream && branch !== null ? ` ${branch} now tracks it.` : "";
  return `Pushed to ${outcome.remote}/${outcome.target}.${tracks}`;
}

/** A progress step as the running notice shows it, such as "Writing objects 62%". */
export function progressText(progress: GitProgress | null): string | null {
  if (progress === null) return null;
  return progress.percent === null ? progress.phase : `${progress.phase} ${progress.percent}%`;
}

/**
 * Why a remote address will be refused, or null when it is fine. Mirrors
 * the engine's check, so the form says so before git does.
 */
export function remoteUrlProblem(url: string): string | null {
  const u = url.trim();
  if (u === "") return "Enter the remote's address";
  if (u.startsWith("-") || /[\x00-\x1f\x7f]/.test(u)) return "That address is not one git can use safely";
  const scheme = u.indexOf("://");
  const helper = u.indexOf("::");
  if (helper >= 0 && (scheme < 0 || helper < scheme)) return "Use an https, ssh or file address. Remote helper addresses run a program.";
  if (scheme < 0) return null;
  const name = u.slice(0, scheme).toLowerCase();
  if (!["https", "http", "ssh", "git", "file", "git+ssh", "ssh+git"].includes(name)) return `Use an https, http, ssh, git or file address, not ${name}://`;
  const authority = u.slice(scheme + 3).split(/[/?#]/)[0];
  const at = authority.lastIndexOf("@");
  if (at >= 0 && (authority.slice(0, at).includes(":") || name === "https" || name === "http")) {
    return "Remove the user name or password from the address. A credential helper keeps them safely.";
  }
  return null;
}

/** The notice's sentence about remotes that are folders on this computer, or null when there are none. */
export function localRemotesText(remotes: readonly { name: string; path: string }[]): string | null {
  if (remotes.length === 0) return null;
  const named = joinNames(remotes.map((r) => `${r.name} (${r.path})`));
  const verb = remotes.length === 1 ? "is a folder" : "are folders";
  return `${named} ${verb} on this computer. Automatic does not push there, because that repository's own hooks would run. Push to it from the Terminal.`;
}
