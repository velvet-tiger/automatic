import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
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

/** The gap the menu keeps from the window's edges, in pixels. */
const EDGE_GAP = 8;

/**
 * Where a menu of `size` opening at `x`, `y` fits inside a `viewport`. It
 * moves left or up only as far as it must, and never past the top-left gap.
 * Pure.
 */
export function placeMenu(
  x: number,
  y: number,
  size: { width: number; height: number },
  viewport: { width: number; height: number },
): { left: number; top: number } {
  const left = Math.max(EDGE_GAP, Math.min(x, viewport.width - size.width - EDGE_GAP));
  const top = Math.max(EDGE_GAP, Math.min(y, viewport.height - size.height - EDGE_GAP));
  return { left, top };
}

/**
 * A small menu that opens at a point on screen, such as a session row's
 * actions. It is drawn in the document body, so a parent's overflow cannot
 * clip it, and it moves to stay inside the window. A long list scrolls. It
 * takes focus when it opens; the arrow keys, Home and End move between
 * actions. It closes when the user clicks outside it, presses Escape, or
 * scrolls with the wheel or a touch. Scrolls the page makes itself, such as
 * a chat following new output, leave it open. On closing it gives focus back
 * to what had it before, unless the user clicked somewhere else.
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
  const [position, setPosition] = useState({ left: x, top: y });

  // Measured again when the item count changes, because the editor list can
  // load after the menu opens and make it taller.
  useLayoutEffect(() => {
    const menu = menuRef.current;
    if (!menu) return;
    const rect = menu.getBoundingClientRect();
    setPosition(placeMenu(x, y, rect, { width: window.innerWidth, height: window.innerHeight }));
  }, [x, y, items.length]);

  useLayoutEffect(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    menuRef.current?.querySelector<HTMLButtonElement>("button")?.focus();
    return () => {
      // Runs before the menu leaves the page. Focus still in the menu, or
      // already dropped to the body, goes back to the opener. Focus the user
      // moved elsewhere stays there.
      const active = document.activeElement;
      const inMenu = active !== null && menuRef.current?.contains(active) === true;
      if (inMenu || active === null || active === document.body) opener?.focus();
    };
  }, []);

  useEffect(() => {
    const closeOnPointer = (event: MouseEvent) => {
      if (event.target instanceof Node && menuRef.current?.contains(event.target)) return;
      onClose();
    };
    const closeOnKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    const closeOnUserScroll = (event: Event) => {
      if (event.target instanceof Node && menuRef.current?.contains(event.target)) return;
      onClose();
    };
    document.addEventListener("mousedown", closeOnPointer);
    document.addEventListener("keydown", closeOnKey);
    document.addEventListener("wheel", closeOnUserScroll, true);
    document.addEventListener("touchmove", closeOnUserScroll, true);
    window.addEventListener("resize", onClose);
    return () => {
      document.removeEventListener("mousedown", closeOnPointer);
      document.removeEventListener("keydown", closeOnKey);
      document.removeEventListener("wheel", closeOnUserScroll, true);
      document.removeEventListener("touchmove", closeOnUserScroll, true);
      window.removeEventListener("resize", onClose);
    };
  }, [onClose]);

  const moveFocus = (event: KeyboardEvent<HTMLDivElement>) => {
    const buttons = Array.from(menuRef.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? []);
    if (buttons.length === 0) return;
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const next = {
      ArrowDown: (current + 1) % buttons.length,
      ArrowUp: (current - 1 + buttons.length) % buttons.length,
      Home: 0,
      End: buttons.length - 1,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    buttons[next].focus();
  };

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      aria-label={label}
      onKeyDown={moveFocus}
      style={{ left: position.left, top: position.top }}
      className="fixed z-50 min-w-40 max-h-[calc(100vh-16px)] overflow-y-auto py-1 rounded-md bg-bg-input border border-border-strong/40 shadow-lg"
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
            className="w-full flex items-center gap-2.5 text-left px-3 py-1.5 text-[12px] text-text-base hover:bg-bg-sidebar focus:bg-bg-sidebar outline-none transition-colors"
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
