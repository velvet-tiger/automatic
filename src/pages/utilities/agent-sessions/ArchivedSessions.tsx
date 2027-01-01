import { useState } from "react";
import { ArchiveRestore, Search, Trash2 } from "lucide-react";
import { FooterSelect } from "../../../components/FooterSelect";
import { projectPillClass, sessionsForProject, sessionsForProjects, whenLabel, type SessionSummary } from "../../../lib/agentSessions";
import { UI2_BUTTON, UI2_PAGE_TITLE, UI2_QUIET, UI2_SEARCH } from "../../../lib/ui2Classes";
import { useAgentSessions } from "./AgentSessionsProvider";
import { ARCHIVE_PAGE_SIZE, archiveSections, filterArchived, type StartedBy } from "./archiveFilter";

const STARTED_BY: { value: StartedBy; label: string }[] = [
  { value: "anyone", label: "Started by anyone" },
  { value: "user", label: "Started by you" },
  { value: "orchestrator", label: "Started by an orchestrator" },
];

/** The project picker's value for every project. No project has an empty key. */
const EVERY_PROJECT = "";

const BUTTON = `px-3 py-1 text-[12px] rounded border border-border-strong/40 text-text-base hover:bg-bg-sidebar transition-colors disabled:opacity-50 ${UI2_BUTTON}`;

const count = (n: number) => `${n.toLocaleString()} ${n === 1 ? "session" : "sessions"}`;

/**
 * The Archive page: every archived session of the open project, or of the
 * projects in view, with search, filters and bulk delete. Rows sit under date
 * headings and load a page at a time.
 *
 * Select all takes every session that matches, shown or not. A selected
 * session that a filter hides is never deleted: only what matches counts.
 */
