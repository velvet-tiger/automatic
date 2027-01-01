import { useEffect, useState } from "react";

/** The time now, in milliseconds since the epoch, read again every `tickMs`. */
export function useClock(tickMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), tickMs);
    return () => window.clearInterval(id);
  }, [tickMs]);
  return now;
}
