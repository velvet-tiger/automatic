import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  MCP_CONNECTION_STATUS_DONE_EVENT,
  MCP_CONNECTION_STATUS_EVENT,
  mergeLiveStatus,
  type McpConnectionStatus,
  type McpConnectionStatusDoneEvent,
  type McpConnectionStatusEvent,
} from "../components/McpConnectionBadge";

/** What `check_mcp_server_connections` returns at once: every cached live
 *  result, the servers a background check is now probing, and the id of the
 *  run that probes them (null when none is). */
interface McpConnectionCheck {
  statuses: Record<string, McpConnectionStatus>;
  checking: string[];
  run_id: number | null;
}

/** Live connection results by server name, and ways to ask for new ones. */
export interface McpConnectionChecks {
  liveStatus: Record<string, McpConnectionStatus>;
  /** Servers a live check is probing now. */
  checkingNames: ReadonlySet<string>;
  /** Show the cached live results, and start a background check of what is
   *  missing or stale, or of every remote server when `force` is set. */
  check: (force: boolean) => Promise<void>;
  /** Check what changed. Does nothing before the first check, which covers it. */
  recheck: () => Promise<void>;
}

/**
 * Live connection checks run in the background and report one server at a
 * time. While `enabled`, this subscribes to the results, then asks for a
 * check, so no result is missed. `onError` must keep its identity.
 */
export function useMcpConnectionChecks(onError: (message: string) => void, enabled = true): McpConnectionChecks {
  const [liveStatus, setLiveStatus] = useState<Record<string, McpConnectionStatus>>({});
  // Servers a live check is probing now, by the id of the run probing them.
  // A run's done event clears only its own servers.
  const [checkingRuns, setCheckingRuns] = useState<Record<number, string[]>>({});
  // Runs whose done event has arrived. A check request can return after its
  // run ended, and its servers must not then wait for a done that came first.
  const finishedRuns = useRef<Set<number>>(new Set());
  // Set once the status events are subscribed. A check started before then
  // could finish unheard.
  const listening = useRef(false);
  // Changes with each subscription. A reply asked for under an earlier one
  // names a run whose done event may have gone unheard.
  const subscription = useRef(0);

  const check = useCallback(
    async (force: boolean) => {
      try {
        const askedUnder = subscription.current;
        const requestedAt = Math.floor(Date.now() / 1000);
        const result = await invoke<McpConnectionCheck>("check_mcp_server_connections", { force });
        setLiveStatus((prev) => mergeLiveStatus(prev, result.statuses, requestedAt));
        const runId = result.run_id;
        if (subscription.current !== askedUnder) return;
        if (runId !== null && result.checking.length > 0 && !finishedRuns.current.has(runId)) {
          setCheckingRuns((prev) => ({
            ...prev,
            [runId]: [...new Set([...(prev[runId] ?? []), ...result.checking])],
          }));
        }
      } catch (err: unknown) {
        onError(`Failed to check server connections: ${err}`);
      }
    },
    [onError],
  );

  useEffect(() => {
    if (!enabled) return;
    let active = true;
    const unlisteners: UnlistenFn[] = [];
    const subscribe = async () => {
      const onStatus = await listen<McpConnectionStatusEvent>(MCP_CONNECTION_STATUS_EVENT, ({ payload }) => {
        setLiveStatus((prev) => ({ ...prev, [payload.name]: payload.result }));
        setCheckingRuns((prev) => {
          const next: Record<number, string[]> = {};
          for (const [runId, names] of Object.entries(prev)) {
            next[Number(runId)] = names.filter((name) => name !== payload.name);
          }
          return next;
        });
      });
      const onDone = await listen<McpConnectionStatusDoneEvent>(MCP_CONNECTION_STATUS_DONE_EVENT, ({ payload }) => {
        finishedRuns.current.add(payload.run_id);
        setCheckingRuns((prev) => {
          const next = { ...prev };
          delete next[payload.run_id];
          return next;
        });
      });
      unlisteners.push(onStatus, onDone);
      if (!active) {
        unlisteners.forEach((unlisten) => unlisten());
        return;
      }
      listening.current = true;
      await check(false);
    };
    subscribe().catch((err: unknown) => onError(`Failed to check server connections: ${err}`));
    return () => {
      active = false;
      listening.current = false;
      subscription.current++;
      setCheckingRuns({});
      unlisteners.forEach((unlisten) => unlisten());
    };
  }, [enabled, check, onError]);

  const recheck = useCallback(async () => {
    if (listening.current) await check(false);
  }, [check]);

  const checkingNames = useMemo(() => new Set(Object.values(checkingRuns).flat()), [checkingRuns]);

  return { liveStatus, checkingNames, check, recheck };
}
