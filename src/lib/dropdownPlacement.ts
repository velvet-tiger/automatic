/** Which side of its trigger a dropdown menu opens on. */
export type DropdownSide = "below" | "above";

/**
 * Which edge of its trigger a dropdown menu lines up with. `left` lines the
 * menu's left edge up with the trigger's (the `left-0` class), so the menu
 * extends to the right. `right` lines up the right edges (`right-0`), so the
 * menu extends to the left.
 */
export type DropdownAlign = "left" | "right";

/** Gap between the trigger and the menu, matching the `mt-1` / `mb-1` classes. */
const MENU_GAP_PX = 4;

interface VerticalSpan {
  top: number;
  bottom: number;
}

interface HorizontalSpan {
  left: number;
  right: number;
}

/**
 * Decides whether a dropdown should open below its trigger or flip above it.
 *
 * `bounds` is the visible area the menu must fit in: the nearest clipping or
 * scrolling ancestor, limited to the viewport. The menu stays below unless it
 * does not fit there and there is more room above.
 */
export function chooseDropdownSide(
  anchor: VerticalSpan,
  bounds: VerticalSpan,
  menuHeight: number,
): DropdownSide {
  const needed = menuHeight + MENU_GAP_PX;
  const spaceBelow = bounds.bottom - anchor.bottom;
  const spaceAbove = anchor.top - bounds.top;
  return spaceBelow < needed && spaceAbove > spaceBelow ? "above" : "below";
}

/**
 * The horizontal room a menu has when it lines up with `align`: the space
 * from the trigger's edge to the visible edge the menu extends towards.
 */
export function dropdownRoom(anchor: HorizontalSpan, bounds: HorizontalSpan, align: DropdownAlign): number {
  return align === "left" ? bounds.right - anchor.left : anchor.right - bounds.left;
}

/**
 * Decides which edge of the trigger a menu lines up with. Keeps `preferred`
 * when the menu fits from that edge. Otherwise it takes the edge with more
 * room, so the menu is never pushed past the side that has less space.
 *
 * `bounds` is the visible width the menu must fit in: the nearest horizontally
 * clipping ancestor, limited to the viewport.
 */
export function chooseDropdownAlign(
  anchor: HorizontalSpan,
  bounds: HorizontalSpan,
  menuWidth: number,
  preferred: DropdownAlign,
): DropdownAlign {
  if (dropdownRoom(anchor, bounds, preferred) >= menuWidth) return preferred;
  const other: DropdownAlign = preferred === "left" ? "right" : "left";
  return dropdownRoom(anchor, bounds, other) > dropdownRoom(anchor, bounds, preferred) ? other : preferred;
}

const CLIPPING_OVERFLOW = new Set(["auto", "scroll", "hidden", "clip"]);

/**
 * The nearest ancestor of `element` that clips content on one axis, or null
 * when none does. `overflow-y: auto` also makes `overflow-x` clip, so a
 * scroll container clips both axes.
 */
function nearestClippingAncestor(element: HTMLElement, axis: "overflowX" | "overflowY"): HTMLElement | null {
  for (let node = element.parentElement; node; node = node.parentElement) {
    if (CLIPPING_OVERFLOW.has(getComputedStyle(node)[axis])) return node;
  }
  return null;
}

/**
 * Returns the vertical extent a menu anchored to `element` can occupy before
 * an ancestor clips it or pushes it behind a scroll: the nearest ancestor with
 * a clipping `overflow-y`, intersected with the viewport.
 */
export function visibleBoundsFor(element: HTMLElement): VerticalSpan {
  const clip = nearestClippingAncestor(element, "overflowY")?.getBoundingClientRect();
  return {
    top: Math.max(0, clip?.top ?? 0),
    bottom: Math.min(window.innerHeight, clip?.bottom ?? window.innerHeight),
  };
}

/**
 * Returns the horizontal extent a menu anchored to `element` can occupy before
 * an ancestor clips it: the nearest ancestor with a clipping `overflow-x`,
 * intersected with the viewport. A menu pushed past this edge is cut off and
 * cannot be scrolled to.
 */
export function visibleHorizontalBoundsFor(element: HTMLElement): HorizontalSpan {
  const clip = nearestClippingAncestor(element, "overflowX")?.getBoundingClientRect();
  return {
    left: Math.max(0, clip?.left ?? 0),
    right: Math.min(window.innerWidth, clip?.right ?? window.innerWidth),
  };
}

/** Space kept between a floating menu and the window's edges. */
const WINDOW_MARGIN_PX = 8;

/**
 * Where a menu drawn over the page goes, in viewport coordinates. It opens on
 * the side {@link chooseDropdownSide} picks. `height` is the menu's own height
 * or the room on that side, whichever is less. The menu lines up with `align`
 * and moves sideways only as far as it must to stay in the window.
 */
export function floatingPlacement(
  anchor: VerticalSpan & HorizontalSpan,
  viewport: { width: number; height: number },
  menu: { width: number; height: number },
  align: DropdownAlign,
): { left: number; top: number; height: number } {
  const bounds = { top: WINDOW_MARGIN_PX, bottom: viewport.height - WINDOW_MARGIN_PX };
  const side = chooseDropdownSide(anchor, bounds, menu.height);
  const room = side === "below" ? bounds.bottom - anchor.bottom : anchor.top - bounds.top;
  const height = Math.max(0, Math.min(menu.height, room - MENU_GAP_PX));
  const left = align === "left" ? anchor.left : anchor.right - menu.width;
  return {
    left: Math.max(WINDOW_MARGIN_PX, Math.min(left, viewport.width - WINDOW_MARGIN_PX - menu.width)),
    top: side === "below" ? anchor.bottom + MENU_GAP_PX : anchor.top - MENU_GAP_PX - height,
    height,
  };
}
