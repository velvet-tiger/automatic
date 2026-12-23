import { useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  chooseDropdownAlign,
  chooseDropdownSide,
  dropdownRoom,
  visibleBoundsFor,
  visibleHorizontalBoundsFor,
  type DropdownAlign,
  type DropdownSide,
  floatingPlacement,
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
  /**
   * Draws the menu over the page instead of inside its nearest scroll or
   * clipping box, and limits its height to the room on the side it opens on,
   * so a menu that scrolls keeps every choice in reach. The menu stays where
   * it is in the document, so presses and keys still reach its parents.
   */
  floating?: FloatingMenu;
}

interface FloatingMenu {
  /** Makes the menu at least as wide as its parent. */
  matchWidth: boolean;
  /** Called when scrolling moves the parent out of view, so the caller can close the menu. */
  onAnchorHidden: () => void;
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
export function DropdownMenu({ className, children, floating }: DropdownMenuProps) {
  if (floating) {
    return (
      <FloatingDropdownMenu className={className} floating={floating}>
        {children}
      </FloatingDropdownMenu>
    );
  }
  return <AnchoredDropdownMenu className={className}>{children}</AnchoredDropdownMenu>;
}

/** The menu placed by its classes, inside whatever box holds it. */
function AnchoredDropdownMenu({ className, children }: Omit<DropdownMenuProps, "floating">) {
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

/**
 * The menu placed by coordinates over the page. It follows its parent while
 * the page scrolls or resizes.
 */
function FloatingDropdownMenu({
  className,
  children,
  floating,
}: {
  className: string;
  children: ReactNode;
  floating: FloatingMenu;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const preferred = preferredAlignOf(className);
  const { matchWidth, onAnchorHidden } = floating;
  const hidden = useRef(onAnchorHidden);
  hidden.current = onAnchorHidden;

  useLayoutEffect(() => {
    const menu = ref.current;
    const anchor = menu?.parentElement;
    if (!menu || !anchor) return;
    const place = () => placeOverPage(menu, anchor, preferred, matchWidth);
    const onScroll = (e: Event) => {
      // The menu's own scrolling does not move its parent.
      if (e.target instanceof Node && menu.contains(e.target)) return;
      const rect = anchor.getBoundingClientRect();
      const visible = visibleBoundsFor(anchor);
      if (rect.bottom <= visible.top || rect.top >= visible.bottom) hidden.current();
      else place();
    };
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", place);
    return () => {
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", place);
    };
  }, [preferred, matchWidth]);

  // Choices can arrive while the menu is open, which changes the height it needs.
  useLayoutEffect(() => {
    const menu = ref.current;
    const anchor = menu?.parentElement;
    if (menu && anchor) placeOverPage(menu, anchor, preferred, matchWidth);
  }, [children, preferred, matchWidth]);

  return (
    <div ref={ref} className={stripHorizontalPlacement(stripVerticalPlacement(className))}>
      {children}
    </div>
  );
}

/** Moves `menu` next to `anchor` in viewport coordinates and limits its height to the room there. */
function placeOverPage(menu: HTMLElement, anchor: HTMLElement, align: DropdownAlign, matchWidth: boolean): void {
  const scrollTop = menu.scrollTop;
  Object.assign(menu.style, { position: "fixed", left: "0px", top: "0px", maxHeight: "" });
  // Read this after the menu leaves the page flow. Until then the menu can add a scrollbar that moves the anchor.
  const rect = anchor.getBoundingClientRect();
  menu.style.minWidth = matchWidth ? `${rect.width}px` : "";
  // A transformed parent moves the origin of fixed coordinates, so measure where 0,0 is.
  const origin = menu.getBoundingClientRect();
  const placed = floatingPlacement(
    rect,
    { width: window.innerWidth, height: window.innerHeight },
    { width: menu.offsetWidth, height: menu.offsetHeight },
    align,
  );
  Object.assign(menu.style, {
    left: `${placed.left - origin.left}px`,
    top: `${placed.top - origin.top}px`,
    maxHeight: `${placed.height}px`,
  });
  menu.scrollTop = scrollTop;
}
