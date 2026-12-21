/**
 * The projects the user has starred as favourites. The Workspace sidebar
 * lists them in a Favourites section as well as in their group. The list is
 * kept on this machine, keyed by each project's local_key, in the order the
 * user starred them.
 */

import { useEffect, useState } from "react";

/** Where the favourite projects are kept. */
export const FAVOURITES_STORAGE_KEY = "automatic.favouriteProjects";

/** Where the sidebar keeps whether its Favourites section is folded ("true" or "false"). */
export const FAVOURITES_COLLAPSED_STORAGE_KEY = "automatic.favouritesCollapsed";

/** The window event sent after the favourites are saved. */
export const FAVOURITES_UPDATED_EVENT = "favourites-updated";

/**
 * Read the saved favourites. Missing storage gives an empty list. Text that
 * is not a JSON array is logged and gives an empty list, because a lost
 * preference should not stop the app. Entries that are not strings are
 * dropped, and a key that repeats is kept once, where it first appears.
 *
 * @param raw the stored JSON text, or null when nothing is stored
 * @returns the favourite local_keys
 */
export function parseFavourites(raw: string | null): readonly string[] {
  if (raw === null) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (err) {
    console.warn("[favourite-projects] could not read the saved favourites", err);
    return [];
  }
  if (!Array.isArray(parsed)) {
    console.warn("[favourite-projects] the saved favourites are not an array", parsed);
    return [];
  }
  const keys = parsed.filter((entry): entry is string => typeof entry === "string");
  return [...new Set(keys)];
}

/**
 * `list` with `key` added when `on` is true, or removed when it is false.
 * Adding a key that is already listed, or removing one that is not, gives
 * an equal list. A key that is added goes last. The input is not changed.
 *
 * @param list the favourite local_keys now
 * @param key the project's local_key
 * @param on true to star the project, false to unstar it
 * @returns a new list
 */
export function withFavourite(list: readonly string[], key: string, on: boolean): readonly string[] {
  const listed = list.includes(key);
  if (on === listed) return [...list];
  return on ? [...list, key] : list.filter((entry) => entry !== key);
}

/** Read the saved favourites from localStorage. Logs and returns an empty list when storage cannot be read. */
export function loadFavourites(): readonly string[] {
  let raw: string | null;
  try {
    raw = localStorage.getItem(FAVOURITES_STORAGE_KEY);
  } catch (err) {
    console.warn("[favourite-projects] could not read localStorage", err);
    return [];
  }
  return parseFavourites(raw);
}

/**
 * Save `list` as the favourite projects, then send
 * {@link FAVOURITES_UPDATED_EVENT} so other lists can show the change.
 * Logs when storage cannot be written.
 */
export function saveFavourites(list: readonly string[]): void {
  try {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(list));
  } catch (err) {
    // The star still applies for this visit.
    console.warn("[favourite-projects] could not save the favourites", err);
  }
  window.dispatchEvent(new CustomEvent(FAVOURITES_UPDATED_EVENT));
}

/** The saved favourites, read again each time they are saved. */
export function useFavouriteProjects(): readonly string[] {
  const [favourites, setFavourites] = useState<readonly string[]>(() => loadFavourites());
  useEffect(() => {
    const reload = () => setFavourites(loadFavourites());
    window.addEventListener(FAVOURITES_UPDATED_EVENT, reload);
    return () => window.removeEventListener(FAVOURITES_UPDATED_EVENT, reload);
  }, []);
  return favourites;
}
