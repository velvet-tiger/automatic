// Work types: how the user wants a session to work, chosen when it starts.
// Mirrors src-tauri/src/agent_sessions/work_types.rs.

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface WorkType {
  /** A fixed name for a built-in type, a UUID for the user's own. Empty for one that is not saved yet. */
  id: string;
  name: string;
  /** When to use it, in one line. */
  summary: string;
  /** What the agent is told. Empty adds nothing. */
  instructions: string;
  /** Adds the guide for choosing sub-agent models to the instructions. */
  subagentGuide: boolean;
  /** The effort a new session starts with. Null leaves it as it is. */
  effort: string | null;
  /** Whether a new session starts in a worktree. Null leaves it as it is. */
  worktree: boolean | null;
  /** Comes with Automatic, so it can be edited and restored but not removed. */
  builtIn: boolean;
  /** A built-in type the user changed. */
  edited: boolean;
}

export interface WorkTypeList {
  types: WorkType[];
  /** Why the user's own types and edits are missing from `types`, or null. */
  problem: string | null;
}

/** The efforts a work type can set. Mirrors `EFFORTS` in work_types.rs. */
export const WORK_TYPE_EFFORTS = ["low", "medium", "high", "xhigh", "max"] as const;

/** General as Automatic ships it, which adds nothing. It is the only type on offer until the list loads. */
export const GENERAL_WORK_TYPE: WorkType = {
  id: "general",
  name: "General",
  summary: "Works as sessions do today. Adds no instructions.",
  instructions: "",
  subagentGuide: false,
  effort: null,
  worktree: null,
  builtIn: true,
  edited: false,
};

/** The type a new session starts with: `id`'s, or General when there is none or it was deleted. */
export function startingWorkType(types: readonly WorkType[], id: string | undefined): WorkType {
  return types.find((t) => t.id === id) ?? types.find((t) => t.id === GENERAL_WORK_TYPE.id) ?? GENERAL_WORK_TYPE;
}

/** Sent when a type was saved or deleted, so an open picker reads the list again. */
const CHANGED_EVENT = "automatic:work-types-changed";

async function listWorkTypes(): Promise<WorkTypeList> {
  const found = await invoke<WorkTypeList | undefined>("agent_session_work_types");
  if (!Array.isArray(found?.types)) throw new Error("Automatic sent no list");
  return found;
}

/** Save a type, built-in ones included, as a new one when its id is empty. Resolves to it as saved. */
export async function saveWorkType(workType: WorkType): Promise<WorkType> {
  const saved = await invoke<WorkType>("agent_session_save_work_type", { workType });
  window.dispatchEvent(new Event(CHANGED_EVENT));
  return saved;
}

/** Delete one of the user's types. Sessions that use it keep its text. */
export async function deleteWorkType(id: string): Promise<void> {
  await invoke<void>("agent_session_delete_work_type", { id });
  window.dispatchEvent(new Event(CHANGED_EVENT));
}

/** Drop the user's edits to a built-in type. Resolves to the original. Sessions that use the edited one keep its text. */
export async function restoreWorkType(id: string): Promise<WorkType> {
  await deleteWorkType(id);
  const original = (await listWorkTypes()).types.find((t) => t.id === id);
  if (!original) throw new Error("The original is missing");
  return original;
}

/**
 * Every work type, read again after each change. `types` always holds General.
 * Until `loaded`, that is the shipped General and not the user's edited one.
 */
export function useWorkTypes(): WorkTypeList & { loaded: boolean } {
  const [list, setList] = useState<WorkTypeList & { loaded: boolean }>({ types: [GENERAL_WORK_TYPE], problem: null, loaded: false });
  useEffect(() => {
    // Only the newest read counts, so a slow one cannot bring back an old list.
    let latest = 0;
    const reload = () => {
      const mine = ++latest;
      listWorkTypes()
        .then((found) => {
          if (mine === latest) setList({ ...found, loaded: true });
        })
        .catch((e: unknown) => {
          if (mine === latest) setList((now) => ({ ...now, problem: `Could not read the work types: ${String(e)}` }));
        });
    };
    reload();
    window.addEventListener(CHANGED_EVENT, reload);
    return () => {
      latest = -1;
      window.removeEventListener(CHANGED_EVENT, reload);
    };
  }, []);
  return list;
}
