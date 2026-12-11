import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";

/** One action in a session's context menu. */
export interface ContextMenuItem {
  label: string;
  onSelect: () => void;
}

/**
 * A small menu that opens at a point on screen, for one session's row. It is
 * drawn in the document body, so the sidebar's overflow cannot clip it. It
 * takes focus when it opens, so the keyboard can pick an action. It closes
 * when the user clicks outside it, presses Escape, or scrolls.
 */
export default function SessionContextMenu({ x, y, items, onClose }: {
  /** Where the menu opens, in viewport pixels. */
  x: number;
  y: number;
  items: ContextMenuItem[];
  /** Closes the menu. Keep it stable, so the menu does not re-attach its listeners on every render. */
  onClose: () => void;
}) {
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    menuRef.current?.querySelector<HTMLButtonElement>("button")?.focus();
  }, []);

  useEffect(() => {
    const closeOnPointer = (event: MouseEvent) => {
      if (event.target instanceof Node && menuRef.current?.contains(event.target)) return;
      onClose();
    };
    const closeOnKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    const closeOnScroll = () => onClose();
    document.addEventListener("mousedown", closeOnPointer);
    document.addEventListener("keydown", closeOnKey);
    document.addEventListener("scroll", closeOnScroll, true);
    return () => {
      document.removeEventListener("mousedown", closeOnPointer);
      document.removeEventListener("keydown", closeOnKey);
      document.removeEventListener("scroll", closeOnScroll, true);
    };
  }, [onClose]);

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      aria-label="Session actions"
      style={{ left: x, top: y }}
      className="fixed z-50 min-w-40 py-1 rounded-md bg-bg-input border border-border-strong/40 shadow-lg"
    >
      {items.map((item) => (
        <button
          key={item.label}
          type="button"
          role="menuitem"
          onClick={item.onSelect}
          className="w-full text-left px-3 py-1.5 text-[12px] text-text-base hover:bg-bg-sidebar transition-colors"
        >
          {item.label}
        </button>
      ))}
    </div>,
    document.body,
  );
}
