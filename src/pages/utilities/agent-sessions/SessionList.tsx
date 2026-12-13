import { useCallback, useState, type ReactNode } from "react";
import { Archive, ArchiveRestore, ChevronDown, ChevronRight, Plus, Trash2 } from "lucide-react";
import {
  groupSessions,
  groupSessionsByProject,
  isArchivedSession,
  isCompleteSession,
  projectPillClass,
  saveGrouping,
  savedGrouping,
  sessionsForProject,
  sessionsForProjects,
  SESSION_GROUPINGS,
  SESSION_GROUPS,
  type SessionGroups,
  type SessionGrouping,
  type SessionSummary,
} from "../../../lib/agentSessions";
import { useAgentSessions } from "./AgentSessionsProvider";
import { FooterSelect } from "../../../components/FooterSelect";
import { orchestratorNeeds, orchestratorsForView, plainText, type OrchestratorNeed } from "../../../lib/orchestrators";
import OrchestratorList from "./OrchestratorList";
import SessionDot from "./SessionDot";
import SessionContextMenu from "./SessionContextMenu";
import SessionStatus from "./SessionStatus";
import SessionTitleInput from "./SessionTitleInput";
import { NEW_SESSION_SHORTCUT_LABEL } from "./useNewSessionShortcut";

/** An action on a saved session's row. */
type SessionAction = "archive" | "delete" | "hold";

/** A row action waiting for the user to confirm it. */
type PendingAction = { sessionId: string; action: SessionAction };

/** The context menu, open for one session at a point on screen. */
type OpenMenu = { sessionId: string; x: number; y: number };

/**
 * The colour of each status heading. It matches the dot on the group's rows
 * (see SessionDot). Earlier has no dot, so its heading stays muted.
 */
const HEADING_TONE: Record<keyof SessionGroups, string> = {
  needsYou: "text-warning",
  waiting: "text-success",
  working: "text-brand",
  onHold: "text-on-hold",
  complete: "text-text-muted",
  earlier: "text-text-muted",
};

/** The confirm button's words for each action. */
const CONFIRM_LABEL: Record<SessionAction, string> = {
  archive: "Archive",
  delete: "Delete",
  hold: "Put on hold",
};

/**
 * The session list in a project's Sessions area: a button to start a session, then the saved
 * sessions grouped by what they need: the ones waiting on the user first,
 * then working, waiting for a message, held, complete, and the rest. Selecting one opens it
 * in the main pane.
 *
 * Right-clicking a session, or pressing the Menu key on it, opens a menu with
 * Rename, Mark complete or Mark not complete, and Put on hold or Remove from
 * hold. Rename turns the title into a text box and never stops the session.
 * Holding ends a running session first, and asks first when the session is
 * mid-turn or waiting on the user. A held session sits in On hold until the
 * user sends it a message or resumes it. A session is complete when its work
 * was merged or finished, unless the user marked it otherwise. A complete
 * session that is not running or held sits in Complete.
 *
 * Hovering a session shows Archive and Delete. Delete always asks first.
 * Archiving asks first when the session is mid-turn or waiting on the user,
 * because ending it cuts that work off. Archiving or deleting a running
 * session ends it first. Archived sessions leave the groups and sit in a
 * collapsed group at the bottom, where Unarchive and Delete show. A running
 * archived session shows Delete only, until it ends.
 * When a project is open (the provider's `projectFilter`), only its sessions show.
 *
 * In the All sessions view (a null `projectFilter`), `scopeFilter` limits the list to some
 * projects, such as a group's members. Each row shows its project as a coloured pill,
 * and a Group by picker switches between grouping by status and by project.
 * Grouped by project, each heading names the project, so rows drop the pill.
 * Headings carry no status dot, because each row already shows its own.
 * Grouped by status, each heading takes the colour of its rows' dot.
 * The choice is remembered.
 *
 * Orchestrators in view are pinned above the list (OrchestratorList). A
 * session an orchestrator started shows "via <name>" after its agent.
 */
