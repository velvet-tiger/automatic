import { useEffect, useState } from "react";

const QUERY = "(prefers-reduced-motion: reduce)";

/** Whether the OS asks for reduced motion now. False where the browser cannot tell. */
function reducedMotionNow(): boolean {
  return window.matchMedia?.(QUERY).matches ?? false;
}

/**
 * Whether the OS asks for reduced motion, kept current when the user
 * changes the setting. Components that animate with SVG (SMIL) check this,
 * because a CSS media query cannot stop those animations.
 */
export function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(reducedMotionNow);
  useEffect(() => {
    const mq = window.matchMedia?.(QUERY);
    if (!mq) return;
    const handler = () => setReduced(mq.matches);
    mq.addEventListener("change", handler);
    return () => mq.removeEventListener("change", handler);
  }, []);
  return reduced;
}
