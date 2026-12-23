import { useEffect, useState } from "react";

/**
 * A number that goes up whenever the Git area should read the repository
 * again: when the window gains focus, when the page becomes visible, and
 * every `intervalMs` while the page is visible. The interval stops while
 * the page is hidden. The area mounts this only while it shows, so it also
 * stops when the user leaves the area.
 *
 * @param intervalMs time between reads while the page is visible
 * @param enabled while false, nothing raises the tick and no timer runs
 * @returns the current tick, starting at 0
 */
export function useRefreshTick(intervalMs: number, enabled = true): number {
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (!enabled) return;
    const bump = () => setTick((t) => t + 1);
    let timer: ReturnType<typeof setInterval> | null = null;
    const start = () => {
      if (timer === null) timer = setInterval(bump, intervalMs);
    };
    const stop = () => {
      if (timer !== null) clearInterval(timer);
      timer = null;
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible") {
        bump();
        start();
      } else {
        stop();
      }
    };
    if (document.visibilityState === "visible") start();
    window.addEventListener("focus", bump);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      stop();
      window.removeEventListener("focus", bump);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [intervalMs, enabled]);

  return tick;
}
