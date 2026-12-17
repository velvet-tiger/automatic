/**
 * Whether project lists show archived projects. Off by default. The choice
 * is kept on this machine and shared by the Projects overview and the
 * Workspace sidebar, so turning it on in one shows archived projects in both.
 */
import { useCallback, useEffect, useState } from "react";

/** Where the choice is kept. */
export const SHOW_ARCHIVED_STORAGE_KEY = "automatic.projects.showArchived";

/** Window event sent when the choice changes, so every list follows it. */
export const SHOW_ARCHIVED_EVENT = "show-archived-projects-changed";

/** Read the saved choice. Logs and returns false when storage cannot be read. */
export function loadShowArchived(): boolean {
  try {
    return localStorage.getItem(SHOW_ARCHIVED_STORAGE_KEY) === "true";
  } catch (err) {
    console.warn("[archived-projects] could not read localStorage", err);
    return false;
  }
}

/**
 * Save the choice and tell every list. Logs when storage cannot be written;
 * the choice still applies for this visit.
 */
export function saveShowArchived(on: boolean): void {
  try {
    localStorage.setItem(SHOW_ARCHIVED_STORAGE_KEY, String(on));
  } catch (err) {
    console.warn("[archived-projects] could not save the choice", err);
  }
  window.dispatchEvent(new CustomEvent<boolean>(SHOW_ARCHIVED_EVENT, { detail: on }));
}

/**
 * The saved choice and a setter that saves it. Follows changes made by
 * other components through `SHOW_ARCHIVED_EVENT`.
 */
export function useShowArchivedProjects(): [boolean, (on: boolean) => void] {
  const [showArchived, setShowArchived] = useState<boolean>(() => loadShowArchived());

  useEffect(() => {
    const handler = (event: Event) => {
      const detail = (event as CustomEvent<unknown>).detail;
      setShowArchived(typeof detail === "boolean" ? detail : loadShowArchived());
    };
    window.addEventListener(SHOW_ARCHIVED_EVENT, handler);
    return () => window.removeEventListener(SHOW_ARCHIVED_EVENT, handler);
  }, []);

  const update = useCallback((on: boolean) => {
    setShowArchived(on);
    saveShowArchived(on);
  }, []);

  return [showArchived, update];
}
