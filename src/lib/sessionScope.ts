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
 * The keys of the projects in `scope`, read again when a project or group
 * changes. Null when `scope` is null (every project). An empty set until
 * the first read for the scope finishes. A failed read is logged and keeps
 * the last keys.
 */
export function useScopeProjectKeys(scope: SessionScope): ReadonlySet<string> | null {
  const [keys, setKeys] = useState<{ scope: string; keys: ReadonlySet<string> } | null>(null);

  useEffect(() => {
    if (scope === null) return;
    let cancelled = false;
    const reload = () => {
      loadProjectGroups()
        .then((loaded) => {
          if (!cancelled) setKeys({ scope, keys: scopeProjectKeys(scope, loaded) });
        })
        .catch((err: unknown) => console.warn(`[session-scope] could not read the projects of ${scope}`, err));
    };
    reload();
    for (const name of PROJECT_GROUP_RELOAD_EVENTS) window.addEventListener(name, reload);
    return () => {
      cancelled = true;
      for (const name of PROJECT_GROUP_RELOAD_EVENTS) window.removeEventListener(name, reload);
    };
  }, [scope]);

  if (scope === null) return null;
  return keys !== null && keys.scope === scope ? keys.keys : NO_PROJECTS;
}
