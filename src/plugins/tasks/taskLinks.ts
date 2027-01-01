/** Linking a session to a task, and taking the last change back. In memory only: the engine keeps the link. */

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { TaskLink } from "../../lib/agentSessions";
import { setSessionTask } from "./api";

/** A change of a session's link that the user can undo. */
export interface LinkChange {
  sessionId: string;
  title: string;
  /** The link before the change, which Undo puts back. */
  from: TaskLink | null;
  to: TaskLink | null;
  undoing: boolean;
  /** Why the last Undo was refused. */
  error: string | null;
}

/** Only the newest change can be undone. */
let last: LinkChange | null = null;
/** A change the engine refused after the screen that asked for it had closed. */
let refused: { title: string; error: string } | null = null;
/**
 * The link the engine last confirmed. The session list on screen is read
 * again a moment after a change, so until then it holds an older link.
 */
let confirmed: { sessionId: string; link: TaskLink | null } | null = null;
/** Changes run one after another, so the engine gets them in the order the user made them. */
let queue: Promise<unknown> = Promise.resolve();
const subscribers = new Set<() => void>();

function setLast(next: LinkChange | null): void {
  last = next;
  refused = null;
  notify();
}

function notify(): void {
  for (const callback of subscribers) callback();
}

function inOrder<T>(run: () => Promise<T>): Promise<T> {
  const result = queue.then(run);
  queue = result.catch(() => {
    // Whoever asked for the change gets the error. The next change runs all the same.
  });
  return result;
}

async function setLink(sessionId: string, link: TaskLink | null): Promise<void> {
  // The engine can refuse after it saved the link, so a refusal confirms nothing.
  confirmed = confirmed?.sessionId === sessionId ? null : confirmed;
  await setSessionTask(sessionId, link);
  confirmed = { sessionId, link };
}

/** Link the session to `to` in place of `from`, the link on screen, or unlink it with null. Rejects, and changes nothing, when the engine refuses. */
export function changeLink({ id, title }: { id: string; title: string }, from: TaskLink | null, to: TaskLink | null): Promise<void> {
  return inOrder(async () => {
    const replaced = confirmed?.sessionId === id ? confirmed.link : from;
    await setLink(id, to);
    setLast({ sessionId: id, title, from: replaced, to, undoing: false, error: null });
  });
}

/** Put back the link the last change replaced. A refusal keeps the change, with the reason, so the user can try again. */
export async function undoLastLink(): Promise<void> {
  const change = last;
  if (change === null || change.undoing) return;
  const started = { ...change, undoing: true, error: null };
  setLast(started);
  try {
    await inOrder(async () => {
      // A change of the same session that was made before this Undo ran stands.
      const replaced = last !== started && last?.sessionId === change.sessionId;
      if (!replaced) await setLink(change.sessionId, change.from);
    });
    if (last === started) setLast(null);
  } catch (error: unknown) {
    if (last === started) setLast({ ...change, undoing: false, error: String(error) });
  }
}

/** Stop offering Undo, and forget a refusal. The session list holds the new link by now. */
export function forgetLastLink(): void {
  confirmed = null;
  setLast(null);
}

/** The change Undo would take back, or null. */
export function useLastLink(): LinkChange | null {
  return useSyncExternalStore(subscribe, () => last);
}

/** The refusal no screen was left to show, or null. */
export function useLostRefusal(): { title: string; error: string } | null {
  return useSyncExternalStore(subscribe, () => refused);
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

export interface LinkChanger {
  busy: boolean;
  /** Why the last change was refused. */
  error: string | null;
  /** Resolves to whether the link changed. */
  change: (to: TaskLink | null) => Promise<boolean>;
}

/** Changes one session's link from a screen, and keeps the reason of a refusal to show there. The toast shows it once that screen is gone. */
export function useLinkChange(session: { id: string; title: string }, from: TaskLink | null): LinkChanger {
  const { id, title } = session;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => void (mounted.current = false);
  }, []);
  const change = useCallback(
    async (to: TaskLink | null) => {
      setBusy(true);
      setError(null);
      try {
        await changeLink({ id, title }, from, to);
        return true;
      } catch (raised: unknown) {
        if (mounted.current) setError(String(raised));
        else {
          refused = { title, error: String(raised) };
          notify();
        }
        return false;
      } finally {
        if (mounted.current) setBusy(false);
      }
    },
    [id, title, from],
  );
  return { busy, error, change };
}
