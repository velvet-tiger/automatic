import { useEffect, useLayoutEffect, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent, type RefObject } from "react";

/** Pixels an arrow key moves a divider. */
const KEY_STEP = 16;

/** How wide a side pane may be, and where its width is saved. */
export interface PaneLimits {
  /** The localStorage key the width is saved under. */
  storageKey: string;
  /** The first width, in pixels. */
  initial: number;
  min: number;
  /** The widest the pane may be, as a share of the area it sits in. */
  maxShare: number;
  /** The side of the area the pane sits on. */
  side: "left" | "right";
}

/** A side pane's width and its divider's handlers. */
export interface PaneWidth {
  /** The width on screen, which is under the saved one while the area is too narrow for it. */
  width: number;
  onPointerDown: (e: ReactPointerEvent<HTMLDivElement>) => void;
  onKeyDown: (e: KeyboardEvent<HTMLDivElement>) => void;
}

/**
 * Keeps a pane's width between its minimum and its largest share of the
 * area. The minimum wins in an area too narrow for both.
 */
export function clampPaneWidth(width: number, areaWidth: number, { min, maxShare }: Pick<PaneLimits, "min" | "maxShare">): number {
  const max = Math.max(min, Math.floor(areaWidth * maxShare));
  return Math.round(Math.min(max, Math.max(min, width)));
}

/** The saved width, or the first width when none is saved or it is not a number. */
function savedWidth({ storageKey, initial }: PaneLimits): number {
  let raw: string | null = null;
  try {
    raw = localStorage.getItem(storageKey);
  } catch {
    // Storage can be unavailable; the first width applies.
  }
  const width = raw === null ? NaN : Number(raw);
  return Number.isFinite(width) ? width : initial;
}

/**
 * A side pane's width. Dragging its divider or the arrow keys change it, and
 * it is saved on this machine when it changes.
 *
 * @param areaRef the element the pane sits in, which limits its width
 */
export function usePaneWidth(areaRef: RefObject<HTMLElement | null>, limits: PaneLimits): PaneWidth {
  const [chosen, setChosen] = useState(() => savedWidth(limits));
  const [areaWidth, setAreaWidth] = useState(Infinity);
  const { storageKey, maxShare } = limits;
  const width = Math.min(chosen, Math.floor(areaWidth * maxShare));

  useLayoutEffect(() => {
    const area = areaRef.current;
    if (area === null) return;
    // Zero means the area is not laid out, so it limits nothing yet.
    const measure = () => setAreaWidth(area.clientWidth || Infinity);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(area);
    return () => observer.disconnect();
  }, [areaRef]);

  // Moving the divider right widens a left pane and narrows a right one.
  const direction = limits.side === "left" ? 1 : -1;
  const apply = (next: number) => setChosen(clampPaneWidth(next, areaWidth, limits));

  useEffect(() => {
    try {
      localStorage.setItem(storageKey, String(chosen));
    } catch {
      // Storage can be unavailable; the width still applies for this visit.
    }
  }, [storageKey, chosen]);

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startWidth = width;
    const move = (ev: PointerEvent) => apply(startWidth + direction * (ev.clientX - startX));
    const end = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", end);
      handle.removeEventListener("pointercancel", end);
      document.body.style.cursor = "";
    };
    document.body.style.cursor = "col-resize";
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "ArrowRight") apply(width + direction * KEY_STEP);
    else if (e.key === "ArrowLeft") apply(width - direction * KEY_STEP);
    else return;
    e.preventDefault();
  };

  return { width, onPointerDown, onKeyDown };
}

/** The line between a side pane and its neighbour, which resizes the pane. */
export function PaneDivider({ label, pane }: { label: string; pane: PaneWidth }) {
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={pane.width}
      tabIndex={0}
      onPointerDown={pane.onPointerDown}
      onKeyDown={pane.onKeyDown}
      className="group w-4 shrink-0 flex justify-center cursor-col-resize touch-none focus:outline-none"
    >
      <span className="w-px h-full bg-transparent group-hover:bg-brand/50 group-focus-visible:bg-brand/70 transition-colors" />
    </div>
  );
}
