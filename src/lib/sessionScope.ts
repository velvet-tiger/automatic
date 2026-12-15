import { useEffect, useState } from "react";
import { PROJECT_GROUP_RELOAD_EVENTS, loadProjectGroups, type LoadedProjectGroups } from "./useProjectGroups";

/**
 * The scope of the Workspace's All sessions view, as the sidebar's group
 * filter names it: null for every project, a group name for that group's
 * projects, or `UNGROUPED_SCOPE` for the projects in no group.
 */
export type SessionScope = string | null;

/** The sidebar's Other Projects entry: projects in no group. It is not a group. */
export const UNGROUPED_SCOPE = "__ungrouped__";

/**
 * The keys of the projects in `scope`. A group that no longer exists has
 * no projects.
 *
 * @param scope a group name or `UNGROUPED_SCOPE`
 * @param loaded the registered projects and groups
 */
export function scopeProjectKeys(scope: string, loaded: LoadedProjectGroups): ReadonlySet<string> {
  if (scope === UNGROUPED_SCOPE) {
    const grouped = new Set(loaded.groups.flatMap((g) => g.projects));
    return new Set(loaded.projects.filter((key) => !grouped.has(key)));
  }
  return new Set(loaded.groups.find((g) => g.name === scope)?.projects ?? []);
}

const NO_PROJECTS: ReadonlySet<string> = new Set();

/**
 * What is known of a scope's projects: every project (no scope), not read
 * yet, read, or a failed first read. A failed read after a good one keeps
 * the keys it had and also carries the error.
 */
export type ScopeKeysState =
  | { status: "all" }
  | { status: "loading" }
  | { status: "ready"; keys: ReadonlySet<string>; error: string | null }
  | { status: "error"; error: string };

/**
 * The keys of the projects in `scope`, with their read state, read again
 * when a project or group changes. A failed read is logged too.
 */
export function useScopeProjectKeysState(scope: SessionScope): ScopeKeysState {
  const [read, setRead] = useState<{ scope: string; keys: ReadonlySet<string> | null; error: string | null } | null>(null);

  useEffect(() => {
    if (scope === null) return;
    let cancelled = false;
    const reload = () => {
      loadProjectGroups()
        .then((loaded) => {
          if (!cancelled) setRead({ scope, keys: scopeProjectKeys(scope, loaded), error: null });
        })
        .catch((err: unknown) => {
          console.warn(`[session-scope] could not read the projects of ${scope}`, err);
          if (cancelled) return;
          const error = `Could not read the projects of this group: ${String(err)}`;
          setRead((prev) => ({ scope, keys: prev !== null && prev.scope === scope ? prev.keys : null, error }));
        });
    };
    reload();
    for (const name of PROJECT_GROUP_RELOAD_EVENTS) window.addEventListener(name, reload);
    return () => {
      cancelled = true;
      for (const name of PROJECT_GROUP_RELOAD_EVENTS) window.removeEventListener(name, reload);
    };
  }, [scope]);

  if (scope === null) return { status: "all" };
  if (read === null || read.scope !== scope) return { status: "loading" };
  if (read.keys !== null) return { status: "ready", keys: read.keys, error: read.error };
  return read.error !== null ? { status: "error", error: read.error } : { status: "loading" };
}

/**
 * The keys of the projects in `scope`, read again when a project or group
 * changes. Null when `scope` is null (every project). An empty set until
 * the first read for the scope finishes, or when it fails. A failed later
 * read is logged and keeps the last keys.
 */
export function useScopeProjectKeys(scope: SessionScope): ReadonlySet<string> | null {
  const state = useScopeProjectKeysState(scope);
  if (state.status === "all") return null;
  return state.status === "ready" ? state.keys : NO_PROJECTS;
}
