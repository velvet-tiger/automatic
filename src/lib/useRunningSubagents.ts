import { useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT, type SessionEventPayload, type SessionSummary } from "./agentSessions";

/** Running subagent ids by session id. */
export type RunningSubagents = ReadonlyMap<string, readonly string[]>;

/**
 * Each running session's subagent ids as the session list last reported
 * them. Sessions that are not running, or run none, are left out.
 */
export function seedRunningSubagents(sessions: readonly SessionSummary[]): RunningSubagents {
  const out = new Map<string, readonly string[]>();
  for (const s of sessions) {
    const ids = s.runningSubagents ?? [];
    if (s.running && ids.length > 0) out.set(s.id, [...ids].sort());
  }
  return out;
}

/**
 * `current` after one session event. A subagent update that says running
 * adds its id; any other status removes it. An exit ends every subagent of
 * the session. Other events change nothing and return `current` itself, so
 * React skips the render.
 */
export function applySubagentEvent(current: RunningSubagents, payload: SessionEventPayload): RunningSubagents {
  const { sessionId, event } = payload;
  if (event.type === "exited") {
    if (!current.has(sessionId)) return current;
    const next = new Map(current);
    next.delete(sessionId);
    return next;
  }
  if (event.type !== "subagentUpdated") return current;
  const ids = current.get(sessionId) ?? [];
  const has = ids.includes(event.subagentId);
  const running = event.status === "running";
  if (running === has) return current;
  const nextIds = running ? [...ids, event.subagentId].sort() : ids.filter((id) => id !== event.subagentId);
  const next = new Map(current);
  if (nextIds.length > 0) next.set(sessionId, nextIds);
  else next.delete(sessionId);
  return next;
}

/**
 * The running subagents of each session, kept live. It starts from the
 * session list's `runningSubagents` and starts again from it whenever the
 * list is read again. In between, `subagentUpdated` and `exited` events
 * move it on, so the map's moons follow without reading the whole list on
 * every subagent update.
 */
export function useRunningSubagents(sessions: readonly SessionSummary[]): RunningSubagents {
  const [state, setState] = useState<RunningSubagents>(() => seedRunningSubagents(sessions));

  useEffect(() => {
    setState(seedRunningSubagents(sessions));
  }, [sessions]);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      setState((prev) => applySubagentEvent(prev, payload));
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

  return state;
}
