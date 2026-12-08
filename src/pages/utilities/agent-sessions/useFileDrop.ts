import { useEffect, useRef, useState, type RefObject } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";

/** A point in physical pixels, as Tauri reports drag positions. */
export interface PhysicalPoint {
  x: number;
  y: number;
}

/** An element's box in CSS pixels, as `getBoundingClientRect` gives it. */
export interface ZoneRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/**
 * True when a drag at `position` (physical pixels) is over `rect` (CSS
 * pixels). `scale` is `window.devicePixelRatio`, which turns physical
 * pixels into CSS pixels. The edges count as inside.
 */
export function isOverZone(position: PhysicalPoint, scale: number, rect: ZoneRect): boolean {
  const ratio = scale > 0 ? scale : 1;
  const x = position.x / ratio;
  const y = position.y / ratio;
  return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
}

/**
 * Takes files dropped from the operating system onto `zone`.
 *
 * Tauri catches file drops before the page does, so HTML drop events get
 * no paths. This listens to the webview's own drag and drop events and
 * checks each position against the zone's box. `onDrop` gets the absolute
 * paths of the files dropped on the zone. While `enabled` is false, drops
 * are ignored.
 *
 * Returns true while files are dragged over the zone, for a highlight.
 */
export function useFileDrop(
  zone: RefObject<HTMLElement | null>,
  onDrop: (paths: string[]) => void,
  enabled: boolean = true,
): boolean {
  const [over, setOver] = useState(false);
  // The listener reads the latest values without subscribing again.
  const onDropRef = useRef(onDrop);
  onDropRef.current = onDrop;
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;

  useEffect(() => {
    const hit = (position: PhysicalPoint): boolean => {
      const el = zone.current;
      if (!el || !enabledRef.current) return false;
      return isOverZone(position, window.devicePixelRatio, el.getBoundingClientRect());
    };

    let unlisten: (() => void) | null = null;
    let active = true;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const drag = event.payload;
        switch (drag.type) {
          case "enter":
          case "over":
            setOver(hit(drag.position));
            break;
          case "drop":
            setOver(false);
            if (hit(drag.position) && drag.paths.length > 0) onDropRef.current(drag.paths);
            break;
          case "leave":
            setOver(false);
            break;
        }
      })
      .then((stop) => {
        if (active) unlisten = stop;
        else stop();
      })
      .catch((e: unknown) => {
        // Dropping files is then unavailable; the Attach button still works.
        console.warn("[agent-sessions] could not listen for dropped files", e);
      });
    return () => {
      active = false;
      unlisten?.();
    };
  }, [zone]);

  return over && enabled;
}
