import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type RefObject } from "react";

/**
 * Pan and zoom for a drawing shown 1:1 inside a fixed viewport. A view
 * maps a drawing point p to the screen point p * k + (x, y), in CSS pixels
 * from the viewport's top left. The pure helpers below hold the maths;
 * `usePanZoom` wires them to pointer, wheel and key input.
 */

/** Where the drawing sits in the viewport, and its scale. */
export interface View {
  x: number;
  y: number;
  k: number;
}

/** A width and height in CSS pixels. */
export interface Size {
  w: number;
  h: number;
}

/** The smallest and largest zoom. */
export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 2;
/** How much one press of zoom in or zoom out changes the scale. */
export const ZOOM_STEP = 1.2;
/** How far the pointer must move before a press becomes a drag, in CSS pixels. */
export const DRAG_THRESHOLD = 4;
/** The margin Fit leaves around the drawing, in CSS pixels. */
const FIT_MARGIN = 16;

/** `k` kept between MIN_ZOOM and MAX_ZOOM. */
export function clampZoom(k: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, k));
}

/**
 * `view` zoomed to scale `k` (clamped) around the screen point `at`: the
 * drawing point under `at` stays under it.
 */
export function zoomAt(view: View, k: number, at: { x: number; y: number }): View {
  const next = clampZoom(k);
  const wx = (at.x - view.x) / view.k;
  const wy = (at.y - view.y) / view.k;
  return { x: at.x - wx * next, y: at.y - wy * next, k: next };
}

/** `view` moved by (dx, dy) screen pixels. */
export function panBy(view: View, dx: number, dy: number): View {
  return { x: view.x + dx, y: view.y + dy, k: view.k };
}

/** The view at 100%: the drawing centred across the viewport and aligned to its top. */
export function initialView(content: Size, viewport: Size): View {
  return { x: (viewport.w - content.w) / 2, y: 0, k: 1 };
}

/** The view that fits the whole drawing in the viewport with a small margin, centred. */
export function fitView(content: Size, viewport: Size): View {
  if (content.w <= 0 || content.h <= 0) return initialView(content, viewport);
  const k = clampZoom(Math.min((viewport.w - 2 * FIT_MARGIN) / content.w, (viewport.h - 2 * FIT_MARGIN) / content.h));
  return { x: (viewport.w - content.w * k) / 2, y: (viewport.h - content.h * k) / 2, k };
}

/**
 * `view` panned so the drawing point `p` sits at the viewport's centre,
 * when `p` lies outside the viewport less `margin`. Otherwise `view` itself.
 */
export function bringIntoView(view: View, p: { x: number; y: number }, viewport: Size, margin = 48): View {
  const sx = p.x * view.k + view.x;
  const sy = p.y * view.k + view.y;
  const inside = sx >= margin && sx <= viewport.w - margin && sy >= margin && sy <= viewport.h - margin;
  if (inside) return view;
  return { x: viewport.w / 2 - p.x * view.k, y: viewport.h / 2 - p.y * view.k, k: view.k };
}

/**
 * WebKit's pinch event. WKWebView, which runs the macOS app, reports a
 * trackpad pinch as gesturestart, gesturechange and gestureend with a
 * scale since the start, not as wheel events with ctrlKey.
 */
interface GestureEvent extends UIEvent {
  scale: number;
  clientX: number;
  clientY: number;
}

/** Whether `e` is a WebKit gesture event. */
function isGestureEvent(e: Event): e is GestureEvent {
  return "scale" in e && typeof e.scale === "number" && "clientX" in e && typeof e.clientX === "number";
}

/** The scale change for one wheel event that zooms, from its vertical delta. */
export function wheelZoomFactor(deltaY: number): number {
  return Math.exp(-deltaY * 0.01);
}

/** What `usePanZoom` gives the viewport element and the controls. */
export interface PanZoom {
  view: View;
  /** Attach to the viewport element. */
  ref: RefObject<HTMLDivElement | null>;
  /** Spread onto the viewport element. */
  handlers: {
    onPointerDown: (e: PointerEvent<HTMLDivElement>) => void;
    onPointerMove: (e: PointerEvent<HTMLDivElement>) => void;
    onPointerUp: (e: PointerEvent<HTMLDivElement>) => void;
    onPointerCancel: (e: PointerEvent<HTMLDivElement>) => void;
    onClickCapture: (e: MouseEvent<HTMLDivElement>) => void;
    onKeyDown: (e: KeyboardEvent<HTMLDivElement>) => void;
  };
  zoomIn: () => void;
  zoomOut: () => void;
  /** Back to 100%, centred and top-aligned. */
  reset: () => void;
  /** Fit the whole drawing in the viewport. */
  fit: () => void;
  /** Pan so the drawing point `p` is in view, when it is not. */
  reveal: (p: { x: number; y: number }) => void;
}

/** The viewport element's size now. */
function sizeOf(el: HTMLElement | null): Size {
  const rect = el?.getBoundingClientRect();
  return { w: rect?.width ?? 0, h: rect?.height ?? 0 };
}

/**
 * Pan and zoom a drawing of size `content` inside the element `ref` is
 * attached to. A drag pans; a press that moves less than DRAG_THRESHOLD is
 * a click, and a drag's click is swallowed so it does not select or clear
 * anything. The wheel and two-finger scroll pan. Pinch (WebKit gesture
 * events, or a wheel event with ctrlKey elsewhere) or Cmd with the wheel
 * zooms at the pointer. The viewport never scrolls natively, so focusing
 * a node off screen cannot move the drawing out of step with the view. With the viewport
 * focused, + and - zoom and 0 resets. The view starts at 100%, centred and
 * top-aligned, once the viewport has a size. Changes are never animated.
 */
