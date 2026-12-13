import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  chooseDropdownAlign,
  chooseDropdownSide,
  dropdownRoom,
  visibleBoundsFor,
  visibleHorizontalBoundsFor,
  type DropdownAlign,
  type DropdownSide,
} from "../lib/dropdownPlacement";

interface DropdownMenuProps {
  /**
   * Positioning and styling classes. Placement classes (`top-*`, `bottom-*`,
   * `mt-*`, `mb-*`, `left-*`, `right-*`) are removed: this component adds them
   * for the side and edge the menu opens on. A `left-*` class sets the edge the
   * menu prefers, and it moves to the other edge only when it would be clipped.
   */
  className: string;
  children: ReactNode;
}

// Matches Tailwind vertical placement utilities, with optional variant prefixes
// (`md:top-full`) and negative values (`-mt-1`).
const VERTICAL_PLACEMENT_CLASS = /^(?:[\w-]+:)*-?(?:top|bottom|mt|mb)-/;
// The same for horizontal placement: `left-*` and `right-*`.
const HORIZONTAL_PLACEMENT_CLASS = /^(?:[\w-]+:)*-?(?:left|right)-/;
const LEFT_PLACEMENT_CLASS = /^(?:[\w-]+:)*-?left-/;

/**
 * Drops vertical placement classes from a caller's class list. A stray
 * `top-full` alongside the `bottom-full` added on flip gives the menu both
 * edges, which collapses it to zero height (VEL-456).
 */
export function stripVerticalPlacement(className: string): string {
  return className
    .split(/\s+/)
    .filter((cls) => cls !== "" && !VERTICAL_PLACEMENT_CLASS.test(cls))
    .join(" ");
}

/**
 * Drops horizontal placement classes from a caller's class list. Like the
 * vertical ones, the component adds the edge it chooses, so a second edge
 * class would stretch the menu across the trigger.
 */
export function stripHorizontalPlacement(className: string): string {
  return className
    .split(/\s+/)
    .filter((cls) => cls !== "" && !HORIZONTAL_PLACEMENT_CLASS.test(cls))
    .join(" ");
}

/** The edge a caller asks the menu to line up with. `left-*` means left; otherwise right. */
export function preferredAlignOf(className: string): DropdownAlign {
  return className.split(/\s+/).some((cls) => LEFT_PLACEMENT_CLASS.test(cls)) ? "left" : "right";
}

interface Placement {
  side: DropdownSide;
  align: DropdownAlign;
  /** The widest the menu can be on its chosen edge, when it is wider than that room. */
  maxWidth: number | null;
}

/**
 * A menu anchored to its `relative` parent. It opens below the parent by
 * default and flips above it when it would not fit in the visible area. It
 * also lines up with the parent's left or right edge, whichever keeps it inside
 * the nearest clipping ancestor, so a menu near the left edge of a scroll
 * container is not cut off.
 *
 * Mount it only while the menu is open. The placement is chosen once on mount,
 * so filtering a long list does not make the menu jump between sides.
 */
export function DropdownMenu({ className, children }: DropdownMenuProps) {
  const ref = useRef<HTMLDivElement>(null);
  const preferred = preferredAlignOf(className);
  const [placement, setPlacement] = useState<Placement>(() => ({
    side: "below",
    align: preferred,
    maxWidth: null,
  }));

  useLayoutEffect(() => {
    const menu = ref.current;
    const anchor = menu?.parentElement;
    if (!menu || !anchor) return;
    const anchorRect = anchor.getBoundingClientRect();
    const horizontal = visibleHorizontalBoundsFor(anchor);
    const align = chooseDropdownAlign(anchorRect, horizontal, menu.offsetWidth, preferred);
    const room = dropdownRoom(anchorRect, horizontal, align);
    setPlacement({
      side: chooseDropdownSide(anchorRect, visibleBoundsFor(anchor), menu.offsetHeight),
      align,
      maxWidth: menu.offsetWidth > room ? Math.max(0, room) : null,
    });
  }, [preferred]);

  const sideClasses = placement.side === "above" ? "bottom-full mb-1" : "top-full mt-1";
  const alignClass = placement.align === "left" ? "left-0" : "right-0";
  const style: CSSProperties | undefined =
    placement.maxWidth === null ? undefined : { maxWidth: `${placement.maxWidth}px` };
  return (
    <div
      ref={ref}
      style={style}
      className={`${stripHorizontalPlacement(stripVerticalPlacement(className))} ${sideClasses} ${alignClass}`}
    >
      {children}
    </div>
  );
}
