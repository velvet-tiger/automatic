/**
 * The answers to session requests that are on their way to the backend.
 *
 * Starting a session can take a minute, and the user can open another chat
 * meanwhile. A module store keeps the answer by request id, so a card that
 * mounts again still shows that it is starting, and shows an error that
 * came back while it was away.
 */

import { useSyncExternalStore } from "react";
import type { SessionRequestAnswerKind } from "./agentSessions";

export interface SessionRequestAnswer {
  /** The answer being sent. Null: none. */
  sending: SessionRequestAnswerKind | null;
  /** Why the last answer failed. Null: it did not. */
  error: string | null;
  /** The error the transcript held when that answer was sent. A different
   * one there now is newer than `error`. */
  errorBefore: string | null;
}

const NONE: SessionRequestAnswer = { sending: null, error: null, errorBefore: null };

const answers = new Map<string, SessionRequestAnswer>();
const subscribers = new Set<() => void>();

function set(requestId: string, answer: SessionRequestAnswer): void {
  if (answer.sending === null && answer.error === null) answers.delete(requestId);
  else answers.set(requestId, answer);
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

/** The state of the user's answer to `requestId`. */
export function useSessionRequestAnswer(requestId: string): SessionRequestAnswer {
  const read = () => answers.get(requestId) ?? NONE;
  return useSyncExternalStore(subscribe, read, read);
}

/**
 * Send the answer to `requestId` with `send`, which rejects with why it
 * failed. `errorBefore` is the error the transcript holds now. Does nothing
 * while an answer to the same request is on its way.
 */
export async function sendSessionRequestAnswer(
  requestId: string,
  answer: SessionRequestAnswerKind,
  errorBefore: string | null,
  send: () => Promise<void>,
): Promise<void> {
  if (answers.get(requestId)?.sending) return;
  set(requestId, { sending: answer, error: null, errorBefore });
  try {
    await send();
    set(requestId, NONE);
  } catch (e: unknown) {
    set(requestId, { sending: null, error: e instanceof Error ? e.message : String(e), errorBefore });
  }
}
