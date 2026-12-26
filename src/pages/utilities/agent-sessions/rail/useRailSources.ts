import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { MemoryRecord } from "../../../../components/MemoryBrowser";
import type { McpConnectionStatus } from "../../../../components/McpConnectionBadge";
import type { DevServerStatus } from "../../../../plugins/dev-servers/types";
import { listProjectScripts, type ScriptList } from "../../../../plugins/scripts/types";
import type { Feature } from "../../../../plugins/build/Features";
import { checkErrorText } from "../../../workspace/projects/helpers";
import { gitStateFromReply, type ProjectGitState } from "../../../workspace/projects/editor/useProjectGitActivity";
import { parseDocsIndex } from "./parse";

/** How often the rail reads the dev server statuses while mounted. */
export const SERVER_POLL_MS = 5_000;

/**
 * A value read from the backend: loading, loaded, or the reason it failed.
 * A read that fails after one succeeded keeps the last value and sets
 * `error`, so a passing failure does not blank a panel.
 */
export type Loaded<T> =
  | { status: "loading" }
  | { status: "loaded"; value: T; error: string | null }
  | { status: "failed"; error: string };

const LOADING = { status: "loading" } as const;

/** The value of a read, or null when it has none yet. */
export function loadedValue<T>(state: Loaded<T>): T | null {
  return state.status === "loaded" ? state.value : null;
}

/**
 * Read `load` when `key` changes, and again on `reload`. `load` null turns
 * the read off. Only the latest read may change state, so a slow earlier
 * reply never replaces a newer one. Side effects: whatever `load` does.
 */
function useLoaded<T>(load: (() => Promise<T>) | null, key: string): [Loaded<T>, () => Promise<void>] {
  const [state, setState] = useState<Loaded<T>>(LOADING);
  const latest = useRef(0);
  const loadRef = useRef(load);
  loadRef.current = load;

  const reload = useCallback(async () => {
    const fn = loadRef.current;
    if (fn === null) return;
    const request = ++latest.current;
    try {
      const value = await fn();
      if (request === latest.current) setState({ status: "loaded", value, error: null });
    } catch (e: unknown) {
      if (request !== latest.current) return;
      const error = checkErrorText(e);
      setState((prev) => (prev.status === "loaded" ? { ...prev, error } : { status: "failed", error }));
    }
  }, []);

  const enabled = load !== null;
  useEffect(() => {
    setState(LOADING);
    if (enabled) void reload();
    return () => {
      // A reply for a key the hook no longer shows is dropped.
      latest.current += 1;
    };
  }, [key, enabled, reload]);

  return [state, reload];
}

/** `.automatic/docs.json` for the project, keyed by entry name. */
export type DocsIndex = Record<string, { path: string; summary?: string }>;

/** The project's notes, links and files, with a reload. Not read while `enabled` is false. */
export function useProjectDocs(projectKey: string, enabled: boolean): [Loaded<DocsIndex>, () => Promise<void>] {
  return useLoaded(
    enabled ? async () => parseDocsIndex(await invoke<string>("get_project_docs", { name: projectKey })) : null,
    projectKey,
  );
}

/** The project's Automatic memories, with a reload. Not read while `enabled` is false. */
export function useProjectMemoryRecord(projectKey: string, enabled: boolean): [Loaded<MemoryRecord>, () => Promise<void>] {
  return useLoaded(enabled ? () => invoke<MemoryRecord>("get_project_memories", { project: projectKey }) : null, projectKey);
}

/** The local connection status of every library MCP server. Reads no network. */
export function useMcpLocalStatus(projectKey: string, enabled: boolean): Loaded<Record<string, McpConnectionStatus>> {
  const [status] = useLoaded(
    enabled ? () => invoke<Record<string, McpConnectionStatus>>("list_mcp_server_local_status") : null,
    projectKey,
  );
  return status;
}

/** The project's Build features. Not read while `enabled` is false. */
export function useProjectFeatures(projectKey: string, enabled: boolean): [Loaded<Feature[]>, () => Promise<void>] {
  return useLoaded(
    enabled
      ? () => invoke<Feature[]>("list_features", { project: projectKey, state: null, includeArchived: false })
      : null,
    projectKey,
  );
}

/** The project's scripts, as `folder` defines them, with a reload. Not read while `enabled` is false. */
export function useProjectScripts(projectKey: string, folder: string | null, enabled: boolean): [Loaded<ScriptList>, () => Promise<void>] {
  return useLoaded(enabled ? () => listProjectScripts(projectKey, folder) : null, JSON.stringify([projectKey, folder]));
}

/**
 * The project's dev server statuses, read now and every SERVER_POLL_MS
 * while `enabled`. Not read while `enabled` is false.
 */
export function useDevServerStatuses(
  projectKey: string,
  enabled: boolean,
): [Loaded<DevServerStatus[]>, () => Promise<void>] {
  const [state, reload] = useLoaded(
    enabled ? () => invoke<DevServerStatus[]>("list_dev_server_statuses", { project: projectKey }) : null,
    projectKey,
  );
  useEffect(() => {
    if (!enabled) return;
    const timer = setInterval(() => void reload(), SERVER_POLL_MS);
    return () => clearInterval(timer);
  }, [enabled, reload]);
  return [state, reload];
}

/**
 * The git state of the worktree Automatic made for this session, read by
 * session id so the backend picks the folder. Read again when `refreshKey`
 * changes. Not read while `enabled` is false.
 */
export function useWorktreeGitActivity(sessionId: string, enabled: boolean, refreshKey: number): ProjectGitState {
  const [state, reload] = useLoaded(
    enabled
      ? async () => gitStateFromReply(await invoke<unknown>("agent_session_worktree_git_activity", { sessionId }))
      : null,
    sessionId,
  );
  useEffect(() => {
    if (refreshKey > 0) void reload();
  }, [refreshKey, reload]);
  if (state.status === "loading") return { status: "loading" };
  if (state.status === "failed") return { status: "failed", error: state.error };
  return state.value;
}
