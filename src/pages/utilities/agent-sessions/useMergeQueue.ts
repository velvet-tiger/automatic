import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { MoveTask } from "../../../lib/agentSessions";
import { MERGE_QUEUE_EVENT, parseMergeQueue, placeInQueue, type QueuedSession, type QueuePlace } from "./mergeQueue";

/** One session's side of its project's merge queue. */
export interface SessionMergeQueue {
  /** Where the session is in the queue. Null when it is not in it, or before the first read. */
  place: QueuePlace | null;
  /** The queue has been read, so a session with no `place` is not in it. */
  known: boolean;
  /** Why the queue could not be read or changed. Null when it was. */
  error: string | null;
  /** An add or a remove is running. */
  busy: boolean;
  /** Adds the session. With `archiveAfter`, its chat is archived once its branch is merged. `moveTask` is the ticked box that moves its task then. */
  add: (archiveAfter: boolean, moveTask?: MoveTask) => void;
  remove: () => void;
  /** Archives the chat of the queued session once its branch is merged. */
  archiveWhenDone: () => void;
}

/**
 * Session `sessionId`'s place in `project`'s merge queue, kept current
 * from the backend's events. While `enabled` is false it reads nothing and
 * keeps what it had. `onLeft` is called when the session leaves the queue,
 * so the bar can read its git step again.
 */
export function useMergeQueue(project: string, sessionId: string, enabled: boolean, onLeft: () => void): SessionMergeQueue {
  const [queue, setQueue] = useState<QueuedSession[] | null>(null);
  const [readError, setReadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Events can start reads close together. Only the newest one counts.
  const reads = useRef(0);

  const read = useCallback(async () => {
    const own = ++reads.current;
    try {
      const found = parseMergeQueue(await invoke<unknown>("session_merge_queue_list", { project }));
      if (own !== reads.current) return;
      setQueue(found);
      setReadError(null);
    } catch (e: unknown) {
      if (own !== reads.current) return;
      setReadError(`Could not read the merge queue: ${e instanceof Error ? e.message : String(e)}`);
    }
  }, [project]);

  useEffect(() => {
    if (!enabled) return;
    void read();
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen(MERGE_QUEUE_EVENT, () => void read())
      .then((fn) => {
        if (!subscribed) {
          fn();
          return;
        }
        unlisten = fn;
        // A change before this point sent no event here.
        void read();
      })
      .catch((e: unknown) => setReadError(`Could not listen for merge queue changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
      // A read still running must not set the state of a closed bar.
      reads.current += 1;
    };
  }, [enabled, read]);

  const place = queue === null ? null : placeInQueue(queue, sessionId);
  const queued = place !== null;
  const wasQueued = useRef(queued);
  useEffect(() => {
    if (wasQueued.current && !queued) onLeft();
    wasQueued.current = queued;
  }, [queued, onLeft]);

  // An error is about the place the session had. "Being merged now" is
  // wrong once the merge is over.
  const placeKey = place === null ? null : `${place.position} ${place.merging}`;
  useEffect(() => setActionError(null), [placeKey]);

  const change = useCallback(
    async (request: () => Promise<unknown>) => {
      setBusy(true);
      setActionError(null);
      try {
        await request();
      } catch (e: unknown) {
        setActionError(String(e));
      }
      await read();
      setBusy(false);
    },
    [read],
  );
  const add = useCallback(
    (archiveAfter: boolean, moveTask?: MoveTask) =>
      void change(() => invoke("session_merge_queue_add", { project, session: sessionId, archiveAfter, ...(moveTask && { moveTask }) })),
    [change, project, sessionId],
  );
  const remove = useCallback(
    () => void change(() => invoke("session_merge_queue_remove", { project, session: sessionId })),
    [change, project, sessionId],
  );
  const archiveWhenDone = useCallback(
    () => void change(() => invoke("session_merge_queue_archive_when_done", { project, session: sessionId })),
    [change, project, sessionId],
  );

  return { place, known: queue !== null, error: actionError ?? readError, busy, add, remove, archiveWhenDone };
}
