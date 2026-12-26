import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { collectProjectNotices } from "../../../workspace/projects/notices";
import { checkErrorText } from "../../../workspace/projects/helpers";
import type {
  DriftReport,
  Project,
  ProjectNotice,
  ProjectProblemsReport,
} from "../../../workspace/projects/types";
import type { Context } from "../../../workspace/contexts/types";
import { parseDriftReport, parseProblemsReport, parseProject } from "./parse";

/** How often the rail checks the project for drift and problems while mounted. */
export const HEALTH_CHECK_MS = 60_000;

export interface RailProject {
  /** The project record, or null while it loads or after a failed first load. */
  project: Project | null;
  /** Why the project could not be read, when there is no record to show. */
  projectError: string | null;
  /** Why the last read failed while an earlier record is still shown. */
  refreshError: string | null;
  reloadProject: () => Promise<void>;
  /** Every context in the library, for names and descriptions. */
  library: Context[];
  /** Pages in each local context's own documentation, by slug. */
  pageCounts: Record<string, number>;
  notices: ProjectNotice[];
  /** When the last health check finished. */
  checkedAt: Date | null;
  /**
   * Check the project for drift and problems now. Resolves with the drift
   * result of this check, even when a newer check has already replaced it
   * on screen.
   */
  recheck: () => Promise<DriftCheck>;
}

/** One drift check: the report, or why it could not be made. */
export interface DriftCheck {
  report: DriftReport | null;
  error: string | null;
}

/**
 * Reads a session's project for the rail: the project record (with the
 * contexts and profiles waiting for this checkout), the context library,
 * and a drift and problems check when the session opens and every
 * HEALTH_CHECK_MS while mounted. Reads nothing while `enabled` is false.
 * Side effects: Tauri calls only.
 */
export function useRailProject(projectKey: string, enabled: boolean): RailProject {
  const [project, setProject] = useState<Project | null>(null);
  const [projectError, setProjectError] = useState<string | null>(null);
  const [refreshError, setRefreshError] = useState<string | null>(null);
  // Whether a record is on screen, read by the catch below without re-creating reloadProject.
  const hasProject = useRef(false);
  const [library, setLibrary] = useState<Context[]>([]);
  const [pageCounts, setPageCounts] = useState<Record<string, number>>({});
  const [drift, setDrift] = useState<{ report: DriftReport | null; error: string | null }>({ report: null, error: null });
  const [problems, setProblems] = useState<{ report: ProjectProblemsReport | null; error: string | null }>({
    report: null,
    error: null,
  });
  const [checkedAt, setCheckedAt] = useState<Date | null>(null);
  const mounted = useRef(true);
  // Checks overlap: the timer's check can still be running when a sync
  // starts its own. Only the newest check may set what the rail shows.
  const checkSeq = useRef(0);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const reloadProject = useCallback(async () => {
    if (!enabled) return;
    try {
      const raw = await invoke<string>("read_project", { name: projectKey, includePending: true });
      const parsed = parseProject(raw);
      if (!mounted.current) return;
      hasProject.current = true;
      setProject(parsed);
      setProjectError(null);
      setRefreshError(null);
    } catch (e: unknown) {
      if (!mounted.current) return;
      // A failed refresh keeps the last record, so the rail does not
      // collapse to the error row on every popover or turn end.
      if (hasProject.current) {
        setRefreshError(checkErrorText(e));
        return;
      }
      setProject(null);
      setProjectError(checkErrorText(e));
    }
  }, [projectKey, enabled]);

  const recheck = useCallback(async (): Promise<DriftCheck> => {
    const seq = ++checkSeq.current;
    const [driftResult, problemsResult] = await Promise.allSettled([
      invoke<string>("check_project_drift", { name: projectKey }),
      invoke<string>("check_project_problems", { name: projectKey }),
    ]);
    const driftCheck = parseCheck(driftResult, parseDriftReport);
    if (!mounted.current || seq !== checkSeq.current) return driftCheck;
    setDrift(driftCheck);
    setProblems(parseCheck(problemsResult, parseProblemsReport));
    setCheckedAt(new Date());
    return driftCheck;
  }, [projectKey]);

  useEffect(() => {
    void reloadProject();
  }, [reloadProject]);

  // A project without agents cannot drift, but it can still name skills the
  // library no longer has. `collectProjectNotices` leaves out what does not apply.
  const checkable = enabled && Boolean(project?.directory);
  useEffect(() => {
    if (!checkable) return;
    void recheck();
    const timer = setInterval(() => void recheck(), HEALTH_CHECK_MS);
    return () => clearInterval(timer);
  }, [checkable, recheck]);

  useEffect(() => {
    if (!enabled) return;
    let current = true;
    invoke<Context[]>("list_contexts")
      .then(async (contexts) => {
        if (!current || !Array.isArray(contexts)) return;
        setLibrary(contexts);
        setPageCounts(await countPages(contexts));
      })
      .catch((e: unknown) => console.warn("[context-rail] could not list the contexts", e));
    return () => {
      current = false;
    };
  }, [projectKey, enabled]);

  // An archived project is not synced either, so its notices offer no sync.
  const readOnly =
    project?.local_read_only === true || Boolean(project?.read_only_owner) || project?.local_archived === true;
  const notices = project
    ? collectProjectNotices({
        project,
        selectedKey: projectKey,
        isCreating: false,
        dirty: false,
        readOnly,
        driftReport: drift.report,
        driftCheckError: drift.error,
        problemsReport: problems.report,
        problemsCheckError: problems.error,
        checksKey: projectKey,
      })
    : [];

  return { project, projectError, refreshError, reloadProject, library, pageCounts, notices, checkedAt, recheck };
}

/** A settled check as a report, or as the reason it failed. A reply `parse` refuses is a failure. */
function parseCheck<T>(
  result: PromiseSettledResult<string>,
  parse: (raw: string) => T,
): { report: T | null; error: string | null } {
  if (result.status === "rejected") return { report: null, error: checkErrorText(result.reason) };
  try {
    return { report: parse(result.value), error: null };
  } catch (e: unknown) {
    return { report: null, error: checkErrorText(e) };
  }
}

/**
 * Count each local context's documentation pages. A count that cannot be
 * read is left out, so the panel shows the context without a number.
 */
async function countPages(contexts: Context[]): Promise<Record<string, number>> {
  const counts: Record<string, number> = {};
  await Promise.all(
    contexts.map(async (context) => {
      if (context.location !== "local") return;
      const pages = context.sources.find((s) => s.kind === "documentation");
      if (!pages) return;
      try {
        const list = await invoke<string[]>("list_context_documentation_pages", {
          slug: context.slug,
          sourceId: pages.id,
        });
        if (Array.isArray(list)) counts[context.slug] = list.length;
      } catch (e: unknown) {
        console.warn(`[context-rail] could not count the pages of '${context.slug}'`, e);
      }
    }),
  );
  return counts;
}
