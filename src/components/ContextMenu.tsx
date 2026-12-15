import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** One action in a context menu. */
export interface ContextMenuItem {
  label: string;
  onSelect: () => void;
  /** Drawn before the label, such as an editor's icon. */
  icon?: ReactNode;
}

/** A line between two groups of actions. */
export const CONTEXT_MENU_SEPARATOR = "separator" as const;

/** An action, or a line between groups of actions. */
export type ContextMenuEntry = ContextMenuItem | typeof CONTEXT_MENU_SEPARATOR;

/**
 * A small menu that opens at a point on screen, such as a session row's
 * actions. It is drawn in the document body, so a parent's overflow cannot
 * clip it. It takes focus when it opens, so the keyboard can pick an action.
 * It closes when the user clicks outside it, presses Escape, or scrolls.
 */
export default function ContextMenu({ x, y, label, items, onClose }: {
  /** Where the menu opens, in viewport pixels. */
  x: number;
  y: number;
  /** The menu's accessible name, such as "Session actions". */
  label: string;
  items: ContextMenuEntry[];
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
      aria-label={label}
      style={{ left: x, top: y }}
      className="fixed z-50 min-w-40 py-1 rounded-md bg-bg-input border border-border-strong/40 shadow-lg"
    >
      {items.map((item, index) =>
        item === CONTEXT_MENU_SEPARATOR ? (
          <div key={`separator-${index}`} role="separator" className="border-t border-border-strong/40 my-1" />
        ) : (
          <button
            key={item.label}
            type="button"
            role="menuitem"
            onClick={item.onSelect}
            className="w-full flex items-center gap-2.5 text-left px-3 py-1.5 text-[12px] text-text-base hover:bg-bg-sidebar transition-colors"
          >
            {item.icon}
            {item.label}
          </button>
        ),
      )}
    </div>,
    document.body,
  );
}
