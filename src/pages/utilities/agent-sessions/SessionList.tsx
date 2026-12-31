import { Fragment, useCallback, useState, type ReactNode } from "react";
import { Archive, ArchiveRestore, ChevronDown, ChevronRight, Plus, Trash2 } from "lucide-react";
import {
  groupSessions,
  groupSessionsByOrchestrator,
  groupSessionsByProject,
  isArchivedSession,
  canPause,
  isCompleteSession,
  linkedSessionIds,
  nestReviewers,
  projectPillClass,
  saveGrouping,
  savedGrouping,
  sessionBranch,
  sessionDotState,
  sessionsForProject,
  sessionsForProjects,
  SESSION_GROUPINGS,
  SESSION_GROUPS,
  WORK_STAGE_LABELS,
  type SessionGroups,
  type SessionGrouping,
  type SessionSummary,
} from "../../../lib/agentSessions";
import type { NextStepState } from "./nextStep";
import { useAgentSessions } from "./AgentSessionsProvider";
import { useUi2 } from "../../../lib/ui2";
import { FooterSelect } from "../../../components/FooterSelect";
import OrchestratorList from "./OrchestratorList";
import ContextMenu from "../../../components/ContextMenu";
import SessionDot from "./SessionDot";
import SessionStatus from "./SessionStatus";
import SessionTitleInput from "./SessionTitleInput";
import { SIDEBAR_ARCHIVED } from "./archiveFilter";
import { NEW_SESSION_SHORTCUT_LABEL } from "./useNewSessionShortcut";
import type { ProjectOption } from "./NewSession";

/** An action on a saved session's row. */
type SessionAction = "archive" | "delete" | "hold";

/** A row action waiting for the user to confirm it. */
type PendingAction = { sessionId: string; action: SessionAction };

/**
 * The context menu, open for one session at a point on screen. `view` is
 * "move" while it lists the projects the session can move to.
 */
type OpenMenu = { sessionId: string; x: number; y: number; view?: "move" };

/**
 * The projects `session` can move to, sorted by name: every project but its own,
 * leaving out read-only and archived ones, which take no sessions. A session
 * saved before keys existed names its project, so the name is matched too.
 * Pure.
 */
function moveTargets(session: SessionSummary, projects: readonly ProjectOption[]): ProjectOption[] {
  return projects
    .filter((p) => p.key !== session.project && p.name !== session.project && !p.readOnly && p.archived !== true)
    .sort((a, b) => a.name.localeCompare(b.name));
}

/**
 * Whether the menu offers to move `session`. Not while a turn runs or a
 * request waits for the user, which the move would cut off, and not for a
 * session an orchestrator directs. Pure.
 */
function canMove(session: SessionSummary): boolean {
  if (session.orchestratorId || session.reviews) return false;
  return !session.running || session.activity === "waiting";
}

/**
 * The colour of each status heading. It matches the dot on the group's rows
 * (see SessionDot). Earlier has no dot, so its heading stays muted.
 */
const HEADING_TONE: Record<keyof SessionGroups, string> = {
  needsYou: "text-warning",
  waiting: "text-success",
  working: "text-brand",
  onOthers: "text-on-others",
  onHold: "text-on-hold",
  paused: "text-paused",
  complete: "text-text-muted",
  earlier: "text-text-muted",
};

/** How a row shows. */
type RowOptions = {
  /** Add the project pill, for rows whose heading does not name the project. */
  showProject: boolean;
  /** Add "via <orchestrator>", for rows whose heading does not name the orchestrator. */
  showVia: boolean;
  /** A review session drawn under the session whose work it reviews. */
  nested?: boolean;
};

/** The heading of the sessions the user started, grouped by orchestrator. */
const STARTED_BY_YOU = "Started by you";

/** The heading of the sessions of orchestrators that no longer exist, grouped by orchestrator. */
const REMOVED_ORCHESTRATORS = "Removed orchestrators";

/** The words after the agent on a review session nested under its author. */
const REVIEWING = "reviewing this work";

/** The confirm button's words for each action. */
const CONFIRM_LABEL: Record<SessionAction, string> = {
  archive: "Archive",
  delete: "Delete",
  hold: "Put on hold",
};

/** Work states in which a session's worktree holds nothing still to merge. */
const SETTLED_WORK: ReadonlySet<NextStepState> = new Set<NextStepState>(["merged", "finished", "untouched", "clean"]);

