import { useState, type SetStateAction } from "react";
import type { Project } from "../types";

/** What the editor holds in memory, and whose it is. */
export interface HeldProject {
  /** The project's identifier, or null for the one the wizard creates. */
  key: string | null;
  project: Project | null;
  dirty: boolean;
}

/**
 * Holds the project being edited together with the key it was read under.
 *
 * The open project can change before the new one is read, and that read can
 * fail. The held copy then belongs to another project, so it is not returned:
 * nothing can show it, or save it under the wrong key.
 *
 * `setProject` and `setDirty` belong to the project of the render they come
 * from. Called later, by slow work, they do nothing once another project is
 * held. Use `hold` for a project that was read.
 *
 * @param openKey The open project, or null in the wizard.
 */
export function useHeldProject(openKey: string | null, initial: () => Project | null) {
  const [held, hold] = useState<HeldProject>(() => ({ key: openKey, project: initial(), dirty: false }));
  const own = held.key === openKey;
  const change = (next: (current: HeldProject) => Partial<HeldProject>) =>
    hold((current) => (current.key === openKey ? { ...current, ...next(current) } : current));
  return {
    /** The open project, or null until it has been read. */
    project: own ? held.project : null,
    dirty: own && held.dirty,
    /** What is held, even if it is not the open project's. */
    held,
    hold,
    setProject: (next: SetStateAction<Project | null>) =>
      change((current) => ({ project: typeof next === "function" ? next(current.project) : next })),
    setDirty: (dirty: boolean) => change(() => ({ dirty })),
  };
}
