import { useEffect, useMemo, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  AGENT_SESSION_EVENT,
  LIST_CHANGING_EVENTS,
  SESSIONS_CHANGED_EVENT,
  listSessions,
  type SessionEventPayload,
  type SessionSummary,
} from "../../../lib/agentSessions";
import { mergedRefresh } from "../../../lib/mergedRefresh";
import { ORCHESTRATOR_CHANGED_EVENT } from "../../../lib/orchestrators";
import { QUEUES_CHANGED_EVENT } from "../../../lib/queues";

/** The saved session list, or why it could not be read. */
export interface SessionListState {
  /** Null until the first read finishes, and while `enabled` is false. */
  sessions: SessionSummary[] | null;
  error: string | null;
}

/**
 * Read the saved agent sessions and keep them current from session events.
 *
 * Views outside a Sessions area use this, because the shared session state
 * only loads while a Sessions area is in front. When `enabled` is false it
 * reads nothing and listens for nothing.
 */
export function useSessionList(enabled: boolean): SessionListState {
  const [sessions, setSessions] = useState<SessionSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  // A burst of change events shares one follow-up read. See `mergedRefresh`.
  const refresh = useMemo(
    () =>
      mergedRefresh(async () => {
        try {
          setSessions(await listSessions());
          setError(null);
        } catch (e: unknown) {
          setError(`Could not list the sessions: ${String(e)}`);
        }
      }),
    [],
  );

  useEffect(() => {
    if (!enabled) return;
    void refresh();
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      if (LIST_CHANGING_EVENTS.has(payload.event.type)) void refresh();
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for session events: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [enabled, refresh]);

  // A change the backend made without a session event, such as an archive.
  useEffect(() => {
    if (!enabled) return;
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen(SESSIONS_CHANGED_EVENT, () => void refresh())
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for session changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [enabled, refresh]);

  // An orchestrator that is paused, turned off or deleted can no longer
  // answer the sessions that wait for it.
  useEffect(() => {
    if (!enabled) return;
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<string>(ORCHESTRATOR_CHANGED_EVENT, () => void refresh())
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for orchestrator changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [enabled, refresh]);

  // A queue that moves changes the place of every session that waits in it.
  useEffect(() => {
    if (!enabled) return;
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen(QUEUES_CHANGED_EVENT, () => void refresh())
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for queue changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [enabled, refresh]);

  return { sessions: enabled ? sessions : null, error: enabled ? error : null };
}