/**
 * Why archiving `session` could catch the user out, or null when it cannot:
 * its worktree has changes, work not merged, or work whose state is not
 * known. A session only gets a work state once its Next Step bar has been
 * read, so one without a state is treated as unchecked.
 */
function unsettledWork(session: SessionSummary): string | null {
  if (sessionBranch(session) === null) return null;
  const state = session.workState ?? null;
  if (state !== null && SETTLED_WORK.has(state)) return null;
  if (state === "uncommitted") return "It has uncommitted changes.";
  if (state === "unmerged") return "Its work is not merged yet. Its worktree may be removed, but the branch is kept.";
  if (state === "none") {
    return "Automatic cannot tell whether its work is merged. Its worktree may be removed, but the branch is kept.";
  }
  return "Its work has not been checked yet. Its worktree may be removed, but the branch is kept.";
}

/**
 * Whether ending `session` now would cut off a turn in progress, an open
 * background task or a request waiting on the user. A running session that is only waiting for a message
 * has nothing to lose, so ending it is not worth a warning. Pure.
 */
function cutsOffWork(session: SessionSummary): boolean {
  return session.running && (session.activity !== "waiting" || session.backgroundTasks > 0);
}

/**
 * The line beside a row's confirm button. It says the session stops first
 * only when that cuts off work (see cutsOffWork). Archiving a session with a
 * worktree says the worktree may go too. The setting decides that, so this
 * says "may".
 */
function confirmNote(session: SessionSummary, action: SessionAction): string {
  const unsettled = action === "archive" ? unsettledWork(session) : null;
  if (unsettled !== null) return cutsOffWork(session) ? `Stops the session first. ${unsettled}` : unsettled;
  if (!cutsOffWork(session)) return "Are you sure?";
  if (action === "archive" && sessionBranch(session) !== null) return "Stops the session first. Its worktree may also be removed.";
  return "Stops the session first.";
}

/**
 * The session list in a project's Sessions area: a button to start a session, then the saved
 * sessions grouped by what they need: the ones waiting on the user first,
 * then working, waiting for a message, held, complete, and the rest. Selecting one opens it
 * in the main pane.
 *
 * Right-clicking a session, or pressing the Menu key on it, opens a menu with
 * Rename, Mark complete or Mark not complete, Pause while the agent works or
 * Restart while it is paused, Put on hold or Remove from hold, and Move to
 * project. Move to project lists the other projects; the
 * session then runs in the chosen project's folder (see
 * `moveSessionToProject`). Rename turns the title into a text box and never
 * stops the session.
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
 * archived session shows Delete only, until it ends. The group lists the
 * newest few, and a link to the Archive page, which has them all.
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
 * Orchestrators in view are pinned above the list (OrchestratorList). An
 * orchestrator that waits on the user shows that on its own pinned row, the
 * one way in: its items never get rows of their own here. A session an
 * orchestrator started shows "via <name>" after its agent, its work's
 * reference before its title, and its stage (In review, Ready to merge,
 * Merged) as a badge. A review session sits under the session whose work it
 * reviews, joined by a connector line, whatever its own status. Its author
 * being archived or filtered out leaves it a row of its own. Hovering a row
 * highlights the rows linked to it. While orchestrators are on, Group by
 * offers Orchestrator: one heading per orchestrator, then "Started by you".
 * Rows under an orchestrator heading drop "via".
 *
 * UI 2.0 puts New session first and gives each heading a count. A row names
 * its agent only when the rows on screen use more than one.
 */
