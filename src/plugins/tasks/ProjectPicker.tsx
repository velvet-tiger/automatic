import { useEffect, useState } from "react";
import { Check, Loader2, Search } from "lucide-react";
import { listLinearProjects, toTaskError } from "./api";
import { BOX, BUTTON } from "./parts";
import type { LinearProjects, NamedId, TaskError } from "./types";

/** How long the typing must pause before a search is sent. */
export const SEARCH_DELAY_MS = 300;

/** Finds and chooses one of the Linear projects `account` can see. Remount it for another account. */
export function ProjectPicker({
  account,
  chosen,
  onChoose,
}: {
  account: string;
  chosen: NamedId | null;
  onChoose: (project: NamedId) => void;
}) {
  const [search, setSearch] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [found, setFound] = useState<LinearProjects | null>(null);
  const [error, setError] = useState<TaskError | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    // A later search makes this one's answer worthless.
    let current = true;
    setLoading(true);
    const timer = setTimeout(
      () => {
        listLinearProjects(account, search)
          .then(
            (projects) => {
              if (!current) return;
              setFound(projects);
              setError(null);
            },
            (raised: unknown) => {
              if (current) setError(toTaskError(raised));
            },
          )
          .finally(() => {
            if (current) setLoading(false);
          });
      },
      search === "" ? 0 : SEARCH_DELAY_MS,
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [account, search, attempt]);

  return (
    <div className={BOX}>
      <label className="flex items-center gap-2 border-b border-border-strong/40 ui2:border-line px-4 py-2.5 text-text-muted">
        <Search size={13} className="shrink-0" aria-hidden="true" />
        <input
          type="search"
          aria-label="Find a Linear project"
          placeholder="Find a Linear project"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          className="min-w-0 flex-1 bg-transparent text-[12px] text-text-base outline-hidden placeholder:text-text-muted"
        />
        {loading && <Loader2 size={13} className="shrink-0 animate-spin" aria-label="Loading projects" />}
      </label>
      {error !== null ? (
        <div role="alert" className="flex items-center gap-3 px-4 py-2.5 text-[12px] text-text-base">
          <span className="min-w-0 flex-1 break-words">{error.message}</span>
          <button type="button" className={BUTTON} disabled={loading} onClick={() => setAttempt((n) => n + 1)}>
            Try again
          </button>
        </div>
      ) : (
        <ul aria-label="Linear projects" className="max-h-64 overflow-y-auto custom-scrollbar py-1">
          {found?.projects.map((project) => {
            const on = project.id === chosen?.id;
            return (
              <li key={project.id}>
                <button
                  type="button"
                  aria-pressed={on}
                  onClick={() => onChoose(project)}
                  className="flex w-full items-center gap-2 px-4 py-1.5 text-left text-[12px] text-text-base hover:bg-surface-hover"
                >
                  <Check size={12} className={`shrink-0 text-brand ${on ? "" : "opacity-0"}`} aria-hidden="true" />
                  <span className="min-w-0 truncate">{project.name}</span>
                </button>
              </li>
            );
          })}
          {found?.projects.length === 0 && !loading && (
            <li className="px-4 py-1.5 text-[12px] text-text-muted">
              {search.trim() === "" ? "This account can see no projects." : "No project matches."}
            </li>
          )}
          {found?.more && <li className="px-4 py-1.5 text-[11px] text-text-muted">There are more projects. Type a name to find one.</li>}
        </ul>
      )}
    </div>
  );
}
