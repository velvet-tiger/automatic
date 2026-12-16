import { useEffect, useMemo, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT, type SessionEventPayload, type SessionSummary } from "./agentSessions";

/** Running subagent ids by session id. */
export type RunningSubagents = ReadonlyMap<string, readonly string[]>;

/**
 * What live events said since the hook started listening. `status` holds
 * the latest word on each subagent of a session: true while it runs.
 * `exited` holds the sessions that exited while listening: their list
 * entries are stale, so only events count for them from then on.
 *
 * An event is never older than a list read that misses it: the read
 * either started before the event, or reflects it. So event words always
 * win over the list, including over a read that was in flight when the
 * event came.
 */
export interface LiveSubagents {
  status: ReadonlyMap<string, ReadonlyMap<string, boolean>>;
  exited: ReadonlySet<string>;
}

/** No events seen yet. */
export const NO_LIVE_SUBAGENTS: LiveSubagents = { status: new Map(), exited: new Set() };

/**
 * `live` after one session event. A subagent update records whether that
 * subagent runs. An exit forgets the session's subagents and marks it
 * exited. Other events return `live` itself, so React skips the render.
 */
export function applySubagentEvent(live: LiveSubagents, payload: SessionEventPayload): LiveSubagents {
  const { sessionId, event } = payload;
  if (event.type === "exited") {
    if (live.exited.has(sessionId) && !live.status.has(sessionId)) return live;
    const status = new Map(live.status);
    status.delete(sessionId);
    return { status, exited: new Set([...live.exited, sessionId]) };
  }
  if (event.type !== "subagentUpdated") return live;
  const running = event.status === "running";
  const known = live.status.get(sessionId);
  if (known?.get(event.subagentId) === running) return live;
  const status = new Map(live.status);
  status.set(sessionId, new Map(known ?? []).set(event.subagentId, running));
  return { status, exited: live.exited };
}

/**
 * Each running session's subagent ids, sorted: the list's
 * `runningSubagents`, with what live events said on top. Sessions that
 * are not running, or run none, are left out.
 */
export function runningSubagentsOf(sessions: readonly SessionSummary[], live: LiveSubagents): RunningSubagents {
  const out = new Map<string, readonly string[]>();
  for (const s of sessions) {
    if (!s.running) continue;
    const ids = new Set(live.exited.has(s.id) ? [] : (s.runningSubagents ?? []));
    for (const [id, running] of live.status.get(s.id) ?? []) {
      if (running) ids.add(id);
      else ids.delete(id);
    }
    if (ids.size > 0) out.set(s.id, [...ids].sort());
  }
  return out;
}

/**
 * The running subagents of each session, kept live. It reads the session
 * list's `runningSubagents` and lays `subagentUpdated` and `exited` events
 * over it, so the map's moons follow without reading the whole list on
 * every subagent update.
 */
export function useRunningSubagents(sessions: readonly SessionSummary[]): RunningSubagents {
  const [live, setLive] = useState<LiveSubagents>(NO_LIVE_SUBAGENTS);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      setLive((prev) => applySubagentEvent(prev, payload));
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => console.warn("[agent-map] could not listen for subagent updates", e));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, []);

  return useMemo(() => runningSubagentsOf(sessions, live), [sessions, live]);
}
