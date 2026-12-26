/**
 * The last Next Step each session's git check found, kept in memory so
 * the bar shows at once when the user opens a chat. The app reads a
 * session's step ahead of time when its turn ends, and the open chat
 * checks again and keeps what it finds. The bar shows the kept step and
 * follows its changes.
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
/** For each session, who to tell when its kept step changes. */
const listeners = new Map<string, Set<() => void>>();

/** Call `onChange` each time session `sessionId`'s kept step changes. Returns how to stop. */
export function watchNextStep(sessionId: string, onChange: () => void): () => void {
  const watching = listeners.get(sessionId) ?? new Set();
  listeners.set(sessionId, watching.add(onChange));
  return () => {
    watching.delete(onChange);
    if (watching.size === 0 && listeners.get(sessionId) === watching) listeners.delete(sessionId);
  };
}

function tellWatchers(sessionId: string): void {
  for (const onChange of [...(listeners.get(sessionId) ?? [])]) onChange();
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
 * Keep `step`, found by read number `read`, for session `sessionId`. An
 * equal step keeps the same object, so a timed read that finds nothing new
 * does not render the chat again.
 */
export function keepNextStep(sessionId: string, step: NextStep, read: number): void {
  const current = kept.get(sessionId);
  if (current && current.read > read) return;
  if ((forgotten.get(sessionId) ?? 0) > read) return;
  if (current && JSON.stringify(current.step) === JSON.stringify(step)) {
    kept.set(sessionId, { step: current.step, read });
    return;
  }
  kept.set(sessionId, { step, read });
  tellWatchers(sessionId);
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
  kept.delete(sessionId);
  forgotten.set(sessionId, startNextStepRead());
  tellWatchers(sessionId);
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
