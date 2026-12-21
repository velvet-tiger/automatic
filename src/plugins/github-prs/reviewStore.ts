/**
 * The "Review with agent" and "Fix with agent" runs, one of each per pull request, kept in a module
 * store rather than in the pull request pane. The pane unmounts when the
 * user picks another pull request, leaves the page or changes the scope,
 * or when the sign-in is gone. A run still fetching, and a trust review
 * still waiting, then show again when the pane comes back, and a retry
 * reuses the worktree already made.
 *
 * Runs are keyed by `repo#number` ([`reviewKey`]), as the pane is, and fix
 * runs by [`fixKey`]. The
 * worktree a run made records the head commit it holds, so a retry after
 * the pull request moved makes a new one.
 */
import { useSyncExternalStore } from "react";
import type { FolderTrust, SessionWorktree } from "../../lib/agentSessions";
import type { ProjectTag, PullDetail } from "./types";

/** The step a run is on: making the worktree, or starting the session. */
export type ReviewStep = "fetching" | "starting";

/** A worktree made for a review, with the pull request and project it is for. */
export interface MadeWorktree {
  /** `repo#number@headOid` of the pull request it holds. */
  id: string;
  pull: PullDetail;
  tag: ProjectTag;
  worktree: SessionWorktree;
}

/** One pull request's review run. */
export interface ReviewRun {
  /** The step running, or null when none is. */
  step: ReviewStep | null;
  /** Why the last attempt failed. */
  error: string | null;
  /** What the user should know after a start that worked. */
  notice: string | null;
  /** The trust the user must review before the session starts. */
  review: FolderTrust | null;
  /** The worktree made and not yet used by a session. */
  made: MadeWorktree | null;
}

const IDLE: ReviewRun = { step: null, error: null, notice: null, review: null, made: null };

const runs = new Map<string, ReviewRun>();
const subscribers = new Set<() => void>();

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

/** The store key of pull request `number` of `repo`. */
export function reviewKey(repo: string, number: number): string {
  return `${repo}#${number}`;
}

/** The store key of the Fix with agent run of pull request `number` of `repo`. */
export function fixKey(repo: string, number: number): string {
  return `${reviewKey(repo, number)}/fix`;
}

/** The run of `key` now, for code outside React. */
export function reviewRun(key: string): ReviewRun {
  return runs.get(key) ?? IDLE;
}

/**
 * Change the run of `key` and tell every pane that shows it. A run left
 * with nothing to show is dropped, so finished runs hold no pull request.
 */
export function updateReviewRun(key: string, patch: Partial<ReviewRun>): void {
  const next = { ...reviewRun(key), ...patch };
  const idle = Object.values(next).every((value) => value === null);
  if (idle) runs.delete(key);
  else runs.set(key, next);
  for (const callback of subscribers) callback();
}

/**
 * Forget the run of `key`: its messages, trust review and worktree, such
 * as once its pull request is merged or closed. A run still going is kept.
 */
export function forgetReviewRun(key: string): void {
  if (!runs.has(key) || reviewRun(key).step !== null) return;
  runs.delete(key);
  for (const callback of subscribers) callback();
}

/** How many runs the store holds, for tests. */
export function reviewRunCountForTests(): number {
  return runs.size;
}

/** The run of `key`. Re-renders when it changes. */
export function useReviewRun(key: string): ReviewRun {
  return useSyncExternalStore(subscribe, () => reviewRun(key), () => reviewRun(key));
}

/** Test hook: forget every run. */
export function resetReviewStoreForTests(): void {
  runs.clear();
  for (const callback of subscribers) callback();
}
