import { useCallback, useEffect, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import type { Task } from "./types";

/** How far the pointer moves before a press becomes a drag, in px. */
const THRESHOLD_PX = 4;

export interface CardDrag {
  /** The task as it was when the drag began. */
  task: Task;
  x: number;
  y: number;
  /** The column under the pointer, or null. */
  over: string | null;
}

function isInside(element: Element, x: number, y: number): boolean {
  const { left, right, top, bottom } = element.getBoundingClientRect();
  return x >= left && x < right && y >= top && y < bottom;
}

/** Calls `onRelease` when the button that is down goes up, or `onPress` when another press comes first. */
function afterNextPointer(onRelease: () => void, onPress: () => void): void {
  const both = (run: () => void) => () => {
    window.removeEventListener("pointerup", up, true);
    window.removeEventListener("pointerdown", down, true);
    run();
  };
  const up = both(onRelease);
  const down = both(onPress);
  window.addEventListener("pointerup", up, true);
  window.addEventListener("pointerdown", down, true);
}

/**
 * Drags a card with pointer events, because the app's window takes the
 * browser's own drag and drop for files. Escape, a cancelled pointer and a
 * window that loses focus end a drag without a drop. So does a release
 * outside the visible part of the columns, which is the element around them
 * with `data-drop-area`.
 */
export function useCardDrag({ onStart, onDrop }: { onStart: () => void; onDrop: (task: Task, columnId: string) => void }) {
  const [drag, setDrag] = useState<CardDrag | null>(null);
  const columns = useRef(new Map<string, HTMLElement>());
  /** Ends the press or drag that runs. */
  const stop = useRef<(() => void) | null>(null);
  const justDragged = useRef(false);
  const latest = useRef({ onStart, onDrop });
  useEffect(() => {
    latest.current = { onStart, onDrop };
  });
  useEffect(() => () => stop.current?.(), []);

  const columnRef = useCallback(
    (id: string) => (element: HTMLElement | null) => {
      if (element === null) columns.current.delete(id);
      else columns.current.set(id, element);
    },
    [],
  );

  const press = (task: Task) => (down: PointerEvent) => {
    if (down.button !== 0 || stop.current !== null) return;
    // A control on the card keeps its own press. The title is the card's own way to open.
    if (down.target instanceof Element && down.target.closest("button:not([data-task]), [role=listbox]") !== null) return;
    const { clientX: startX, clientY: startY, pointerId } = down;
    let current: CardDrag | null = null;

    const columnAt = (x: number, y: number): string | null => {
      for (const [id, element] of columns.current) {
        if (!isInside(element, x, y)) continue;
        // A column goes on behind what is around the board, where nobody sees it.
        const area = element.closest("[data-drop-area]");
        return area === null || isInside(area, x, y) ? id : null;
      }
      return null;
    };
    /** `released` is false when the button is still down, so its click is still to come. */
    const finish = (released: boolean) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("blur", giveUp);
      window.removeEventListener("keydown", key, true);
      stop.current = null;
      if (current === null) return;
      // The browser sends a click after the drag, which must not open the task.
      justDragged.current = true;
      const settle = () => void setTimeout(() => (justDragged.current = false), 0);
      if (released) settle();
      else afterNextPointer(settle, () => (justDragged.current = false));
      setDrag(null);
    };
    const move = (event: globalThis.PointerEvent) => {
      if (event.pointerId !== pointerId) return;
      const { clientX: x, clientY: y } = event;
      if (current === null) {
        if (Math.hypot(x - startX, y - startY) < THRESHOLD_PX) return;
        latest.current.onStart();
      }
      current = { task, x, y, over: columnAt(x, y) };
      setDrag(current);
    };
    const up = (event: globalThis.PointerEvent) => {
      if (event.pointerId !== pointerId) return;
      const at = current === null ? null : columnAt(event.clientX, event.clientY);
      // Only the column that was marked: the board can have moved under a pointer that did not.
      const over = at !== null && at === current?.over ? at : null;
      finish(true);
      if (over !== null) latest.current.onDrop(task, over);
    };
    const cancel = (event: globalThis.PointerEvent) => {
      if (event.pointerId === pointerId) finish(true);
    };
    const giveUp = () => finish(false);
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || current === null) return;
      event.preventDefault();
      event.stopPropagation();
      giveUp();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("blur", giveUp);
    window.addEventListener("keydown", key, true);
    stop.current = giveUp;
  };

  /** For the element around the cards. */
  const onClickCapture = (event: MouseEvent) => {
    if (!justDragged.current) return;
    event.preventDefault();
    event.stopPropagation();
  };
  return { drag, press, columnRef, onClickCapture };
}
