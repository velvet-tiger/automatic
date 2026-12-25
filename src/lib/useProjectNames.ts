import { useCallback, useEffect, useMemo, useState } from "react";
import type { ProjectSummary } from "../pages/workspace/projects/types";
import { loadProjectSummaries, projectLabelFor, projectLabels, projectLabelText } from "./projectIdentity";

/** Every registered project, and the label to show for each. */
export interface ProjectNames {
  /** Null until the first read succeeds. */
  summaries: ProjectSummary[] | null;
  /** Why the last read failed, or null. */
  error: string | null;
  /** Reads the projects again. Never rejects: a failure is in `error`. */
  reload: () => Promise<void>;
  /** The label for a project. It is the plain name while the projects are not loaded. */
  projectName: (localKey: string | null, name: string) => string;
}

/** Reads the projects on mount, to tell apart two that share a name. */
export function useProjectNames(): ProjectNames {
  const [summaries, setSummaries] = useState<ProjectSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async () => {
    setError(null);
    try {
      setSummaries(await loadProjectSummaries());
    } catch (err: unknown) {
      setError(`Projects could not be loaded: ${err}`);
    }
  }, []);
  useEffect(() => void reload(), [reload]);

  const labels = useMemo(() => projectLabels(summaries ?? [], { markArchived: false }), [summaries]);
  const projectName = useCallback(
    (localKey: string | null, name: string) =>
      localKey === null ? name : projectLabelText(projectLabelFor(labels, localKey, name)),
    [labels],
  );
  return { summaries, error, reload, projectName };
}
