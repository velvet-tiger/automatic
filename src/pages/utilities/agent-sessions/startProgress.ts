import { uiText } from "../../../lib/i18n";
/**
 * The start-up steps of a new session, as the new session screen shows them
 * while the session starts. Pure state changes, so the screen only times
 * each call and applies the result. Times are milliseconds from `Date.now()`.
 */

export type StartStepId = "files" | "checkout" | "config" | "trust" | "start" | "send";

export type StartStepState = "pending" | "running" | "done" | "skipped" | "failed" | "waiting";

/** Where a start ended up: still going, waiting on the user, or stopped. */
export type StartOutcome = "running" | "waiting" | "failed" | "cancelled";

export interface StartStep {
  id: StartStepId;
  state: StartStepState;
  /** When the step began running. Null until then. */
  startedAt: number | null;
  /** When the step stopped running. Null while it runs or before. */
  endedAt: number | null;
  /** A word shown instead of the time, such as "none", "reused" or "trusted". */
  note: string | null;
  /** Why the step failed. */
  error: string | null;
  /** Problems the step reported that did not stop the start. */
  warnings: string[];
}

export interface StartProgress {
  steps: StartStep[];
  startedAt: number;
  /** When the start stopped, or began waiting on the user. Null while it runs. */
  endedAt: number | null;
  outcome: StartOutcome;
  /** The user asked to cancel. The running step finishes first. */
  cancelRequested: boolean;
  /** The worktree the session starts in, once checked out. */
  worktree: { folder: string; branch: string } | null;
}

/** Each step's name, and the words the header uses while it runs. */
export const START_STEPS: readonly { id: StartStepId; label: string; doing: string }[] = [
  { id: "files", get label() { return uiText("Check attached files"); }, doing: "Checking attached files" },
  { id: "checkout", get label() { return uiText("Check out files"); }, doing: "Checking out files" },
  { id: "config", get label() { return uiText("Copy agent config"); }, doing: "Copying agent config" },
  { id: "trust", get label() { return uiText("Check folder trust"); }, doing: "Checking folder trust" },
  { id: "start", get label() { return uiText("Start agent"); }, doing: "Starting agent" },
  { id: "send", get label() { return uiText("Send message"); }, doing: "Sending message" },
];

/** A start with every step pending, begun at `now`. */
export function newStartProgress(now: number): StartProgress {
  return {
    steps: START_STEPS.map(({ id }) => ({
      id,
      state: "pending",
      startedAt: null,
      endedAt: null,
      note: null,
      error: null,
      warnings: [],
    })),
    startedAt: now,
    endedAt: null,
    outcome: "running",
    cancelRequested: false,
    worktree: null,
  };
}

function withStep(progress: StartProgress, id: StartStepId, change: (step: StartStep) => StartStep): StartProgress {
  return { ...progress, steps: progress.steps.map((s) => (s.id === id ? change(s) : s)) };
}

/** Step `id` starts running at `now`. */
export function beginStep(progress: StartProgress, id: StartStepId, now: number): StartProgress {
  return withStep(progress, id, (s) => ({ ...s, state: "running", startedAt: now, endedAt: null, error: null }));
}

/** Step `id` finished at `now`, with `note` shown instead of its time when given. */
export function finishStep(
  progress: StartProgress,
  id: StartStepId,
  now: number,
  note: string | null = null,
  warnings: string[] = [],
): StartProgress {
  return withStep(progress, id, (s) => ({ ...s, state: "done", endedAt: now, note, warnings }));
}

/** Step `id` was not needed, for the reason `note`. */
export function skipStep(progress: StartProgress, id: StartStepId, note: string): StartProgress {
  return withStep(progress, id, (s) => ({ ...s, state: "skipped", startedAt: null, endedAt: null, note }));
}

/** Step `id` failed at `now` with `error`, which stops the start. */
export function failStep(progress: StartProgress, id: StartStepId, now: number, error: string): StartProgress {
  const failed = withStep(progress, id, (s) => ({ ...s, state: "failed", endedAt: now, error }));
  return { ...failed, outcome: "failed", endedAt: now };
}

/** Step `id` waits on the user from `now`. */
export function waitOnStep(progress: StartProgress, id: StartStepId, now: number): StartProgress {
  const waiting = withStep(progress, id, (s) => ({ ...s, state: "waiting", endedAt: now, note: "needs your review" }));
  return { ...waiting, outcome: "waiting", endedAt: now };
}

/** The user answered the step that was waiting. The start goes on. */
export function resumeStart(progress: StartProgress): StartProgress {
  return { ...progress, outcome: "running", endedAt: null };
}

/** The user asked to cancel. Takes effect when the running step finishes. */
export function requestCancel(progress: StartProgress): StartProgress {
  return { ...progress, cancelRequested: true };
}

/** Stop at `now`: every step not yet run, or waiting, shows "cancelled". */
export function cancelRemaining(progress: StartProgress, now: number): StartProgress {
  return {
    ...progress,
    steps: progress.steps.map((s) =>
      s.state === "pending" || s.state === "waiting" || s.state === "running"
        ? { ...s, state: "skipped", note: "cancelled", endedAt: s.endedAt ?? (s.startedAt === null ? null : now) }
        : s,
    ),
    outcome: "cancelled",
    endedAt: now,
  };
}

/** True while the user may cancel: the start runs and "Start agent" has not begun. */
export function canCancel(progress: StartProgress): boolean {
  const start = progress.steps.find((s) => s.id === "start");
  return progress.outcome === "running" && !progress.cancelRequested && start?.state === "pending";
}

/** How long a finished step took: milliseconds under a second, else seconds. */
export function formatStepTime(ms: number): string {
  const whole = Math.max(0, Math.round(ms));
  return whole < 1000 ? `${whole}ms` : formatSeconds(whole);
}

/** A running time in seconds, to a tenth. */
export function formatSeconds(ms: number): string {
  return `${(Math.max(0, ms) / 1000).toFixed(1)}s`;
}

/** The header's words, and the step it names, for `progress`. */
export function startHeadline(progress: StartProgress): { text: string; current: string | null } {
  switch (progress.outcome) {
    case "failed":
      return { text: "Session did not start", current: null };
    case "cancelled":
      return { text: "Start cancelled", current: null };
    case "waiting":
      return { text: "Starting session…", current: "Waiting for you" };
    case "running": {
      const running = progress.steps.find((s) => s.state === "running");
      const doing = START_STEPS.find((s) => s.id === running?.id)?.doing ?? null;
      return { text: progress.cancelRequested ? "Cancelling…" : "Starting session…", current: doing };
    }
  }
}

/** "1 file", "2 files", and the like. */
export function countOf(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}
