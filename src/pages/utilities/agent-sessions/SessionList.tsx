import { useState, type ReactNode } from "react";
import { Archive, ArchiveRestore, ChevronDown, ChevronRight, Plus, Trash2 } from "lucide-react";
import {
  groupSessions,
  groupSessionsByProject,
  isArchivedSession,
  projectPillClass,
  saveGrouping,
  savedGrouping,
  SESSION_GROUPINGS,
  SESSION_GROUPS,
  type SessionGrouping,
  type SessionSummary,
} from "../../../lib/agentSessions";
import { useAgentSessions } from "./AgentSessionsProvider";
import { FooterSelect } from "./Composer";
import SessionDot from "./SessionDot";
import SessionStatus from "./SessionStatus";
import { NEW_SESSION_SHORTCUT_LABEL } from "./useNewSessionShortcut";

/** An action on a saved session's row. */
type SessionAction = "archive" | "delete";

/** A row action waiting for the user to confirm it. */
type PendingAction = { sessionId: string; action: SessionAction };

/**
 * The Workspace sidebar: a button to start a session, then the saved
 * sessions grouped by what they need: the ones waiting on the user first,
 * then working, waiting for a message, and ended. Selecting one opens it
 * in the main pane.
 *
 * Hovering a session shows Archive and Delete. Delete always asks first.
 * Archiving asks first when the session is mid-turn or waiting on the user,
 * because ending it cuts that work off. Archiving or deleting a running
 * session ends it first. Archived sessions leave the groups and sit in a
 * collapsed group at the bottom, where Unarchive and Delete show. A running
 * archived session shows Delete only, until it ends.
 * When a project is selected in the project column, only its sessions show.
 *
 * With All projects selected, each row shows its project as a coloured pill,
 * and a Group by picker switches between grouping by status and by project.
 * Grouped by project, each heading names the project, so rows drop the pill.
 * The choice is remembered.
 */
