/**
 * The last Next Step each session's git check found, kept in memory so
 * the bar shows at once when the user opens a chat. The app reads a
 * session's step ahead of time when its turn ends, and the open chat
 * checks again and keeps what it finds. The open chat shows the kept step
 * and hears of each change, so it does not matter which read found it.
 *
 * Each read gets a number as it starts. A read keeps its step only when
 * no later read has kept one and the step was not forgotten after it
 * started, so a slow read cannot bring back an old state.
 */
import { invoke } from "@tauri-apps/api/core";
import { parseNextStep, stepAfterMerge, type NextStep } from "./nextStep";

/** The kept step for each session, with the number of the read that found it. */
const kept = new Map<string, { step: NextStep; read: number }>();
/** For each session, the read number current when its step was last forgotten. */
const forgotten = new Map<string, number>();
let reads = 0;
/** Called after any session's kept step changes. */
const listeners = new Set<() => void>();

function announce(): void {
  for (const listener of [...listeners]) listener();
}

/** Call `listener` after any kept step changes. Returns a function that stops it. */
export function subscribeNextSteps(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The step last found for session `sessionId`, or `null` when none is kept. */
export function keptNextStep(sessionId: string): NextStep | null {
  return kept.get(sessionId)?.step ?? null;
}

/** Number a read of a session's step as it starts, for {@link keepNextStep}. */
export function startNextStepRead(): number {
  reads += 1;
  return reads;
}

/**
 * Keep `step`, found by read number `read`, for session `sessionId`. A step
 * equal to the kept one leaves the same object in place and tells no
 * listener, so a timed read that finds nothing new does not render the chat.
 */
export function keepNextStep(sessionId: string, step: NextStep, read: number): void {
  const current = kept.get(sessionId);
  if (current && current.read > read) return;
  if ((forgotten.get(sessionId) ?? 0) > read) return;
  if (current && JSON.stringify(current.step) === JSON.stringify(step)) {
    current.read = read;
    return;
  }
  kept.set(sessionId, { step, read });
  announce();
}

/**
 * Bring session `sessionId`'s kept step up to date with a merge of `branch`
 * into `into` that git has finished. A git read takes time, and until it
 * ends the bar would still offer the merge. Reads already running may have
 * seen the branch before the merge, so they cannot keep their step.
 */
export function noteMerged(sessionId: string, branch: string, into: string): void {
  const current = kept.get(sessionId);
  if (current) keepNextStep(sessionId, stepAfterMerge(current.step, branch, into), startNextStepRead());
  else forgetNextStep(sessionId);
}

/**
 * Forget session `sessionId`'s step, such as when a turn starts and its
 * work changes, or when the session is deleted. Reads already running
 * cannot keep their step afterwards.
 */
export function forgetNextStep(sessionId: string): void {
  const had = kept.delete(sessionId);
  forgotten.set(sessionId, startNextStepRead());
  if (had) announce();
}

/**
 * Read session `sessionId`'s step from git ahead of time and keep it.
 * This read saves nothing on the session; opening the chat does that.
 * A failure is logged, because the kept step only saves time.
 */
export async function peekNextStep(sessionId: string): Promise<void> {
  const read = startNextStepRead();
  try {
    const step = parseNextStep(await invoke<unknown>("agent_session_peek_next_step", { sessionId }));
    keepNextStep(sessionId, step, read);
  } catch (e: unknown) {
    console.warn("[agent-sessions] could not read the next step ahead of time", e);
  }
}
