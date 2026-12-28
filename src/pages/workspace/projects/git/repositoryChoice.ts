/**
 * Which of a project's repositories the user looks at, for a project folder
 * that holds several. Kept on this machine per project, and shared by the
 * Git area and the Summary, so they show the same repositories.
 */
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { parseProjectRepositories } from "./gitTypes";

const STORAGE_PREFIX = "automatic.git.repositories.";

/** Window event sent when a project's choice changes. Its detail is the project's key. */
const CHANGE_EVENT = "automatic:git-repositories";

/** The saved names for `projectKey`. Empty when there are none or they cannot be read. */
function loadChoice(projectKey: string): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(STORAGE_PREFIX + projectKey) ?? "[]");
    return Array.isArray(saved) ? saved.filter((name): name is string => typeof name === "string") : [];
  } catch (err) {
    console.warn("[git] could not read the chosen repositories", err);
    return [];
  }
}

function saveChoice(projectKey: string, names: readonly string[]): void {
  try {
    localStorage.setItem(STORAGE_PREFIX + projectKey, JSON.stringify(names));
  } catch (err) {
    console.warn("[git] could not save the chosen repositories", err);
  }
}

/**
 * The repositories to show: the `chosen` ones that still exist, in the
 * order of `available`. All of them when none of the chosen ones do. Pure.
 */
export function shownRepositories(available: readonly string[], chosen: readonly string[]): string[] {
  const kept = available.filter((name) => chosen.includes(name));
  return kept.length > 0 ? kept : [...available];
}

/** The names the user chose for `projectKey`, and a setter that saves them. */
export function useRepositoryChoice(projectKey: string): [string[], (names: string[]) => void] {
  const [state, setState] = useState(() => ({ projectKey, names: loadChoice(projectKey) }));
  // Another project's choice never shows, not even for one render.
  const current = state.projectKey === projectKey ? state : { projectKey, names: loadChoice(projectKey) };
  if (current !== state) setState(current);

  useEffect(() => {
    const follow = (event: Event) => {
      if ((event as CustomEvent<unknown>).detail === projectKey) setState({ projectKey, names: loadChoice(projectKey) });
    };
    window.addEventListener(CHANGE_EVENT, follow);
    return () => window.removeEventListener(CHANGE_EVENT, follow);
  }, [projectKey]);

  const choose = useCallback(
    (names: string[]) => {
      setState({ projectKey, names });
      saveChoice(projectKey, names);
      window.dispatchEvent(new CustomEvent<string>(CHANGE_EVENT, { detail: projectKey }));
    },
    [projectKey],
  );
  return [current.names, choose];
}

/**
 * The names of the repositories inside `projectKey`'s folder. Empty until
 * read, when the folder is a repository itself, and when it holds none.
 */
export function useNestedRepositories(projectKey: string | null): readonly string[] {
  const [found, setFound] = useState<{ projectKey: string | null; names: readonly string[] }>({ projectKey: null, names: [] });
  useEffect(() => {
    if (projectKey === null) return;
    let current = true;
    invoke<unknown>("git_repositories", { project: projectKey })
      .then((reply) => {
        const parsed = parseProjectRepositories(reply);
        if (current) setFound({ projectKey, names: parsed.projectIsRepository ? [] : parsed.repositories });
      })
      // The git reads of the same folder show their own error.
      .catch((err: unknown) => console.warn("[git] could not list the repositories", err));
    return () => {
      current = false;
    };
  }, [projectKey]);
  return found.projectKey === projectKey ? found.names : [];
}
