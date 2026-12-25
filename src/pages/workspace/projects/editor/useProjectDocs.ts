import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** The docs index of a project, `.automatic/docs.json`, by entry key. */
export type ProjectDocsData = Record<string, { path: string; summary: string }>;

export interface ProjectDocs {
  /** The open project's docs, or null until they have loaded. Without them nothing may be edited. */
  docs: ProjectDocsData | null;
  /** Why the open project's docs did not load, or null. */
  loadError: string | null;
  /** Why the last save of the open project's docs failed, or null. */
  saveError: string | null;
  /** True while the open project's docs are saved. */
  saving: boolean;
  dismissSaveError: () => void;
  /** Reads a project's docs. It never rejects: a failure is in `loadError`. */
  loadDocs: (projectKey: string) => Promise<void>;
  /**
   * Replaces the open project's docs. Does nothing until they have loaded, or
   * while another save runs. A failure is in `saveError`.
   *
   * @returns Whether the docs were saved.
   */
  saveDocs: (docs: ProjectDocsData) => Promise<boolean>;
}

type Loaded = { projectKey: string; docs: ProjectDocsData } | { projectKey: string; error: string };

/**
 * Loads and saves the docs index for the project editor.
 *
 * A save replaces the whole index, so an edit must start from the open
 * project's own docs. What was loaded carries its project, and it is dropped
 * when another project opens. Requests are counted per project, so a read for
 * a project that is no longer open cannot cancel the open project's read.
 */
export function useProjectDocs(selectedKey: string | null): ProjectDocs {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  const [failedSave, setFailedSave] = useState<{ projectKey: string; error: string } | null>(null);
  const [savingKeys, setSavingKeys] = useState<ReadonlySet<string>>(new Set());
  const requests = useRef(new Map<string, number>());
  const selectedRef = useRef(selectedKey);
  selectedRef.current = selectedKey;

  /** Makes every reply still under way for the project out of date. */
  const nextRequest = (projectKey: string): number => {
    const request = (requests.current.get(projectKey) ?? 0) + 1;
    requests.current.set(projectKey, request);
    return request;
  };

  useLayoutEffect(() => {
    return () => {
      if (selectedKey !== null) nextRequest(selectedKey);
      setLoaded(null);
      setFailedSave(null);
    };
  }, [selectedKey]);

  const loadDocs = useCallback(async (projectKey: string) => {
    const request = nextRequest(projectKey);
    // The selection is compared when the reply arrives, because a load can start just before its project is selected.
    const isWanted = () => requests.current.get(projectKey) === request && selectedRef.current === projectKey;
    // A new try after a failure shows as loading.
    setLoaded((held) => (held?.projectKey === projectKey && "error" in held ? null : held));
    try {
      const docs = JSON.parse(await invoke<string>("get_project_docs", { name: projectKey })) as ProjectDocsData;
      if (isWanted()) setLoaded({ projectKey, docs });
    } catch (err: unknown) {
      if (!isWanted()) return;
      console.error("Failed to load project docs:", err);
      setLoaded({ projectKey, error: String(err) });
    }
  }, []);

  const current = loaded !== null && loaded.projectKey === selectedKey ? loaded : null;
  const docs = current !== null && "docs" in current ? current.docs : null;
  const saving = selectedKey !== null && savingKeys.has(selectedKey);

  const saveDocs = async (next: ProjectDocsData): Promise<boolean> => {
    const projectKey = selectedKey;
    if (projectKey === null || docs === null || saving) return false;
    setSavingKeys((keys) => new Set(keys).add(projectKey));
    setFailedSave(null);
    try {
      await invoke("save_project_docs_raw", { name: projectKey, content: JSON.stringify(next, null, 2) });
      // Only now, because a read under way still counts when the save fails.
      nextRequest(projectKey);
      if (selectedRef.current === projectKey) setLoaded({ projectKey, docs: next });
      return true;
    } catch (err: unknown) {
      console.error("Failed to save project docs:", err);
      if (selectedRef.current === projectKey) setFailedSave({ projectKey, error: String(err) });
      return false;
    } finally {
      setSavingKeys((keys) => new Set([...keys].filter((key) => key !== projectKey)));
    }
  };

  return {
    docs,
    loadError: current !== null && "error" in current ? current.error : null,
    saveError: failedSave !== null && failedSave.projectKey === selectedKey ? failedSave.error : null,
    saving,
    dismissSaveError: () => setFailedSave(null),
    loadDocs,
    saveDocs,
  };
}