export default function ArchivedSessions() {
  const { sessions, projectFilter, scopeFilter, projects, projectName, agentLabel, open, setArchived, removeArchived } = useAgentSessions();
  const [text, setText] = useState("");
  const [project, setProject] = useState(EVERY_PROJECT);
  const [startedBy, setStartedBy] = useState<StartedBy>("anyone");
  const [shown, setShown] = useState(ARCHIVE_PAGE_SIZE);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  /** The sessions waiting for the user to confirm their delete, or null. */
  const [confirming, setConfirming] = useState<readonly string[] | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const inView =
    projectFilter !== null
      ? sessionsForProject(sessions, projectFilter, projectName(projectFilter))
      : scopeFilter !== null
        ? sessionsForProjects(sessions, scopeFilter, projectName)
        : sessions;
  const projectKey = (project: string) =>
    (projects.find((p) => p.key === project) ?? projects.find((p) => p.name === project))?.key ?? project;
  const everyArchived = filterArchived(inView, { text: "", project: null, startedBy: "anyone" }, projectKey);
  // Two projects can share a name, so the folder tells those apart.
  const projectLabel = (key: string) => {
    const name = projectName(key);
    const own = projects.find((p) => p.key === key);
    return own && projects.some((p) => p.key !== key && p.name === name) ? `${name} (${own.directory})` : name;
  };
  const projectChoices = [...new Set(everyArchived.map((s) => projectKey(s.project)))]
    .map((key) => ({ value: key, label: projectLabel(key) }))
    .sort((a, b) => a.label.localeCompare(b.label));
  // The chosen project's last session may have gone.
  const shownProject = projectChoices.some((c) => c.value === project) ? project : EVERY_PROJECT;
  const matching = filterArchived(
    everyArchived,
    { text, project: shownProject === EVERY_PROJECT ? null : shownProject, startedBy },
    projectKey,
  );
  const selected = matching.filter((s) => chosen.has(s.id)).map((s) => s.id);
  // Only what still matches: the view can change to another group while this asks.
  const toDelete = confirming === null ? [] : matching.filter((s) => confirming.includes(s.id)).map((s) => s.id);
  const allSelected = matching.length > 0 && selected.length === matching.length;

  /** Apply a filter change, back at the first page and with nothing to confirm. */
  const refilter = (change: () => void) => {
    change();
    setShown(ARCHIVE_PAGE_SIZE);
    setConfirming(null);
  };

  const toggle = (id: string) => {
    setConfirming(null);
    setChosen((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  };

  const toggleAll = () => {
    setConfirming(null);
    setChosen(allSelected ? new Set() : new Set(matching.map((s) => s.id)));
  };

  const deleteConfirmed = async (ids: readonly string[]) => {
    setProblem(null);
    setDeleting(true);
    try {
      setProblem(await removeArchived(ids));
    } finally {
      setDeleting(false);
      setConfirming(null);
    }
  };

  const row = (session: SessionSummary) => {
    const title = session.title ?? "New session";
    return (
      <li key={session.id} className="group flex items-center gap-3 px-2 py-1.5 rounded-md hover:bg-bg-sidebar ui2:hover:bg-hovered">
        <input
          type="checkbox"
          aria-label={`Select ${title}`}
          checked={chosen.has(session.id)}
          disabled={deleting}
          onChange={() => toggle(session.id)}
          className="h-4 w-4 shrink-0 accent-brand"
        />
        <button type="button" onClick={() => void open(session.id)} className="flex-1 min-w-0 text-left">
          <span className="block truncate text-[13px] font-medium text-text-base">
            {session.externalRef && <span className="mr-1 text-[11.5px] font-normal text-text-muted">{session.externalRef}</span>}
            {title}
          </span>
          <span className="block truncate text-[11px] text-text-muted">
            {agentLabel(session.agent)}
            {projectFilter === null && (
              <>
                {" · "}
                <span className={`px-1.5 rounded text-[10px] font-medium text-text-base ${projectPillClass(session.project)}`}>
                  {projectName(session.project)}
                </span>
              </>
            )}
          </span>
        </button>
        <span className="shrink-0 text-[11px] tabular-nums text-text-muted">{whenLabel(session.updatedAt)}</span>
        <button
          type="button"
          aria-label={`Unarchive ${title}`}
          title="Unarchive"
          disabled={deleting}
          onClick={() => void setArchived(session.id, false, "sessionList")}
          className="shrink-0 p-1 rounded text-text-muted hover:text-text-base disabled:opacity-50"
        >
          <ArchiveRestore size={13} />
        </button>
        <button
          type="button"
          aria-label={`Delete ${title}`}
          title="Delete"
          disabled={deleting}
          onClick={() => setConfirming([session.id])}
          className="shrink-0 p-1 rounded text-text-muted hover:text-danger disabled:opacity-50"
        >
          <Trash2 size={13} />
        </button>
      </li>
    );
  };

  const confirmingTitle =
    toDelete.length === 1 ? `"${matching.find((s) => s.id === toDelete[0])?.title ?? "New session"}"` : null;

  return (
    <div className="flex-1 min-w-0 flex flex-col">
      <div className="px-6 pt-5 pb-3 space-y-3 border-b border-border-strong/40 ui2:border-line">
        <h2 className={`text-lg font-medium text-text-base ${UI2_PAGE_TITLE}`}>
          Archived sessions <span className={`text-[13px] font-normal text-text-muted ${UI2_QUIET}`}>{everyArchived.length.toLocaleString()}</span>
        </h2>
        <div className="flex flex-wrap items-center gap-3">
          <label className={`flex flex-1 min-w-48 items-center gap-2 px-2.5 py-1 rounded border border-border-strong/40 text-text-muted ${UI2_SEARCH}`}>
            <Search size={13} className="shrink-0" />
            <input
              type="search"
              aria-label="Search archived sessions"
              placeholder="Search titles"
              value={text}
              disabled={deleting}
              onChange={(e) => refilter(() => setText(e.target.value))}
              className="flex-1 min-w-0 bg-transparent text-[13px] text-text-base outline-none"
            />
          </label>
          {projectFilter === null && (
            <FooterSelect
              label="Project"
              value={shownProject}
              options={[{ value: EVERY_PROJECT, label: "All projects" }, ...projectChoices]}
              disabled={deleting}
              onChange={(next) => refilter(() => setProject(next))}
              align="end"
            />
          )}
          <FooterSelect
            label="Started by"
            value={startedBy}
            options={STARTED_BY}
            disabled={deleting}
            onChange={(next) => refilter(() => setStartedBy(next))}
            align="end"
          />
        </div>
        <div className="flex min-h-7 flex-wrap items-center gap-3 px-2 text-[12px] text-text-muted">
          <label className="flex items-center gap-3">
            <input
              type="checkbox"
              checked={allSelected}
              disabled={deleting || matching.length === 0}
              onChange={toggleAll}
              className="h-4 w-4 accent-brand"
            />
            Select all {matching.length.toLocaleString()}
          </label>
          {toDelete.length > 0 ? (
            <>
              <span className="text-text-base">Delete {confirmingTitle ?? count(toDelete.length)} for good?</span>
              <button
                type="button"
                disabled={deleting}
                onClick={() => void deleteConfirmed(toDelete)}
                className="px-3 py-1 font-medium text-white bg-danger hover:bg-danger-hover rounded transition-colors disabled:opacity-50"
              >
                {deleting ? "Deleting…" : "Delete"}
              </button>
              <button type="button" disabled={deleting} onClick={() => setConfirming(null)} className={BUTTON}>
                Cancel
              </button>
            </>
          ) : (
            selected.length > 0 && (
              <button type="button" onClick={() => setConfirming(selected)} className={BUTTON}>
                Delete {count(selected.length)}
              </button>
            )
          )}
        </div>
        {problem && (
          <p role="alert" className="px-2 text-[12px] text-danger ui2:text-danger-text">
            {problem}
          </p>
        )}
      </div>
      <div className="flex-1 min-h-0 overflow-y-auto px-6 py-3 space-y-4">
        {matching.length === 0 && (
          <p className="px-2 text-[13px] text-text-muted">
            {everyArchived.length === 0 ? "No archived sessions." : "No archived sessions match."}
          </p>
        )}
        {archiveSections(matching.slice(0, shown)).map((section) => (
          <section key={section.title}>
            <h3 className="px-2 mb-1 text-[11px] font-medium text-text-muted">{section.title}</h3>
            <ul>{section.sessions.map(row)}</ul>
          </section>
        ))}
        {matching.length > shown && (
          <button type="button" onClick={() => setShown((n) => n + ARCHIVE_PAGE_SIZE)} className={BUTTON}>
            Show more
          </button>
        )}
      </div>
    </div>
  );
}