export default function SessionList({ onShowSessions }: {
  /** Shows the Agent Sessions pane, for when another tab is in front. */
  onShowSessions: () => void;
}) {
  const { sessions, feed, open, showNew, projectName, agentLabel, projectFilter, setArchived, removeSession } =
    useAgentSessions();
  const [pending, setPending] = useState<PendingAction | null>(null);
  const [archivedShown, setArchivedShown] = useState(false);
  const [grouping, setGrouping] = useState<SessionGrouping>(savedGrouping);
  const selectedId = feed?.sessionId ?? null;
  const allProjects = projectFilter === null;
  const byProject = allProjects && grouping === "project";
  const visible = allProjects ? sessions : sessions.filter((s) => s.project === projectFilter);
  const listed = visible.filter((s) => !isArchivedSession(s));
  const archived = visible.filter(isArchivedSession);
  const groups = groupSessions(listed);

  const chooseGrouping = (next: SessionGrouping) => {
    setGrouping(next);
    saveGrouping(next);
  };

  const runAction = async (session: SessionSummary, action: SessionAction) => {
    setPending(null);
    if (action === "archive") await setArchived(session.id, true);
    else await removeSession(session.id);
  };

  /** Runs the action now, or asks first when it deletes or cuts off work in progress. */
  const requestAction = (session: SessionSummary, action: SessionAction) => {
    const cutsOffWork = session.running && session.activity !== "waiting";
    if (action === "delete" || cutsOffWork) setPending({ sessionId: session.id, action });
    else void runAction(session, action);
  };

  /** A session row. `showProject` adds the project pill, for rows whose heading does not name the project. */
  const row = (session: SessionSummary, showProject: boolean) => (
    <li key={session.id} className="group relative">
      <button
        onClick={() => {
          onShowSessions();
          void open(session.id);
        }}
        className={`w-full text-left px-3 py-1.5 rounded-md transition-colors ${
          session.id === selectedId ? "bg-bg-sidebar" : "hover:bg-bg-sidebar"
        }`}
      >
        <div className="text-[13px] font-medium text-text-base truncate">{session.title ?? "New session"}</div>
        <SessionStatus session={session}>
          {agentLabel(session.agent)}
          {showProject && (
            <>
              {" "}
              <span
                data-project-pill
                className={`inline-block max-w-[60%] align-bottom truncate px-1.5 rounded text-[10px] font-medium leading-4 text-text-base ${projectPillClass(session.project)}`}
              >
                {projectName(session.project)}
              </span>
            </>
          )}
        </SessionStatus>
      </button>
      <div className="absolute right-1 top-1 flex items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
        {session.archived ? (
          // A running archived session stays archived until it ends, so it offers no Unarchive.
          !session.running && (
            <RowAction label="Unarchive session" onClick={() => void setArchived(session.id, false)}>
              <ArchiveRestore size={13} />
            </RowAction>
          )
        ) : (
          <RowAction label="Archive session" onClick={() => requestAction(session, "archive")}>
            <Archive size={13} />
          </RowAction>
        )}
        <RowAction label="Delete session" danger onClick={() => requestAction(session, "delete")}>
          <Trash2 size={13} />
        </RowAction>
      </div>
      {pending?.sessionId === session.id && (
        <div className="flex items-center gap-2 px-3 pb-1.5 text-[11px]">
          <span className="text-text-muted">{session.running ? "Stops the session first." : "Are you sure?"}</span>
          <button
            onClick={() => void runAction(session, pending.action)}
            className="px-2 py-0.5 font-medium text-white bg-danger hover:bg-danger-hover rounded transition-colors"
          >
            {pending.action === "archive" ? "Archive" : "Delete"}
          </button>
          <button
            onClick={() => setPending(null)}
            className="px-2 py-0.5 text-text-muted hover:text-text-base bg-bg-sidebar hover:bg-surface rounded transition-colors"
          >
            Cancel
          </button>
        </div>
      )}
    </li>
  );

  return (
    <div className="space-y-3">
      <ul className="space-y-0.5">
        <li>
          <button
            onClick={() => {
              onShowSessions();
              showNew();
            }}
            title={`New session (${NEW_SESSION_SHORTCUT_LABEL})`}
            className={`w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium transition-colors ${
              selectedId === null ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
            }`}
          >
            <Plus size={14} className="shrink-0" />
            <span className="flex-1 text-left">New session</span>
          </button>
        </li>
      </ul>
      {allProjects && (
        <div className="flex items-center gap-1 px-1.5 text-[11px] text-text-muted">
          <span className="pl-1.5">Group by</span>
          <FooterSelect label="Group by" value={grouping} options={[...SESSION_GROUPINGS]} onChange={chooseGrouping} />
        </div>
      )}
      {byProject
        ? groupSessionsByProject(listed, projectName).map((group) => (
            <div key={group.project}>
              <p className="flex items-center gap-1.5 px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
                {group.state !== null && <SessionDot state={group.state} />}
                <span className="truncate">{group.name}</span>
              </p>
              <ul className="space-y-0.5">{group.sessions.map((s) => row(s, false))}</ul>
            </div>
          ))
        : SESSION_GROUPS.map(({ key, title }) => {
            const members = groups[key];
            return (
              members.length > 0 && (
                <div key={key}>
                  <p
                    className={`px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider ${
                      key === "needsYou" ? "text-warning" : "text-text-muted"
                    }`}
                  >
                    {title}
                  </p>
                  <ul className="space-y-0.5">{members.map((s) => row(s, allProjects))}</ul>
                </div>
              )
            );
          })}
      {archived.length > 0 && (
        <div>
          <button
            type="button"
            onClick={() => setArchivedShown((shown) => !shown)}
            aria-expanded={archivedShown}
            className="w-full flex items-center gap-1 px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted hover:text-text-base transition-colors"
          >
            {archivedShown ? <ChevronDown size={12} className="shrink-0" /> : <ChevronRight size={12} className="shrink-0" />}
            Archived ({archived.length})
          </button>
          {archivedShown && <ul className="space-y-0.5">{archived.map((s) => row(s, allProjects))}</ul>}
        </div>
      )}
      {projectFilter !== null && visible.length === 0 && (
        <p className="px-3 text-[12px] text-text-muted">No sessions in this project</p>
      )}
    </div>
  );
}

/** A small icon button on a session row. Shown on hover, or when focused. */
function RowAction({ label, danger = false, onClick, children }: {
  label: string;
  danger?: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      title={label}
      className={`p-1 rounded bg-bg-sidebar text-text-muted hover:bg-surface transition-colors ${
        danger ? "hover:text-danger" : "hover:text-text-base"
      }`}
    >
      {children}
    </button>
  );
}
