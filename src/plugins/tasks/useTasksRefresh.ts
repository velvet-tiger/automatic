import { useCallback, useEffect, useState } from "react";
import type { SessionSummary } from "../../lib/agentSessions";
import { sessionsKey } from "./sessionLogic";
import { forgetStatusChanges } from "./statusChanges";
import { clearTasks, compareSessions, readStatuses, refreshTasks, useProjectTasks } from "./tasksStore";

/** How often the list is read while Tasks is showing. */
export const REFRESH_INTERVAL_MS = 60 * 1000;
/** Added to the end of a rate limit, so a timer that fires early is not refused again. */
const AFTER_LIMIT_MS = 1000;

/**
 * Keeps the project's tasks fresh while mounted: reads them now, every
 * minute, and when the window gets focus or comes back into view. A window
 * that is hidden reads nothing. After a rate limit it reads when that ends,
 * and after another tracker or key it reads at once.
 */
export function useTasksRefresh(projectKey: string): void {
  const { hold, epoch } = useProjectTasks(projectKey);
  const until = hold?.kind === "rate" ? hold.until : null;

  useEffect(() => void refreshTasks(projectKey, { asked: true }), [projectKey, epoch]);

  useEffect(() => {
    const check = () => {
      if (document.visibilityState === "visible") void refreshTasks(projectKey, { asked: false });
    };
    const timer = setInterval(check, REFRESH_INTERVAL_MS);
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, [projectKey]);

  const afterLimit = useCallback(() => {
    if (document.visibilityState === "visible") void refreshTasks(projectKey, { asked: false });
  }, [projectKey]);
  useAfterLimit(until, afterLimit);
}

/** Calls `read` once when a rate limit that ends at `until`, in ms since the epoch, is over. Null does nothing. */
export function useAfterLimit(until: number | null, read: () => void): void {
  useEffect(() => {
    if (until === null) return;
    const timer = setTimeout(read, Math.max(until - Date.now(), 0) + AFTER_LIMIT_MS);
    return () => clearTimeout(timer);
  }, [until, read]);
}

/**
 * Keeps the comparison of the project's tasks with its sessions fresh while
 * mounted: after each read of the list, and when a session's link, archive
 * state or work state changes. `sessions` null compares nothing.
 */
export function useComparison(projectKey: string, sessions: readonly SessionSummary[] | null): void {
  const { list, epoch } = useProjectTasks(projectKey);
  const readAt = list?.fetched_at ?? null;
  const seen = sessions === null ? null : sessionsKey(sessions);
  useEffect(() => {
    if (readAt !== null && seen !== null) void compareSessions(projectKey);
  }, [projectKey, epoch, readAt, seen]);
}

/**
 * Reads the teams' statuses while mounted, once for each tracker and key. It
 * waits for a first read of the tasks, so both never show the keychain dialog.
 * After a failure it tries again when `readAt`, the time of that read, changes,
 * and when a rate limit ends.
 */
export function useStatuses(projectKey: string, readAt: string | null): void {
  const { epoch, hold } = useProjectTasks(projectKey);
  const held = hold?.kind ?? null;
  useEffect(() => {
    if (readAt !== null) void readStatuses(projectKey);
  }, [projectKey, epoch, readAt, held]);
  const again = useCallback(() => void readStatuses(projectKey), [projectKey]);
  useAfterLimit(readAt !== null && hold?.kind === "rate" ? hold.until : null, again);
}

/** How long a comparison can run before the screen says so. Most are quicker, and a line that flashes each minute would move the list. */
const SLOW_MS = 1000;

/** Whether `running` has been true for over a second. */
export function useSlow(running: boolean): boolean {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!running) return;
    const timer = setTimeout(() => setSlow(true), SLOW_MS);
    return () => {
      clearTimeout(timer);
      setSlow(false);
    };
  }, [running]);
  return running && slow;
}

/** Drops every list, and the changes Undo could take back, while the Tasks plugin is off. The areas, and their timers, are gone by then. */
export function useForgetTasksWhenOff(tasksEnabled: boolean): void {
  useEffect(() => {
    if (tasksEnabled) return;
    clearTasks();
    forgetStatusChanges();
  }, [tasksEnabled]);
}

/** Renders again every `ms`, so ages such as "5 min ago" stay right. */
export function useTick(ms: number): void {
  const [, setTicks] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => setTicks((ticks) => ticks + 1), ms);
    return () => clearInterval(timer);
  }, [ms]);
}
