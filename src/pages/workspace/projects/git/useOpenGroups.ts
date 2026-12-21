import { useState } from "react";
import { parseOpenGroups } from "./logic";

/** Which branch folders are open. */
export interface OpenGroups {
  isOpen: (id: string) => boolean;
  toggle: (id: string) => void;
}

function loadOpenGroups(storageKey: string): Set<string> {
  try {
    return new Set(parseOpenGroups(localStorage.getItem(storageKey)));
  } catch (err) {
    console.error("Could not read the open branch groups:", err);
    return new Set();
  }
}

function saveOpenGroups(storageKey: string, open: ReadonlySet<string>): void {
  try {
    localStorage.setItem(storageKey, JSON.stringify([...open]));
  } catch (err) {
    console.error("Could not save the open branch groups:", err);
  }
}

/**
 * Which branch folders are open. Folders start closed, and the choice is
 * kept per project across visits in localStorage under
 * `${storagePrefix}.${projectKey}`, so each list can keep its own.
 */
export function useOpenGroups(storagePrefix: string, projectKey: string): OpenGroups {
  const storageKey = `${storagePrefix}.${projectKey}`;
  const [state, setState] = useState(() => ({ key: storageKey, open: loadOpenGroups(storageKey) }));
  const open = state.key === storageKey ? state.open : loadOpenGroups(storageKey);
  return {
    isOpen: (id) => open.has(id),
    toggle: (id) => {
      const next = new Set(open);
      if (!next.delete(id)) next.add(id);
      saveOpenGroups(storageKey, next);
      setState({ key: storageKey, open: next });
    },
  };
}
