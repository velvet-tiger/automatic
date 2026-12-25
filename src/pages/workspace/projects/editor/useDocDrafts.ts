import { useCallback, useEffect, useRef, useState } from "react";

/** A note open in the editor. Every change makes a new object, so a late reply can tell whether its note is still the same. */
export interface OpenNote {
  /** The note's key in the docs index. */
  key: string;
  content: string;
  /** True while `content` has changes that are not saved. */
  dirty: boolean;
  loading: boolean;
}

/** What the user has open and typed in the Documentation tabs of one project. */
export interface DocDrafts {
  note: OpenNote | null;
  noteSaving: boolean;
  newNote: { open: boolean; name: string };
  path: { open: boolean; path: string; summary: string };
  link: { open: boolean; url: string; label: string };
}

/** Nothing open and nothing typed. */
export const NO_DRAFTS: DocDrafts = {
  note: null,
  noteSaving: false,
  newNote: { open: false, name: "" },
  path: { open: false, path: "", summary: "" },
  link: { open: false, url: "", label: "" },
};

/** Changes the drafts of one project. */
export type UpdateDrafts = (projectKey: string, change: (drafts: DocDrafts) => Partial<DocDrafts>) => void;

/**
 * Keeps the open note and the forms of the Documentation tabs per project, so
 * one project's text can be neither shown in nor saved to another. The drafts
 * of a project wait while another is open, and go when the project is removed.
 *
 * @returns The open project's drafts, and a function that changes a project's
 * drafts. A change for a project that is not open and has no drafts is
 * ignored, so work that ends late cannot bring back a removed project's.
 */
export function useDocDrafts(selectedKey: string | null): { drafts: DocDrafts; updateDrafts: UpdateDrafts } {
  const [byProject, setByProject] = useState<ReadonlyMap<string, DocDrafts>>(new Map());
  const selectedRef = useRef(selectedKey);
  selectedRef.current = selectedKey;

  useEffect(() => {
    const forget = (event: Event) => {
      const removed = (event as CustomEvent<{ local_key?: string } | null>).detail?.local_key;
      setByProject((all) => new Map([...all].filter(([projectKey]) => projectKey !== removed)));
    };
    window.addEventListener("project-removed", forget);
    return () => window.removeEventListener("project-removed", forget);
  }, []);

  const updateDrafts = useCallback<UpdateDrafts>((projectKey, change) => {
    const open = selectedRef.current === projectKey;
    setByProject((all) => {
      const drafts = all.get(projectKey) ?? (open ? NO_DRAFTS : null);
      return drafts === null ? all : new Map(all).set(projectKey, { ...drafts, ...change(drafts) });
    });
  }, []);

  return { drafts: (selectedKey !== null && byProject.get(selectedKey)) || NO_DRAFTS, updateDrafts };
}
