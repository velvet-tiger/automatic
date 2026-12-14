// The right panel: an app-wide panel docked on the right of every screen.
// Pure helpers only, so they can be tested without rendering.

/** Where the panel's open state is kept between launches. */
export const RIGHT_PANEL_OPEN_STORAGE_KEY = "automatic.rightPanelOpen";

/** Where the panel width is kept between launches. */
export const RIGHT_PANEL_WIDTH_STORAGE_KEY = "automatic.rightPanelWidth";

export const DEFAULT_RIGHT_PANEL_WIDTH = 360;
export const MIN_RIGHT_PANEL_WIDTH = 260;

/** The width the main content keeps when the panel is as wide as it can be. */
export const MIN_MAIN_CONTENT_WIDTH = 480;

/** `width`, kept between the minimum and `maxWidth`. */
export function clampRightPanelWidth(width: number, maxWidth: number): number {
  const max = Math.max(MIN_RIGHT_PANEL_WIDTH, maxWidth);
  return Math.round(Math.min(max, Math.max(MIN_RIGHT_PANEL_WIDTH, width)));
}

/** The widest the panel may be in a window `windowWidth` wide. */
export function maxRightPanelWidth(windowWidth: number): number {
  return windowWidth - MIN_MAIN_CONTENT_WIDTH;
}

/** A saved panel width, or the default when nothing valid was saved. */
export function parseRightPanelWidth(saved: string | null): number {
  const value = saved === null ? NaN : Number(saved);
  return Number.isFinite(value) && value >= MIN_RIGHT_PANEL_WIDTH ? Math.round(value) : DEFAULT_RIGHT_PANEL_WIDTH;
}

/** A saved open state. Anything but "true" reads as closed. */
export function parseRightPanelOpen(saved: string | null): boolean {
  return saved === "true";
}

/** What the panel can show. */
export type RightPanelSurfaceId = "changes" | "terminal";

/** One row of the panel's picker. */
export interface RightPanelSurface {
  id: RightPanelSurfaceId;
  label: string;
  /** The single lower-case key that opens the surface from the picker. */
  letter: string;
}

/** The picker's rows, in the order they show. */
export const RIGHT_PANEL_SURFACES: readonly RightPanelSurface[] = [
  { id: "terminal", label: "Terminal", letter: "t" },
  { id: "changes", label: "Changes", letter: "d" },
];

/**
 * The surface whose letter `key` is, or null. Only a plain key counts, so
 * shortcuts such as Ctrl+T pass through.
 */
export function surfaceForKey(
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">,
): RightPanelSurface | null {
  if (event.ctrlKey || event.metaKey || event.altKey) return null;
  const key = event.key.toLowerCase();
  return RIGHT_PANEL_SURFACES.find((s) => s.letter === key) ?? null;
}

/** True on macOS, where the shortcut uses ⌘ rather than Ctrl. */
const IS_MAC = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

/** The shortcut as the user sees it, for tooltips. */
export const RIGHT_PANEL_SHORTCUT_LABEL = IS_MAC ? "⌥⌘B" : "Ctrl+Alt+B";

/**
 * Whether the key event is the panel's shortcut: ⌥⌘B on macOS, Ctrl+Alt+B
 * elsewhere. It checks `code`, since Option changes `key` on macOS (⌥B
 * types ∫).
 */
export function isRightPanelShortcut(
  event: Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "code" | "repeat">,
  isMac: boolean = IS_MAC,
): boolean {
  if (event.repeat || event.shiftKey || !event.altKey || event.code !== "KeyB") return false;
  return isMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
}