export function usePanZoom(content: Size): PanZoom {
  const ref = useRef<HTMLDivElement | null>(null);
  const [view, setView] = useState<View>({ x: 0, y: 0, k: 1 });
  const placed = useRef(false);
  const press = useRef<{ id: number; x: number; y: number; dragging: boolean } | null>(null);
  const dragged = useRef(false);
  const contentRef = useRef(content);
  contentRef.current = content;

  const viewRef = useRef(view);
  viewRef.current = view;

  // Place the drawing once the viewport has a size: now, or when a resize first gives it one.
  useLayoutEffect(() => {
    const el = ref.current;
    if (placed.current || !el) return;
    const place = (): boolean => {
      const size = sizeOf(el);
      if (size.w === 0) return false;
      placed.current = true;
      setView(initialView(contentRef.current, size));
      return true;
    };
    if (place() || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (place()) observer.disconnect();
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [content]);

  const zoomBy = useCallback((factor: number) => {
    const size = sizeOf(ref.current);
    setView((v) => zoomAt(v, v.k * factor, { x: size.w / 2, y: size.h / 2 }));
  }, []);
  const zoomIn = useCallback(() => zoomBy(ZOOM_STEP), [zoomBy]);
  const zoomOut = useCallback(() => zoomBy(1 / ZOOM_STEP), [zoomBy]);
  const reset = useCallback(() => setView(initialView(contentRef.current, sizeOf(ref.current))), []);
  const fit = useCallback(() => setView(fitView(contentRef.current, sizeOf(ref.current))), []);
  const reveal = useCallback((p: { x: number; y: number }) => setView((v) => bringIntoView(v, p, sizeOf(ref.current))), []);

  // React registers wheel listeners as passive, so preventDefault needs a native listener.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // While a WebKit pinch runs, its gesture events zoom; a ctrl+wheel the engine also sends would zoom twice.
    let gesture: { startK: number } | null = null;
    const pointIn = (e: { clientX: number; clientY: number }) => {
      const rect = el.getBoundingClientRect();
      return { x: e.clientX - rect.left, y: e.clientY - rect.top };
    };
    const onGestureStart = (e: Event) => {
      e.preventDefault();
      gesture = { startK: viewRef.current.k };
    };
    const onGestureChange = (e: Event) => {
      e.preventDefault();
      if (gesture === null || !isGestureEvent(e)) return;
      const startK = gesture.startK;
      const at = pointIn(e);
      setView((v) => zoomAt(v, startK * e.scale, at));
    };
    const onGestureEnd = (e: Event) => {
      e.preventDefault();
      gesture = null;
    };
    const onScroll = () => {
      el.scrollTop = 0;
      el.scrollLeft = 0;
    };
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      if (gesture !== null) return;
      if (e.ctrlKey || e.metaKey) {
        const at = pointIn(e);
        setView((v) => zoomAt(v, v.k * wheelZoomFactor(e.deltaY), at));
      } else {
        setView((v) => panBy(v, -e.deltaX, -e.deltaY));
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("gesturestart", onGestureStart, { passive: false });
    el.addEventListener("gesturechange", onGestureChange, { passive: false });
    el.addEventListener("gestureend", onGestureEnd, { passive: false });
    el.addEventListener("scroll", onScroll);
    return () => {
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("gesturestart", onGestureStart);
      el.removeEventListener("gesturechange", onGestureChange);
      el.removeEventListener("gestureend", onGestureEnd);
      el.removeEventListener("scroll", onScroll);
    };
  }, []);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    dragged.current = false;
    press.current = { id: e.pointerId, x: e.clientX, y: e.clientY, dragging: false };
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const p = press.current;
    if (!p || p.id !== e.pointerId) return;
    const dx = e.clientX - p.x;
    const dy = e.clientY - p.y;
    if (!p.dragging) {
      if (Math.hypot(dx, dy) < DRAG_THRESHOLD) return;
      p.dragging = true;
      // Capture only once it is a drag: capturing on press would send the click to the viewport, not the node.
      e.currentTarget.setPointerCapture?.(e.pointerId);
    }
    p.x = e.clientX;
    p.y = e.clientY;
    setView((v) => panBy(v, dx, dy));
  };
  const endPress = (e: PointerEvent<HTMLDivElement>) => {
    const p = press.current;
    if (!p || p.id !== e.pointerId) return;
    dragged.current = p.dragging;
    press.current = null;
    if (p.dragging && e.currentTarget.hasPointerCapture?.(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
  };
  const onClickCapture = (e: MouseEvent<HTMLDivElement>) => {
    if (!dragged.current) return;
    // The click that ends a drag is not a click on a node or on the map.
    dragged.current = false;
    e.stopPropagation();
    e.preventDefault();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === "+" || e.key === "=") zoomIn();
    else if (e.key === "-" || e.key === "_") zoomOut();
    else if (e.key === "0") reset();
    else return;
    e.preventDefault();
  };

  return {
    view,
    ref,
    handlers: { onPointerDown, onPointerMove, onPointerUp: endPress, onPointerCancel: endPress, onClickCapture, onKeyDown },
    zoomIn,
    zoomOut,
    reset,
    fit,
    reveal,
  };
}
