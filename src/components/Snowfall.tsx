import { useEffect, useMemo, useRef, useState } from "react";
import { getStoredTheme, isChristmasTheme, onThemeChanged, type Theme } from "../lib/theme";

/** How long the snow lasts. The last second fades out (see `.snowfall` in App.css). */
export const SNOWFALL_DURATION_MS = 10_000;
const FLAKE_COUNT = 60;

interface Flake {
  left: number; // % of the window width
  size: number; // px
  delay: number; // s before the flake starts falling
  fall: number; // s to cross the window
  sway: number; // s for one side-to-side swing
  opacity: number;
}

/** Random flakes timed so every one has landed before the snow ends. */
function makeFlakes(count: number): Flake[] {
  return Array.from({ length: count }, () => ({
    left: Math.random() * 100,
    size: 3 + Math.random() * 5,
    delay: Math.random() * 3,
    fall: 4 + Math.random() * 3,
    sway: 2 + Math.random() * 2,
    opacity: 0.6 + Math.random() * 0.4,
  }));
}

function prefersReducedMotion(): boolean {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}

/**
 * Snow that falls for ten seconds when the user turns on a Christmas theme.
 *
 * It listens for theme changes the user makes. It does not run at startup, when
 * moving between the two Christmas themes, or when the OS asks for reduced
 * motion. Leaving the Christmas themes stops it. The overlay ignores the pointer.
 */
export function Snowfall() {
  // 0 means no snow. Each new run gets a new number, which restarts the timer and the flakes.
  const [run, setRun] = useState(0);
  const previous = useRef<Theme>(getStoredTheme());

  useEffect(
    () =>
      onThemeChanged((theme) => {
        const wasChristmas = isChristmasTheme(previous.current);
        previous.current = theme;
        if (!isChristmasTheme(theme)) {
          setRun(0);
        } else if (!wasChristmas && !prefersReducedMotion()) {
          setRun((r) => r + 1);
        }
      }),
    [],
  );

  useEffect(() => {
    if (run === 0) return;
    const timer = window.setTimeout(() => setRun(0), SNOWFALL_DURATION_MS);
    return () => window.clearTimeout(timer);
  }, [run]);

  const flakes = useMemo(() => (run === 0 ? [] : makeFlakes(FLAKE_COUNT)), [run]);

  if (run === 0) return null;

  return (
    <div key={run} className="snowfall" data-testid="snowfall" aria-hidden="true">
      {flakes.map((f, i) => (
        <span
          key={i}
          className="snowfall__flake"
          style={{
            left: `${f.left}%`,
            width: f.size,
            height: f.size,
            opacity: f.opacity,
            animationDuration: `${f.fall}s, ${f.sway}s`,
            animationDelay: `${f.delay}s, 0s`,
          }}
        />
      ))}
    </div>
  );
}
