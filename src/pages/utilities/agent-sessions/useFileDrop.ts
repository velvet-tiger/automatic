import { useEffect, useRef, useState, type RefObject } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";

/** A drag position, as Tauri reports it. See `dragPositionScale`. */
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
 * What to divide a drag position by to get CSS pixels. Tauri labels the
 * position physical, but only Windows reports physical pixels: wry 0.55
 * passes macOS points and GTK widget coordinates through unconverted,
 * and those already match CSS pixels.
 */
export function dragPositionScale(userAgent: string, devicePixelRatio: number): number {
  return userAgent.includes("Windows") ? devicePixelRatio : 1;
}

/**
 * True when a drag at `position` is over `rect` (CSS pixels). `scale` is
 * what `dragPositionScale` gives, which turns the position into CSS
 * pixels. The edges count as inside.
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
 * are ignored. The backend records every dropped path itself, so a
 * message can attach only files the user really dropped or picked.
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
      const scale = dragPositionScale(navigator.userAgent, window.devicePixelRatio);
      return isOverZone(position, scale, el.getBoundingClientRect());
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
