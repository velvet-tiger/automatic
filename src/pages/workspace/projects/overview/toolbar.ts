// Shared look for the controls in the Projects overview top bar (VEL-506).
//
// Every control is 28px tall (h-7, border included), uses rounded-md, a 1px
// border, 12px text and 12px icons, and shows the same brand focus ring. Each
// control keeps its own role through its variant: fields are inputs, the
// primary button is filled, and toggles show their pressed state.

/** Icon size, in pixels, for every icon in the top bar. */
export const TOOLBAR_ICON_SIZE = 12;

// ring-2 with an offset stays visible on the filled primary button and the
// brand-bordered active toggle. outline-hidden (not outline-none) keeps a
// focus indicator in forced-colors mode, where box-shadow rings are dropped.
const FOCUS_RING =
  "focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50 focus-visible:ring-offset-1 focus-visible:ring-offset-bg-base";

const ITEM_BASE = `h-7 rounded-md border text-[12px] transition-colors ${FOCUS_RING}`;

/** Text inputs and selects. Fields also show the ring on mouse focus, since typing follows. */
export const TOOLBAR_FIELD = `${ITEM_BASE} border-border-strong/50 bg-bg-input text-text-base placeholder:text-text-muted focus:ring-1 focus:ring-brand/60 focus:border-brand/60`;

/** Visual weight of a top bar button. */
export type ToolbarButtonVariant = "default" | "active" | "primary";

const BUTTON_VARIANTS: Record<ToolbarButtonVariant, string> = {
  default:
    "border-border-strong/50 bg-bg-input text-text-muted hover:border-border-strong hover:text-text-base",
  active: "border-brand/40 bg-brand/15 text-brand",
  primary: "border-brand bg-brand text-white shadow-sm hover:bg-brand-hover hover:border-brand-hover",
};

/**
 * Returns the classes for a top bar button.
 * `variant` picks its weight: plain, toggled on, or the page's main action.
 */
export function toolbarButton(variant: ToolbarButtonVariant = "default"): string {
  return `${ITEM_BASE} flex flex-shrink-0 items-center gap-1.5 px-3 font-medium disabled:cursor-not-allowed disabled:opacity-60 ${BUTTON_VARIANTS[variant]}`;
}

/**
 * The text of a top bar button. It shows only when the bar (an `@container`)
 * is at least 1200px wide, so a narrow bar shows icon-only buttons. A button
 * using it must carry an `aria-label` and a `title` with the same text.
 */
export const TOOLBAR_LABEL = "hidden @[1200px]:inline";

/** Outer box of a segmented control. Its segments fill the 28px height inside the padding. */
export const TOOLBAR_SEGMENTED_GROUP =
  "flex h-7 items-stretch rounded-md border border-border-strong/50 bg-bg-input p-0.5";

/** Returns the classes for one segment of a segmented control. */
export function toolbarSegment(active: boolean): string {
  return `flex w-6 items-center justify-center rounded transition-colors ${FOCUS_RING} ${
    active ? "bg-brand/15 text-brand" : "text-text-muted hover:text-text-base"
  }`;
}