export default function SessionList() {
  const {
    sessions,
    feed,
    open,
    showNew,
    projectName,
    agentLabel,
    projectFilter,
    scopeFilter,
    setArchived,
    setOnHold,
    setComplete,
    rename,
    removeSession,
    orchestratorId,
    creatingOrchestrator,
    orchestratorName,
    orchestrators,
    openOrchestrator,
    orchestratorItem,
  } = useAgentSessions();
  const [pending, setPending] = useState<PendingAction | null>(null);
  const [archivedShown, setArchivedShown] = useState(false);
  const [grouping, setGrouping] = useState<SessionGrouping>(savedGrouping);
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  /** The session whose title is a text box, or null. */
  const [renaming, setRenaming] = useState<string | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  // While an orchestrator is open, the feed is its run's, which is not in this list.
  const selectedId = orchestratorId === null ? (feed?.sessionId ?? null) : null;
  const newSelected = selectedId === null && orchestratorId === null && !creatingOrchestrator;
  const allProjects = projectFilter === null;
  const byProject = allProjects && grouping === "project";
  // A session saved before keys existed names its project, so it is matched by name too.
  const visible =
    projectFilter !== null
      ? sessionsForProject(sessions, projectFilter, projectName(projectFilter))
      : scopeFilter !== null
        ? sessionsForProjects(sessions, scopeFilter, projectName)
        : sessions;
  const listed = visible.filter((s) => !isArchivedSession(s));
  const archived = visible.filter(isArchivedSession);
  const groups = groupSessions(listed);
  // What orchestrators wait on the user for joins the Needs you group, so
  // there is one inbox.
  const needs = orchestratorNeeds(orchestratorsForView(orchestrators, projectFilter, scopeFilter));

  const chooseGrouping = (next: SessionGrouping) => {
    setGrouping(next);
    saveGrouping(next);
  };

  const runAction = async (session: SessionSummary, action: SessionAction) => {
    setPending(null);
    if (action === "archive") await setArchived(session.id, true);
    else if (action === "hold") await setOnHold(session.id, true);
    else await removeSession(session.id);
  };

  /** Runs the action now, or asks first when it deletes or cuts off work in progress. */
  const requestAction = (session: SessionSummary, action: SessionAction) => {
    const cutsOffWork = session.running && session.activity !== "waiting";
    if (action === "delete" || cutsOffWork) setPending({ sessionId: session.id, action });
    else void runAction(session, action);
  };

  /** Opens the context menu for a session, at a point on screen. */
  const openMenu = (session: SessionSummary, x: number, y: number) => setMenu({ sessionId: session.id, x, y });

  /** The "via <orchestrator>" tag of a session an orchestrator started, or null. */
  const via = (session: SessionSummary) => {
    const name = session.orchestratorId ? orchestratorName(session.orchestratorId) : null;
    return name === null ? null : (
      <span data-via-orchestrator className="text-text-muted">
        {" "}
        · via {name}
      </span>
    );
  };

  /** A session row. `showProject` adds the project pill, for rows whose heading does not name the project. */
  const row = (session: SessionSummary, showProject: boolean) => (
    <li
      key={session.id}
      className="group relative"
      onContextMenu={(event) => {
        if (session.archived) return;
        event.preventDefault();
        openMenu(session, event.clientX, event.clientY);
      }}
      onKeyDown={(event) => {
        const opensMenu = event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey);
        if (!opensMenu || session.archived) return;
        event.preventDefault();
        const rect = event.currentTarget.getBoundingClientRect();
        openMenu(session, rect.left + 12, rect.bottom);
      }}
    >
      {renaming === session.id ? (
        <div className="px-3 py-1.5 rounded-md bg-bg-sidebar">
          <SessionTitleInput
            title={session.title}
            onSave={(title) => void rename(session.id, title)}
            onDone={() => setRenaming(null)}
          />
          <SessionStatus session={session}>
            {agentLabel(session.agent)}
            {via(session)}
          </SessionStatus>
        </div>
      ) : (
        <button
          onClick={() => void open(session.id)}
          className={`w-full text-left px-3 py-1.5 rounded-md transition-colors ${
            session.id === selectedId ? "bg-bg-sidebar" : "hover:bg-bg-sidebar"
          }`}
        >
          <div className="text-[13px] font-medium text-text-base truncate">{session.title ?? "New session"}</div>
          <SessionStatus session={session}>
            {agentLabel(session.agent)}
            {via(session)}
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
      )}
      {renaming !== session.id && (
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
      )}
      {pending?.sessionId === session.id && (
        <div className="flex items-center gap-2 px-3 pb-1.5 text-[11px]">
          <span className="text-text-muted">{session.running ? "Stops the session first." : "Are you sure?"}</span>
          <button
            onClick={() => void runAction(session, pending.action)}
            className="px-2 py-0.5 font-medium text-white bg-danger hover:bg-danger-hover rounded transition-colors"
          >
            {CONFIRM_LABEL[pending.action]}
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

  /** A row for something an orchestrator waits on the user for. It opens the orchestrator on the item. */
  const needRow = (need: OrchestratorNeed) => {
    const selected = orchestratorId === need.orchestratorId && orchestratorItem === need.approval.key;
    return (
      <li key={`${need.orchestratorId}:${need.approval.key}`} data-orchestrator-need>
        <button
          onClick={() => openOrchestrator(need.orchestratorId, need.approval.key)}
          className={`w-full text-left px-3 py-1.5 rounded-md transition-colors ${
            selected ? "bg-bg-sidebar" : "hover:bg-bg-sidebar"
          }`}
        >
          <div className="text-[13px] font-medium text-text-base truncate">{plainText(need.approval.summary)}</div>
          <div className="text-[11px] text-text-muted truncate">
            <span className="mr-1">
              <SessionDot state="needsYou" />
            </span>
            {need.orchestratorName} · {need.paused ? "orchestrator, paused" : "orchestrator"}
          </div>
        </button>
      </li>
    );
  };

  const menuSession = menu ? sessions.find((s) => s.id === menu.sessionId) : undefined;

  return (
    <div className="space-y-3">
      <OrchestratorList />
      <ul className="space-y-0.5">
        <li>
          <button
            onClick={showNew}
            title={`New session (${NEW_SESSION_SHORTCUT_LABEL})`}
            className={`w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium transition-colors ${
              newSelected ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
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
      {byProject && needs.length > 0 && (
        <div>
          <p className={`px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider ${HEADING_TONE.needsYou}`}>Needs you</p>
          <ul className="space-y-0.5">{needs.map(needRow)}</ul>
        </div>
      )}
      {byProject
        ? groupSessionsByProject(listed, projectName).map((group) => (
            <div key={group.project}>
              <p className="px-3 mb-1 truncate text-[10px] font-semibold uppercase tracking-wider text-text-muted">
                {group.name}
              </p>
              <ul className="space-y-0.5">{group.sessions.map((s) => row(s, false))}</ul>
            </div>
          ))
        : SESSION_GROUPS.map(({ key, title }) => {
            const members = groups[key];
            const extra = key === "needsYou" ? needs : [];
            return (
              members.length + extra.length > 0 && (
                <div key={key}>
                  <p
                    className={`px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider ${HEADING_TONE[key]}`}
                  >
                    {title}
                  </p>
                  <ul className="space-y-0.5">
                    {extra.map(needRow)}
                    {members.map((s) => row(s, allProjects))}
                  </ul>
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
      {menu && menuSession && (
        <SessionContextMenu
          x={menu.x}
          y={menu.y}
          onClose={closeMenu}
          items={[
            {
              label: "Rename",
              onSelect: () => {
                closeMenu();
                setRenaming(menuSession.id);
              },
            },
            isCompleteSession(menuSession)
              ? {
                  label: "Mark not complete",
                  onSelect: () => {
                    closeMenu();
                    void setComplete(menuSession.id, false);
                  },
                }
              : {
                  label: "Mark complete",
                  onSelect: () => {
                    closeMenu();
                    void setComplete(menuSession.id, true);
                  },
                },
            menuSession.onHold
              ? {
                  label: "Remove from hold",
                  onSelect: () => {
                    closeMenu();
                    void setOnHold(menuSession.id, false);
                  },
                }
              : {
                  label: "Put on hold",
                  onSelect: () => {
                    closeMenu();
                    requestAction(menuSession, "hold");
                  },
                },
          ]}
        />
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
