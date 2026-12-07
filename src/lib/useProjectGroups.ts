import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { loadProjectSummaries, projectKeyOf } from "./projectIdentity";
import type { ProjectSummary } from "../pages/workspace/projects/types";

/** A project group as a sidebar shows it. */
export interface SidebarGroup {
  name: string;
  /** Member project local_keys that a registered project still has. */
  projects: string[];
}

/** The registered projects and their groups, as the sidebars list them. */
export interface ProjectGroupsState {
  /** Project summaries, sorted by display name. */
  summaries: ProjectSummary[];
  /** The same projects' keys, in the same order. */
  projects: string[];
  /** Groups sorted by name. */
  groups: SidebarGroup[];
  /** Read the projects and groups again. */
  reload: () => Promise<void>;
}

/** Window events after which the project and group lists are read again. */
const RELOAD_EVENTS = ["groups-updated", "project-removed", "project-added", "project-updated"] as const;

/**
 * Loads the registered projects and the project groups, and reloads them
 * when another part of the app reports a project or group change.
 * A load failure leaves the previous lists in place.
 */
export function useProjectGroups(): ProjectGroupsState {
  const [summaries, setSummaries] = useState<ProjectSummary[]>([]);
  const [projects, setProjects] = useState<string[]>([]);
  const [groups, setGroups] = useState<SidebarGroup[]>([]);

  const reload = useCallback(async () => {
    try {
      const loadedSummaries = await loadProjectSummaries();
      const sorted = [...loadedSummaries].sort((a, b) => a.name.localeCompare(b.name));
      const sortedKeys = sorted.map(projectKeyOf);
      setSummaries(sorted);
      setProjects(sortedKeys);

      const groupNames: string[] = await invoke("list_groups");
      const known = new Set(sortedKeys);
      const loaded: SidebarGroup[] = [];
      for (const name of groupNames.sort((a, b) => a.localeCompare(b))) {
        try {
          const raw: string = await invoke("read_group", { name });
          const g = JSON.parse(raw) as { name: string; projects?: string[] };
          // Members are local_keys. A value no registered project has (a
          // deleted project) has no row to show, so it is left out here;
          // the group file keeps it until the group is edited elsewhere.
          loaded.push({
            name: g.name,
            projects: (g.projects ?? []).filter((member) => known.has(member)),
          });
        } catch (err) {
          // One unreadable group file should not hide the others.
          console.warn(`[project-groups] could not read group ${name}`, err);
        }
      }
      setGroups(loaded);
    } catch (err) {
      // The sidebar keeps its last lists; the pages show their own errors.
      console.warn("[project-groups] could not load projects and groups", err);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    const handler = () => void reload();
    for (const name of RELOAD_EVENTS) window.addEventListener(name, handler);
    return () => {
      for (const name of RELOAD_EVENTS) window.removeEventListener(name, handler);
    };
  }, [reload]);

  return { summaries, projects, groups, reload };
}
