import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { MemoryRecord } from "../../../../components/MemoryBrowser";
import type { McpConnectionStatus } from "../../../../components/McpConnectionBadge";
import type { DevServerStatus } from "../../../../plugins/dev-servers/types";
import type { Feature } from "../../../../plugins/build/Features";
import { checkErrorText } from "../../../workspace/projects/helpers";

/** How often the rail reads the dev server statuses while mounted. */
export const SERVER_POLL_MS = 5_000;

/** A value read from the backend: loading, loaded, or the reason it failed. */
export type Loaded<T> = { status: "loading" } | { status: "loaded"; value: T } | { status: "failed"; error: string };

const LOADING = { status: "loading" } as const;

/**
 * Read `load` when `key` changes, and again on `reload`. Only the latest
 * read may change state, so a slow earlier reply never replaces a newer one.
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
      if (request === latest.current) setState({ status: "loaded", value });
    } catch (e: unknown) {
      if (request === latest.current) setState({ status: "failed", error: checkErrorText(e) });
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

export function useProjectDocs(projectKey: string): Loaded<DocsIndex> {
  const [docs] = useLoaded(
    async () => JSON.parse(await invoke<string>("get_project_docs", { name: projectKey })) as DocsIndex,
    projectKey,
  );
  return docs;
}

export function useProjectMemoryRecord(projectKey: string): [Loaded<MemoryRecord>, () => Promise<void>] {
  return useLoaded(() => invoke<MemoryRecord>("get_project_memories", { project: projectKey }), projectKey);
}

/** The local connection status of every library MCP server. Reads no network. */
export function useMcpLocalStatus(projectKey: string): Loaded<Record<string, McpConnectionStatus>> {
  const [status] = useLoaded(
    () => invoke<Record<string, McpConnectionStatus>>("list_mcp_server_local_status"),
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