export default function SessionList() {
  const ui2 = useUi2();
  const {
    sessions,
    feed,
    open,
    showNew,
    showingArchive,
    showArchive,
    projectName,
    agentLabel,
    projectFilter,
    scopeFilter,
    setArchived,
    setOnHold,
    setPaused,
    moveToProject,
    projects,
    setComplete,
    rename,
    removeSession,
    orchestratorId,
    creatingOrchestrator,
    orchestratorName,
    orchestratorsOn,
  } = useAgentSessions();
  const [pending, setPending] = useState<PendingAction | null>(null);
  const [archivedShown, setArchivedShown] = useState(false);
  const [grouping, setGrouping] = useState<SessionGrouping>(savedGrouping);
  const [menu, setMenu] = useState<OpenMenu | null>(null);
  /** The session whose title is a text box, or null. */
  const [renaming, setRenaming] = useState<string | null>(null);
  /** The session whose row the pointer is over, or null. */
  const [hovered, setHovered] = useState<string | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  // While an orchestrator is open, the feed is its run's, which is not in this list.
  const selectedId = orchestratorId === null ? (feed?.sessionId ?? null) : null;
  const newSelected = selectedId === null && orchestratorId === null && !creatingOrchestrator && !showingArchive;
  const allProjects = projectFilter === null;
  // A saved Orchestrator grouping falls back to Status while orchestrators are off.
  const shownGrouping: SessionGrouping = grouping === "orchestrator" && !orchestratorsOn ? "status" : grouping;
  const groupingOptions = SESSION_GROUPINGS.filter((g) => g.value !== "orchestrator" || orchestratorsOn);
  const byProject = allProjects && shownGrouping === "project";
  const byOrchestrator = allProjects && shownGrouping === "orchestrator";
  // A session saved before keys existed names its project, so it is matched by name too.
  const visible =
    projectFilter !== null
      ? sessionsForProject(sessions, projectFilter, projectName(projectFilter))
      : scopeFilter !== null
        ? sessionsForProjects(sessions, scopeFilter, projectName)
        : sessions;
  const listed = nestReviewers(visible.filter((s) => !isArchivedSession(s)));
  const archived = nestReviewers(visible.filter(isArchivedSession));
  const archivedCount = archived.top.length + [...archived.reviewersOf.values()].reduce((n, r) => n + r.length, 0);
  const groups = groupSessions(listed.top);
  const agentsShown = new Set(visible.filter((s) => archivedShown || !isArchivedSession(s)).map((s) => s.agent));
  const hoveredSession = hovered === null ? undefined : visible.find((s) => s.id === hovered);
  const linked = hoveredSession ? linkedSessionIds(hoveredSession, visible) : new Set<string>();
  // A row linked to nothing has nothing to highlight.
  const highlighted = linked.size > 1 ? linked : new Set<string>();

  const chooseGrouping = (next: SessionGrouping) => {
    setGrouping(next);
    saveGrouping(next);
  };

  const runAction = async (session: SessionSummary, action: SessionAction) => {
    setPending(null);
    if (action === "archive") await setArchived(session.id, true, "sessionList");
    else if (action === "hold") await setOnHold(session.id, true);
    else await removeSession(session.id);
  };

  /**
   * Runs the action now, or asks first when it deletes, cuts off work in
   * progress, or archives a worktree whose work is not settled.
   */
  const requestAction = (session: SessionSummary, action: SessionAction) => {
    const archivesUnsettled = action === "archive" && unsettledWork(session) !== null;
    if (action === "delete" || cutsOffWork(session) || archivesUnsettled) setPending({ sessionId: session.id, action });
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

  /**
   * The session's project on its own colour, so rows from one project stand out together.
   * The whole name shows: a long name wraps at its hyphens instead of being cut off.
   */
  const projectPill = (session: SessionSummary) => (
    <span
      data-project-pill
      className={`inline-block align-bottom whitespace-normal break-words px-1.5 rounded text-[10px] font-medium leading-4 text-text-base ${projectPillClass(session.project)}`}
    >
      {projectName(session.project)}
    </span>
  );

  /**
   * What a row says after its state. Until UI 2.0: the agent, "via", then the
   * project pill. In UI 2.0: the parts that tell this row from the others,
   * joined by dots, or nothing.
   */
  const details = (session: SessionSummary, { showProject, showVia, nested = false }: RowOptions) => {
    if (!ui2) {
      return (
        <>
          {agentLabel(session.agent)}
          {showVia && via(session)}
          {nested && <span data-reviewing> · {REVIEWING}</span>}
          {showProject && (
            <>
              {" "}
              {projectPill(session)}
            </>
          )}
        </>
      );
    }
    const orchestrator = showVia && session.orchestratorId ? orchestratorName(session.orchestratorId) : null;
    const parts: { key: string; node: ReactNode }[] = [];
    if (agentsShown.size > 1) parts.push({ key: "agent", node: agentLabel(session.agent) });
    if (showProject) parts.push({ key: "project", node: projectPill(session) });
    if (orchestrator !== null) parts.push({ key: "via", node: <span data-via-orchestrator>via {orchestrator}</span> });
    if (nested) {
      const words = parts.length === 0 ? REVIEWING.charAt(0).toUpperCase() + REVIEWING.slice(1) : REVIEWING;
      parts.push({ key: "reviewing", node: <span data-reviewing>{words}</span> });
    }
    if (parts.length === 0) return null;
    return parts.map(({ key, node }, i) => (
      <Fragment key={key}>
        {i > 0 && " · "}
        {node}
      </Fragment>
    ));
  };

  /** The stage badge of an orchestrator's worker, or null when it has none. */
  const stage = (session: SessionSummary) =>
    session.workStage ? (
      <>
        {" "}
        <span
          data-work-stage={session.workStage}
          className="inline-block align-bottom px-1.5 rounded text-[10px] font-medium leading-4 text-brand bg-brand/15"
        >
          {WORK_STAGE_LABELS[session.workStage]}
        </span>
      </>
    ) : null;

  /** A row's title: the work's reference in muted text, then the title. */
  // While the row's Archive and Delete buttons show, the title stops short
  // of them, so a click on the title opens the session and never lands on
  // a button sitting over it.
  const titleLine = (session: SessionSummary) => (
    <div
      className={`${session.reviews ? "text-[12.5px]" : "text-[13px]"} font-medium text-text-base truncate group-hover:pr-10 group-focus-within:pr-10`}
    >
      {session.externalRef && (
        <span data-external-ref className="mr-1 text-[11.5px] font-normal text-text-muted">
          {session.externalRef}
        </span>
      )}
      {session.title ?? "New session"}
    </div>
  );

  /**
   * `title` with the session's dot before it in UI 2.0, where the line below
   * can be empty. Until UI 2.0 the dot stays on that line, so this is `title`.
   * The wrapper stays when there is no dot: a state change while the user
   * renames the session must not remount the name box and lose their typing.
   */
  const withDot = (session: SessionSummary, title: ReactNode) => {
    const state = sessionDotState(session);
    if (!ui2) return title;
    return (
      <div className="flex items-center gap-1.5">
        {state !== null && (
          <span className="flex shrink-0">
            <SessionDot state={state} />
          </span>
        )}
        <div className="min-w-0 flex-1">{title}</div>
      </div>
    );
  };

  /** A session row. */
  const row = (session: SessionSummary, { showProject, showVia, nested = false }: RowOptions) => (
    <li
      key={session.id}
      data-session-row={session.id}
      data-nested={nested ? "true" : undefined}
      data-linked={highlighted.has(session.id) ? "true" : undefined}
      className={`group relative ${nested ? "ml-4 pl-3" : ""}`}
      onMouseEnter={() => setHovered(session.id)}
      onMouseLeave={() => setHovered((current) => (current === session.id ? null : current))}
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
        <div className="px-3 py-1.5 rounded-md bg-bg-sidebar ui2:bg-selected ui2:px-2.5">
          {withDot(
            session,
            <SessionTitleInput
              title={session.title}
              onSave={(title) => void rename(session.id, title)}
              onDone={() => setRenaming(null)}
            />,
          )}
          <SessionStatus session={session} dot={!ui2} keepLine={byProject}>
            {details(session, { showProject: ui2 && showProject, showVia, nested })}
          </SessionStatus>
        </div>
      ) : (
        <button
          onClick={() => void open(session.id)}
          className={`w-full text-left px-3 py-1.5 rounded-md transition-colors ui2:px-2.5 ui2:rounded-lg ${
            session.id === selectedId
              ? "bg-bg-sidebar ui2:bg-selected"
              : highlighted.has(session.id)
                ? "bg-brand/10"
                : "hover:bg-bg-sidebar ui2:hover:bg-hovered"
          }`}
        >
          {withDot(session, titleLine(session))}
          <SessionStatus session={session} dot={!ui2} keepLine={byProject}>
            {details(session, { showProject, showVia, nested })}
            {stage(session)}
          </SessionStatus>
        </button>
      )}
      {nested && (
        <span
          aria-hidden
          data-connector
          className="pointer-events-none absolute left-0.5 -top-1 h-[18px] w-2 border-l border-b border-border-strong rounded-bl-md"
        />
      )}
      {renaming !== session.id && (
        <div className="absolute right-1 top-1 flex items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
          {session.archived ? (
            // A running archived session stays archived until it ends, so it offers no Unarchive.
            !session.running && (
              <RowAction label="Unarchive session" onClick={() => void setArchived(session.id, false, "sessionList")}>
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
          <span className="text-text-muted">{confirmNote(session, pending.action)}</span>
          <button
            onClick={() => void runAction(session, pending.action)}
            className="px-2 py-0.5 font-medium text-white bg-danger hover:bg-danger-hover rounded transition-colors"
          >
            {CONFIRM_LABEL[pending.action]}
          </button>
          <button
            onClick={() => setPending(null)}
            className="px-2 py-0.5 text-text-muted hover:text-text-base bg-bg-sidebar hover:bg-surface rounded transition-colors ui2:bg-selected ui2:hover:bg-hovered"
          >
            Cancel
          </button>
        </div>
      )}
    </li>
  );

  /**
   * A session's row, then the rows of the sessions that review its work,
   * nested under it. `reviewersOf` comes from `nestReviewers`.
   */
  const rows = (
    list: readonly SessionSummary[],
    reviewersOf: ReadonlyMap<string, SessionSummary[]>,
    options: Omit<RowOptions, "nested">,
  ) =>
    list.map((session) => (
      <Fragment key={session.id}>
        {row(session, options)}
        {(reviewersOf.get(session.id) ?? []).map((reviewer) =>
          row(reviewer, { showProject: false, showVia: false, nested: true }),
        )}
      </Fragment>
    ));

  const menuSession = menu ? sessions.find((s) => s.id === menu.sessionId) : undefined;
  const targets = menuSession ? moveTargets(menuSession, projects) : [];

  return (
    <div className="space-y-3">
      {orchestratorsOn && !ui2 && <OrchestratorList />}
      <ul className="space-y-0.5">
        <li>
          <button
            onClick={showNew}
            title={`New session (${NEW_SESSION_SHORTCUT_LABEL})`}
            className={`w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium transition-colors ${
              newSelected
                ? "bg-bg-sidebar text-text-base ui2:bg-selected"
                : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-base ui2:hover:bg-hovered"
            } ui2:rounded-lg ui2:border ui2:border-line ui2:px-2.5`}
          >
            <Plus size={14} className="shrink-0" />
            <span className="flex-1 text-left">New session</span>
            {ui2 && (
              <span aria-hidden="true" className="shrink-0 text-[11px] font-normal text-text-subtle">
                {NEW_SESSION_SHORTCUT_LABEL}
              </span>
            )}
          </button>
        </li>
      </ul>
      {orchestratorsOn && ui2 && <OrchestratorList />}
      {allProjects && (
        <div className="flex items-center gap-1 px-1.5 text-[11px] text-text-muted ui2:px-1">
          <span className="pl-1.5 ui2:text-text-subtle">Group by</span>
          <FooterSelect label="Group by" value={shownGrouping} options={groupingOptions} onChange={chooseGrouping} />
        </div>
      )}
      {byProject
        ? groupSessionsByProject(listed.top, projectName).map((group) => (
            <div key={group.project}>
              <GroupHeading
                title={group.name}
                count={rowCount(group.sessions, listed.reviewersOf)}
                className="truncate text-text-muted"
              />
              <ul className="space-y-0.5">
                {rows(group.sessions, listed.reviewersOf, { showProject: false, showVia: true })}
              </ul>
            </div>
          ))
        : byOrchestrator
          ? groupSessionsByOrchestrator(listed.top, orchestratorName).map((group) => (
              <div
                key={group.kind === "orchestrator" ? group.orchestratorId : group.kind}
                data-orchestrator-group={group.kind === "orchestrator" ? group.orchestratorId : group.kind}
              >
                <GroupHeading
                  title={
                    group.kind === "orchestrator"
                      ? group.name
                      : group.kind === "removed"
                        ? REMOVED_ORCHESTRATORS
                        : STARTED_BY_YOU
                  }
                  count={rowCount(group.sessions, listed.reviewersOf)}
                  className={`truncate ${group.kind === "orchestrator" ? "text-brand" : "text-text-muted"}`}
                />
                <ul className="space-y-0.5">
                  {rows(group.sessions, listed.reviewersOf, { showProject: true, showVia: false })}
                </ul>
              </div>
            ))
          : SESSION_GROUPS.map(({ key, title }) => {
            const members = groups[key];
            return (
              members.length > 0 && (
                <div key={key}>
                  <GroupHeading
                    title={title}
                    count={rowCount(members, listed.reviewersOf)}
                    className={HEADING_TONE[key]}
                  />
                  <ul className="space-y-0.5">
                    {rows(members, listed.reviewersOf, { showProject: allProjects, showVia: true })}
                  </ul>
                </div>
              )
            );
          })}
      {archivedCount > 0 && (
        <div>
          <button
            type="button"
            onClick={() => setArchivedShown((shown) => !shown)}
            aria-expanded={archivedShown}
            className="w-full flex items-center gap-1 px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted hover:text-text-base transition-colors ui2:gap-1.5 ui2:px-2.5 ui2:text-[11px] ui2:font-medium ui2:normal-case ui2:tracking-normal ui2:text-text-subtle ui2:hover:text-text-base"
          >
            {archivedShown ? <ChevronDown size={12} className="shrink-0" /> : <ChevronRight size={12} className="shrink-0" />}
            {ui2 ? (
              <>
                Archived <span className="tabular-nums">{archivedCount}</span>
              </>
            ) : (
              <>Archived ({archivedCount})</>
            )}
          </button>
          {archivedShown && (
            <ul className="space-y-0.5">
              {rows(archived.top.slice(0, SIDEBAR_ARCHIVED), archived.reviewersOf, { showProject: allProjects, showVia: true })}
              <li>
                <button
                  type="button"
                  onClick={showArchive}
                  className={`w-full text-left px-3 py-1.5 rounded-md text-[12px] transition-colors ui2:px-2.5 ui2:rounded-lg ${
                    showingArchive
                      ? "bg-bg-sidebar text-text-base ui2:bg-selected"
                      : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:hover:bg-hovered"
                  }`}
                >
                  View all archived sessions
                </button>
              </li>
            </ul>
          )}
        </div>
      )}
      {projectFilter !== null && visible.length === 0 && (
        <p className="px-3 text-[12px] text-text-muted">No sessions in this project</p>
      )}
      {menu && menuSession && menu.view === "move" && (
        <ContextMenu
          key="move"
          x={menu.x}
          y={menu.y}
          label="Move to project"
          onClose={closeMenu}
          items={targets.map((target) => ({
            label: target.name,
            onSelect: () => {
              closeMenu();
              void moveToProject(menuSession.id, target.key);
            },
          }))}
        />
      )}
      {menu && menuSession && menu.view !== "move" && (
        <ContextMenu
          key="actions"
          x={menu.x}
          y={menu.y}
          label="Session actions"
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
            ...(menuSession.paused && !menuSession.onHold
              ? [
                  {
                    label: "Restart",
                    onSelect: () => {
                      closeMenu();
                      void setPaused(menuSession.id, false);
                    },
                  },
                ]
              : canPause(menuSession)
                ? [
                    {
                      label: "Pause",
                      onSelect: () => {
                        closeMenu();
                        void setPaused(menuSession.id, true);
                      },
                    },
                  ]
                : []),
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
            ...(canMove(menuSession) && targets.length > 0
              ? [{ label: "Move to project…", onSelect: () => setMenu({ ...menu, view: "move" as const }) }]
              : []),
          ]}
        />
      )}
    </div>
  );
}

/** How many rows a group draws: its sessions and the reviews nested under them. Pure. */
function rowCount(list: readonly SessionSummary[], reviewersOf: ReadonlyMap<string, SessionSummary[]>): number {
  return list.reduce((n, session) => n + 1 + (reviewersOf.get(session.id)?.length ?? 0), 0);
}

/**
 * The heading over a group of rows. `className` holds the colour it has until
 * UI 2.0, where every heading is neutral and shows the group's count.
 */
function GroupHeading({ title, count, className }: { title: string; count: number; className: string }) {
  const ui2 = useUi2();
  if (ui2) {
    return (
      <p className="flex items-baseline gap-2 px-2.5 pt-1 mb-1 text-[11px] font-medium text-text-subtle">
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <span className="shrink-0 font-normal tabular-nums">{count}</span>
      </p>
    );
  }
  return <p className={`px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider ${className}`}>{title}</p>;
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
      className={`p-1 rounded bg-bg-sidebar text-text-muted hover:bg-surface transition-colors ui2:bg-transparent ui2:hover:bg-selected ${
        danger ? "hover:text-danger" : "hover:text-text-base"
      }`}
    >
      {children}
    </button>
  );
}
