import { useEffect, useState } from "react";
import { clearTasks, refreshTasks, useProjectTasks } from "./tasksStore";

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

  useEffect(() => {
    if (until === null) return;
    const timer = setTimeout(
      () => {
        if (document.visibilityState === "visible") void refreshTasks(projectKey, { asked: false });
      },
      Math.max(until - Date.now(), 0) + AFTER_LIMIT_MS,
    );
    return () => clearTimeout(timer);
  }, [projectKey, until]);
}

/** Drops every list while the Tasks plugin is off. The areas, and their timers, are gone by then. */
export function useForgetTasksWhenOff(tasksEnabled: boolean): void {
  useEffect(() => {
    if (!tasksEnabled) clearTasks();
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
