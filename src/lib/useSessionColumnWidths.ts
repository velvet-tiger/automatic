import { useSyncExternalStore } from "react";
import { DEFAULT_SESSION_COLUMN_WIDTHS, parseSessionColumnWidths, type SessionColumnWidths } from "./sessionColumns";

/** Where the Workspace column widths are kept between launches. */
export const SESSION_COLUMNS_STORAGE_KEY = "automatic.sessionColumns";

function loadWidths(): SessionColumnWidths {
  try {
    return parseSessionColumnWidths(localStorage.getItem(SESSION_COLUMNS_STORAGE_KEY));
  } catch (err) {
    // Storage that cannot be read only costs the saved widths for this launch.
    console.warn("[agent-sessions] could not read the column widths", err);
    return { ...DEFAULT_SESSION_COLUMN_WIDTHS };
  }
}

// One shared copy: the sidebar sets the tree width and the Sessions area sets
// the session list width. Separate copies would overwrite each other's field.
let widths: SessionColumnWidths | null = null;
const listeners = new Set<() => void>();

function current(): SessionColumnWidths {
  if (widths === null) widths = loadWidths();
  return widths;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Change one or both widths, save them, and tell every reader.
 *
 * @param change the new widths, or a function of the current ones
 */
export function setSessionColumnWidths(change: SessionColumnWidths | ((prev: SessionColumnWidths) => SessionColumnWidths)): void {
  const next = typeof change === "function" ? change(current()) : change;
  if (next === widths) return;
  widths = next;
  try {
    localStorage.setItem(SESSION_COLUMNS_STORAGE_KEY, JSON.stringify(next));
  } catch (err) {
    // The widths still apply for this launch.
    console.warn("[agent-sessions] could not save the column widths", err);
  }
  listeners.forEach((listener) => listener());
}

/**
 * The Workspace column widths: the project tree and the session list. They
 * load from storage on first use and save after each change, so a drag
 * survives a restart. Every caller shares one copy.
 *
 * @returns the current widths and the setter for them
 */
export function useSessionColumnWidths(): [SessionColumnWidths, typeof setSessionColumnWidths] {
  const value = useSyncExternalStore(subscribe, current, current);
  return [value, setSessionColumnWidths];
}

/** Forget the shared copy, so the next read loads from storage again. For tests. */
export function resetSessionColumnWidthsForTests(): void {
  widths = null;
}
