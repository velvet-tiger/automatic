import { useRef, type KeyboardEvent, type PointerEvent } from "react";
import { KEYBOARD_STEP } from "../lib/sessionColumns";

interface ColumnResizeHandleProps {
  /** Accessible name, such as "Resize the project column". */
  label: string;
  /** The width this divider sets, in px. Moving the divider right makes it wider. */
  width: number;
  /** Returns the nearest width the layout allows for a proposed one. */
  clamp: (width: number) => number;
  /** Receives each new width during a drag, and each key press. */
  onChange: (width: number) => void;
  /** Receives true when a drag starts and false when it ends. */
  onDragChange?: (dragging: boolean) => void;
}

interface DragStart {
  pointerX: number;
  width: number;
}

/**
 * A vertical divider between two columns. Drag it with the mouse, or focus it
 * and press the left or right arrow key. It takes no layout space, so the
 * columns on either side keep their own edges.
 */
export default function ColumnResizeHandle({ label, width, clamp, onChange, onDragChange }: ColumnResizeHandleProps) {
  const drag = useRef<DragStart | null>(null);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    // Capture keeps the move events coming when the pointer leaves the thin handle.
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { pointerX: event.clientX, width };
    document.body.style.cursor = "col-resize";
    onDragChange?.(true);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (!start) return;
    onChange(clamp(start.width + event.clientX - start.pointerX));
  };

  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    drag.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    document.body.style.cursor = "";
    onDragChange?.(false);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const step = event.key === "ArrowRight" ? KEYBOARD_STEP : -KEYBOARD_STEP;
    onChange(clamp(width + step));
  };

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={Math.round(width)}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onKeyDown={onKeyDown}
      className="group relative z-10 -mx-1 w-2 shrink-0 cursor-col-resize touch-none outline-none"
    >
      <span className="pointer-events-none absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-transparent transition-colors group-hover:bg-brand/50 group-focus-visible:bg-brand/60 group-active:bg-brand/60" />
    </div>
  );
}
