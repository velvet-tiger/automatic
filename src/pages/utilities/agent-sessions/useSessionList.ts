import { useCallback, useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  AGENT_SESSION_EVENT,
  LIST_CHANGING_EVENTS,
  listSessions,
  type SessionEventPayload,
  type SessionSummary,
} from "../../../lib/agentSessions";

/** The saved session list, or why it could not be read. */
export interface SessionListState {
  /** Null until the first read finishes, and while `enabled` is false. */
  sessions: SessionSummary[] | null;
  error: string | null;
}

/**
 * Read the saved agent sessions and keep them current from session events.
 *
 * Pages outside the Workspace use this, because the shared Workspace state
 * only loads while the Workspace is in front. When `enabled` is false it
 * reads nothing and listens for nothing.
 */
export function useSessionList(enabled: boolean): SessionListState {
  const [sessions, setSessions] = useState<SessionSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setSessions(await listSessions());
      setError(null);
    } catch (e: unknown) {
      setError(`Could not list the sessions: ${String(e)}`);
    }
  }, []);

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

  return { sessions: enabled ? sessions : null, error: enabled ? error : null };
}
