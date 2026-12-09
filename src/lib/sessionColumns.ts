/**
 * Widths of the two dividers in the Workspace sessions view. The project
 * column and the session list sit inside one sidebar, and the chat pane sits
 * to its right. Each divider moves its edge and the column on the other side
 * takes the difference.
 */

/** Widths of the Workspace sessions columns, in px. */
export interface SessionColumnWidths {
  /** The project column, on the left of the sidebar. */
  projects: number;
  /** The whole sidebar: the project column plus the session list. */
  sidebar: number;
}

export const DEFAULT_SESSION_COLUMN_WIDTHS: SessionColumnWidths = { projects: 210, sidebar: 480 };

/** Narrowest the project column may get, in px. */
export const PROJECT_COLUMN_MIN = 150;
/** Narrowest the session list may get, in px. */
export const SESSION_LIST_MIN = 220;
/** Widest the sidebar may get, in px. */
export const SIDEBAR_MAX = 760;
/** Narrowest the chat pane may get, in px. The sidebar cannot take more than the window leaves. */
export const CHAT_PANE_MIN = 420;
/** How far an arrow key moves a focused divider, in px. */
export const KEYBOARD_STEP = 16;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/**
 * The nearest project column width the sidebar allows. The session list
 * keeps at least SESSION_LIST_MIN, so the column cannot grow past that.
 *
 * @param width proposed width in px
 * @param sidebar the sidebar width it must fit in, in px
 * @returns the allowed width in px
 */
export function clampProjectWidth(width: number, sidebar: number): number {
  return clamp(width, PROJECT_COLUMN_MIN, Math.max(PROJECT_COLUMN_MIN, sidebar - SESSION_LIST_MIN));
}

/**
 * The nearest sidebar width the layout allows. The sidebar holds the project
 * column and at least SESSION_LIST_MIN of session list. It stops at
 * SIDEBAR_MAX, and leaves the chat pane CHAT_PANE_MIN of the window.
 *
 * @param width proposed width in px
 * @param projects the project column width, in px
 * @param windowWidth the window's inner width, in px. Pass Infinity to ignore the window.
 * @returns the allowed width in px
 */
export function clampSidebarWidth(width: number, projects: number, windowWidth: number): number {
  const min = projects + SESSION_LIST_MIN;
  const max = Math.max(min, Math.min(SIDEBAR_MAX, windowWidth - CHAT_PANE_MIN));
  return clamp(width, min, max);
}

function finiteNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

/**
 * Reads the saved column widths. A missing, unreadable or malformed value
 * gives the defaults, and each field that is not a number falls back on its
 * own. Widths outside the layout limits are clamped into them, so a saved
 * value from an older layout cannot break the columns.
 *
 * @param raw the stored JSON text, or null when nothing is stored
 * @returns the widths to use
 */
export function parseSessionColumnWidths(raw: string | null): SessionColumnWidths {
  if (raw === null) return { ...DEFAULT_SESSION_COLUMN_WIDTHS };

  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    // A corrupt preference is not worth stopping the app for. The defaults apply.
    return { ...DEFAULT_SESSION_COLUMN_WIDTHS };
  }
  if (typeof parsed !== "object" || parsed === null) return { ...DEFAULT_SESSION_COLUMN_WIDTHS };

  const savedProjects = finiteNumber(Reflect.get(parsed, "projects")) ?? DEFAULT_SESSION_COLUMN_WIDTHS.projects;
  const savedSidebar = finiteNumber(Reflect.get(parsed, "sidebar")) ?? DEFAULT_SESSION_COLUMN_WIDTHS.sidebar;

  const projects = clampProjectWidth(savedProjects, savedSidebar);
  const sidebar = clampSidebarWidth(savedSidebar, projects, Number.POSITIVE_INFINITY);
  return { projects, sidebar };
}
