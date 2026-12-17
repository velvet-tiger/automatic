import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DriftReport, ProjectDriftState } from "./types";
import { driftChecked, driftCheckFailed } from "./helpers";
import { isSweepDue, msUntilSweepDue, projectsWithoutResult, resultsFor } from "./driftSweep";

/** Pause between two projects in a sweep, so a long list does not flood the backend. */
const PAUSE_BETWEEN_CHECKS_MS = 200;

/**
 * The last results and the time the last full sweep finished. Kept for the
 * life of the window, so opening the Workspace again shows the last answers
 * at once instead of "checking…", and the throttle holds across remounts.
 */
const cache: { results: Record<string, ProjectDriftState>; lastSweepAt: number | null } = {
  results: {},
  lastSweepAt: null,
};

/** Test support: forget every cached result and the last sweep time. */
export function clearDriftSweepCache(): void {
  cache.results = {};
  cache.lastSweepAt = null;
}

function withoutKey(
  results: Record<string, ProjectDriftState>,
  key: string,
): Record<string, ProjectDriftState> {
  if (!(key in results)) return results;
  const { [key]: _removed, ...rest } = results;
  return rest;
}

export interface DriftSweep {
  /** Drift state keyed by local_key. */
  driftByProject: Record<string, ProjectDriftState>;
  /** Writes results directly, for example after a sync or save. Not throttled. */
  setDriftByProject: Dispatch<SetStateAction<Record<string, ProjectDriftState>>>;
  /** True while a full sweep runs. */
  sweeping: boolean;
  /** Epoch milliseconds when the last full sweep finished, or null. */
  lastSweepAt: number | null;
  /** Checks every project now, ignoring the throttle. */
  refresh: () => void;
}

/**
 * Checks every project for drift, at most once every DRIFT_SWEEP_INTERVAL_MS
 * (VEL-505).
 *
 * - When `projects` loads or changes, a full sweep runs only if one is due.
 *   Otherwise only projects with no result yet are checked.
 * - While mounted, the next sweep is scheduled for when it falls due.
 * - `refresh` runs a full sweep at once.
 * - Projects in `readOnlyKeys` are never checked, and their results are
 *   dropped. The caller puts read-only and archived projects there, since
 *   neither is synced.
 *
 * Side effects: calls `check_project_drift` and writes the module cache.
 */
export function useDriftSweep(projects: string[], readOnlyKeys: ReadonlySet<string>): DriftSweep {
  const [driftByProject, setDriftByProject] = useState<Record<string, ProjectDriftState>>(
    () => cache.results,
  );
  const [lastSweepAt, setLastSweepAt] = useState<number | null>(() => cache.lastSweepAt);
  const [sweeping, setSweeping] = useState(false);

  const mounted = useRef(true);
  /** Bumped by each full sweep and on unmount, to stop the one before it. */
  const sweepGeneration = useRef(0);
  const sweepRunning = useRef(false);
  const latest = useRef({ projects, readOnlyKeys });

  useEffect(() => {
    latest.current = { projects, readOnlyKeys };
  }, [projects, readOnlyKeys]);

  useEffect(() => {
    cache.results = driftByProject;
  }, [driftByProject]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      sweepGeneration.current += 1;
      sweepRunning.current = false;
    };
  }, []);

  /** Checks `keys` one at a time. Returns true when every key was checked. */
  const checkProjects = useCallback(
    async (keys: string[], readOnly: ReadonlySet<string>, isCurrent: () => boolean): Promise<boolean> => {
      for (const key of keys) {
        if (!isCurrent()) return false;
        if (readOnly.has(key)) {
          setDriftByProject((prev) => withoutKey(prev, key));
          continue;
        }
        // A sync or save may write this project's result while the check
        // runs. That result is newer than the reply, so the reply is dropped.
        const before = cache.results[key];
        const write = (state: ProjectDriftState) =>
          setDriftByProject((prev) => (prev[key] === before ? { ...prev, [key]: state } : prev));
        try {
          const raw: string = await invoke("check_project_drift", { name: key });
          const report = JSON.parse(raw) as DriftReport;
          if (isCurrent()) write(driftChecked(report.drifted));
        } catch (e) {
          // The check could not run, so the last answer may be out of date.
          // Replace it with the failure: the card then says the check failed
          // and why, never "in sync".
          if (isCurrent()) write(driftCheckFailed(e));
        }
        await new Promise((res) => setTimeout(res, PAUSE_BETWEEN_CHECKS_MS));
      }
      return isCurrent();
    },
    [],
  );

  /** Checks every project. A newer sweep or an unmount stops it. */
  const sweepAll = useCallback(async (): Promise<void> => {
    const generation = ++sweepGeneration.current;
    const isCurrent = () => mounted.current && sweepGeneration.current === generation;
    const { projects: keys, readOnlyKeys: readOnly } = latest.current;
    sweepRunning.current = true;
    setSweeping(true);
    try {
      // Only a sweep that reached every project counts, so a stopped one
      // leaves the next sweep due. The interval runs from its end, so a
      // long sweep is never followed straight away by another.
      if (await checkProjects(keys, readOnly, isCurrent)) {
        const finishedAt = Date.now();
        cache.lastSweepAt = finishedAt;
        setLastSweepAt(finishedAt);
      }
    } finally {
      if (isCurrent()) {
        sweepRunning.current = false;
        setSweeping(false);
      }
    }
  }, [checkProjects]);

  // The list loaded or changed: sweep if due, else check only new projects.
  // The effect keys on content, since every list load makes new objects.
  const projectList = projects.join("\n");
  const readOnlyKeyList = [...readOnlyKeys].sort().join("\n");
  useEffect(() => {
    if (projects.length === 0) return;
    // Forget removed projects, so one added again under the same key is checked.
    const kept = resultsFor(cache.results, projects);
    if (kept !== cache.results) {
      cache.results = kept;
      setDriftByProject((prev) => resultsFor(prev, projects));
    }
    if (isSweepDue(cache.lastSweepAt, Date.now())) {
      void sweepAll();
      return;
    }
    for (const key of readOnlyKeys) setDriftByProject((prev) => withoutKey(prev, key));
    const missing = projectsWithoutResult(projects, cache.results, readOnlyKeys);
    if (missing.length > 0) void checkProjects(missing, readOnlyKeys, () => mounted.current);
    // `projectList` and `readOnlyKeyList` stand in for `projects` and
    // `readOnlyKeys`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectList, readOnlyKeyList, sweepAll, checkProjects]);

  // Schedule the next automatic sweep for when it falls due. Before the
  // first sweep finishes, the effect above starts sweeps instead.
  useEffect(() => {
    if (lastSweepAt === null) return;
    const timer = setTimeout(() => {
      if (sweepRunning.current || latest.current.projects.length === 0) return;
      void sweepAll();
    }, msUntilSweepDue(lastSweepAt, Date.now()));
    return () => clearTimeout(timer);
  }, [lastSweepAt, sweepAll]);

  const refresh = useCallback(() => {
    void sweepAll();
  }, [sweepAll]);

  return { driftByProject, setDriftByProject, sweeping, lastSweepAt, refresh };
}
