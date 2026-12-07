// Throttle rules for the Workspace drift sweep (VEL-505).
//
// The sweep runs `check_project_drift` for every project to fill the
// Synced / Drifted badges and the health bar. It used to run each time the
// Workspace opened and every minute after. It now runs at most once every
// DRIFT_SWEEP_INTERVAL_MS, and the Refresh button runs it on demand.

import type { ProjectDriftState } from "./types";

/** Shortest gap between two automatic sweeps of every project. */
export const DRIFT_SWEEP_INTERVAL_MS = 5 * 60_000;

/**
 * Milliseconds until the next automatic sweep is due, counted from when the
 * last one finished. Returns 0 when no sweep
 * has finished yet, or when the interval has already passed.
 * `lastSweepAt` and `now` are epoch milliseconds.
 */
export function msUntilSweepDue(
  lastSweepAt: number | null,
  now: number,
  interval: number = DRIFT_SWEEP_INTERVAL_MS,
): number {
  if (lastSweepAt === null) return 0;
  return Math.max(0, lastSweepAt + interval - now);
}

/** True when an automatic sweep may run now. `lastSweepAt` is when the last one finished. */
export function isSweepDue(
  lastSweepAt: number | null,
  now: number,
  interval: number = DRIFT_SWEEP_INTERVAL_MS,
): boolean {
  return msUntilSweepDue(lastSweepAt, now, interval) === 0;
}

/**
 * Projects that have no result yet and are not read-only, in list order.
 * Between sweeps only these are checked, so a newly added project gets a
 * badge without waiting for the next sweep.
 */
export function projectsWithoutResult(
  projects: readonly string[],
  results: Readonly<Record<string, ProjectDriftState>>,
  readOnlyKeys: ReadonlySet<string>,
): string[] {
  return projects.filter((key) => !(key in results) && !readOnlyKeys.has(key));
}

/**
 * `results` without entries for projects no longer in `projects`. Returns the
 * same object when nothing was removed.
 */
export function resultsFor(
  results: Record<string, ProjectDriftState>,
  projects: readonly string[],
): Record<string, ProjectDriftState> {
  const keep = new Set(projects);
  const stale = Object.keys(results).filter((key) => !keep.has(key));
  if (stale.length === 0) return results;
  const kept = { ...results };
  for (const key of stale) delete kept[key];
  return kept;
}
