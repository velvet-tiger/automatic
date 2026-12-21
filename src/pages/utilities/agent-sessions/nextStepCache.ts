/**
 * The last Next Step each session's git check found, kept in memory so
 * the bar shows at once when the user opens a chat. The app reads a
 * session's step ahead of time when its turn ends, and the open chat
 * checks again and keeps what it finds.
 *
 * Each read gets a number as it starts. A read keeps its step only when
 * no later read has kept one and the step was not forgotten after it
 * started, so a slow read cannot bring back an old state.
 */
import { invoke } from "@tauri-apps/api/core";
import { parseNextStep, type NextStep } from "./nextStep";

/** The kept step for each session, with the number of the read that found it. */
const kept = new Map<string, { step: NextStep; read: number }>();
/** For each session, the read number current when its step was last forgotten. */
const forgotten = new Map<string, number>();
let reads = 0;

/** The step last found for session `sessionId`, or `null` when none is kept. */
export function keptNextStep(sessionId: string): NextStep | null {
  return kept.get(sessionId)?.step ?? null;
}

/** Number a read of a session's step as it starts, for {@link keepNextStep}. */
export function startNextStepRead(): number {
  reads += 1;
  return reads;
}

/** Keep `step`, found by read number `read`, for session `sessionId`. */
export function keepNextStep(sessionId: string, step: NextStep, read: number): void {
  const current = kept.get(sessionId);
  if (current && current.read > read) return;
  if ((forgotten.get(sessionId) ?? 0) > read) return;
  kept.set(sessionId, { step, read });
}

/**
 * Forget session `sessionId`'s step, such as when a turn starts and its
 * work changes, or when the session is deleted. Reads already running
 * cannot keep their step afterwards.
 */
export function forgetNextStep(sessionId: string): void {
  kept.delete(sessionId);
  forgotten.set(sessionId, startNextStepRead());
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
