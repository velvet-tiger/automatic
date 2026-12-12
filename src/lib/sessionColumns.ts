/**
 * Widths of the two resizable Workspace columns. The project tree is the
 * Workspace sidebar in every area. The session list sits in the main pane,
 * under the top bar, to the left of the chat. Keeping the tree the same
 * width in Settings and Sessions keeps the area switcher in one place.
 */

/** Widths of the Workspace columns, in px. */
export interface SessionColumnWidths {
  /** The project tree: the Workspace sidebar. */
  projects: number;
  /** The session list, left of the chat in a Sessions area or All sessions. */
  sessions: number;
}

export const DEFAULT_SESSION_COLUMN_WIDTHS: SessionColumnWidths = { projects: 240, sessions: 270 };

/** Narrowest the project tree may get, in px. */
export const PROJECT_COLUMN_MIN = 150;
/** Widest the project tree may get, in px. */
export const PROJECT_COLUMN_MAX = 420;
/** Narrowest the session list may get, in px. */
export const SESSION_LIST_MIN = 220;
/** Widest the session list may get, in px. */
export const SESSION_LIST_MAX = 520;
/** Narrowest the chat pane may get, in px. The session list cannot take more than the window leaves. */
export const CHAT_PANE_MIN = 420;
/** How far an arrow key moves a focused divider, in px. */
export const KEYBOARD_STEP = 16;

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/**
 * The nearest project tree width the layout allows.
 *
 * @param width proposed width in px
 * @returns the allowed width in px
 */
export function clampProjectWidth(width: number): number {
  return clamp(width, PROJECT_COLUMN_MIN, PROJECT_COLUMN_MAX);
}

/**
 * The nearest session list width the layout allows. It stops at
 * SESSION_LIST_MAX, and leaves the chat pane CHAT_PANE_MIN of what the
 * window has left after the project tree.
 *
 * @param width proposed width in px
 * @param projects the project tree width, in px
 * @param windowWidth the window's inner width, in px. Pass Infinity to ignore the window.
 * @returns the allowed width in px
 */
export function clampSessionListWidth(width: number, projects: number, windowWidth: number): number {
  const max = Math.max(SESSION_LIST_MIN, Math.min(SESSION_LIST_MAX, windowWidth - projects - CHAT_PANE_MIN));
  return clamp(width, SESSION_LIST_MIN, max);
}

function finiteNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

/**
 * Reads the saved column widths. A missing, unreadable or malformed value
 * gives the defaults, and each field that is not a number falls back on its
 * own. Widths outside the limits are clamped into them.
 *
 * Older builds saved `{ projects, sidebar }`, where the sidebar held both
 * the tree and the session list. The session list width is then
 * `sidebar - projects`.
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

  const savedProjects = finiteNumber(Reflect.get(parsed, "projects"));
  const savedSessions = finiteNumber(Reflect.get(parsed, "sessions"));
  const oldSidebar = finiteNumber(Reflect.get(parsed, "sidebar"));
  const fromOldSidebar = oldSidebar !== null && savedProjects !== null ? oldSidebar - savedProjects : null;

  const projects = clampProjectWidth(savedProjects ?? DEFAULT_SESSION_COLUMN_WIDTHS.projects);
  const sessions = clampSessionListWidth(
    savedSessions ?? fromOldSidebar ?? DEFAULT_SESSION_COLUMN_WIDTHS.sessions,
    projects,
    Number.POSITIVE_INFINITY,
  );
  return { projects, sessions };
}
