import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  AGENT_CLIS_CHANGED_EVENT,
  AGENT_SESSION_EVENT,
  announcedAgentClis,
  LIST_CHANGING_EVENTS,
  deleteSession,
  EMPTY_DRAFT,
  listAgents,
  deleteArchivedSession,
  listSessions,
  loadTranscript,
  moveSessionToProject,
  newFeed,
  ArchiveCleanupUnreadable,
  archiveCleanupsMessage,
  setSessionArchived,
  renameSession,
  setSessionComplete,
  setSessionOnHold,
  cancelTurn,
  canPause,
  canStopTurn,
  pauseSession,
  PROMPT_PENDING_NOTICE,
  recoverSession,
  restartPausedSession,
  saveDraft,
  sessionDraftKey,
  SESSIONS_CHANGED_EVENT,
  sessionsForProjects,
  sweepCompleteSessions,
  withLiveEvent,
  withTranscript,
  type AgentSetup,
  type ArchiveFrom,
  type BulkTargets,
  type PromptStatus,
  type SessionEventPayload,
  type SessionFeed,
  type SessionSummary,
  type TaskLink,
} from "../../../lib/agentSessions";
import { forgetFeatureChoice } from "../../../lib/contextRail";
import { forgetNextStep, noteMerged, peekNextStep } from "./nextStepCache";
import {
  listOrchestrators,
  pauseOrchestrator,
  setFocusedSession,
  ORCHESTRATOR_CHANGED_EVENT,
  type OrchestratorSummary,
} from "../../../lib/orchestrators";
import { useAgentSessionsEnabled } from "../../../lib/agentSessionsSetting";
import { useOrchestratorsEnabled } from "../../../lib/orchestratorsSetting";
import { isArchived, loadProjectSummaries, projectKeyOf } from "../../../lib/projectIdentity";
import { mergedRefresh } from "../../../lib/mergedRefresh";
import { QUEUES_CHANGED_EVENT } from "../../../lib/queues";

/** One session's part of a bulk Pause All or Stop All. */
type BulkStep = (sessionId: string) => Promise<PromptStatus | void>;

/**
 * Runs a bulk Pause All or Stop All. Orchestrators pause first, so none starts
 * new work. Then `step` runs on each target session that `eligible` still
 * accepts, judged on a fresh read: a turn can end while the orchestrators pause.
 * A failure counts once, and the first error is kept. Returns the message to
 * show, or null.
 */
async function applyBulk(
  verb: "pause" | "stop",
  targets: BulkTargets,
  eligible: (session: SessionSummary) => boolean,
  step: BulkStep,
): Promise<string | null> {
  let failed = 0;
  let firstError: unknown = null;
  for (const id of targets.orchestratorIds) {
    try {
      await pauseOrchestrator(id);
    } catch (e: unknown) {
      failed += 1;
      firstError ??= e;
    }
  }
  let current: SessionSummary[];
  try {
    current = await listSessions();
  } catch (e: unknown) {
    return `Could not check the sessions before they ${verb}: ${String(e)}`;
  }
  const ready = new Set(current.filter(eligible).map((s) => s.id));
  const sessionIds = targets.sessionIds.filter((id) => ready.has(id));
  const results = await Promise.allSettled(sessionIds.map(async (id) => step(id)));
  let pending = false;
  for (const result of results) {
    if (result.status === "rejected") {
      failed += 1;
      firstError ??= result.reason;
    } else if (result.value === "pending") {
      pending = true;
    }
  }
  if (failed > 0) return `Could not ${verb} ${failed} of ${sessionIds.length + targets.orchestratorIds.length}: ${String(firstError)}`;
  return pending ? PROMPT_PENDING_NOTICE : null;
}
import type { ProjectOption } from "./NewSession";

/**
 * A first message written for the user, waiting in the new-session form.
 * `id` changes with each draft, so the same text can be drafted twice.
 */
export interface SessionDraft {
  id: number;
  /** The project key the session should run in. */
  project: string;
  text: string;
  /** The tracker task the session is for. The form writes the first message, from its key alone. */
  taskLink?: TaskLink;
}

/** What the session list and the session pane of a project's Sessions area share. */
export interface AgentSessionsState {
  agents: AgentSetup[];
  projects: ProjectOption[];
  sessions: SessionSummary[];
  /** The open session's feed, or null while the new-session form shows. */
  feed: SessionFeed | null;
  /**
   * A failure to load the page's data. A failed session or orchestrator
   * list shows first, and clears when that list's next read succeeds.
   */
  error: string | null;
  /** Clear the failure `error` shows. Another one still waiting shows next. */
  dismissError: () => void;
  /** A failure in the open session. */
  sessionError: string | null;
  setSessionError: (message: string | null) => void;
  /**
   * Keep `message` as `sessionId`'s error until the user opens it. For a
   * session that failed while another one was open, such as a new
   * session whose first message failed after the user moved on.
   */
  holdSessionError: (sessionId: string, message: string) => void;
  /**
   * What archiving did with the session's worktree and branch, or where a
   * moved session went, in words, or null. Cleared by the next archive or
   * move, and when the user opens a session or the new-session form.
   */
  notice: string | null;
  /** Clear `notice`. */
  dismissNotice: () => void;
  refreshAgents: () => Promise<void>;
  refreshSessions: () => Promise<void>;
  /** Open a session: follow its live events, then read what was saved. */
  open: (sessionId: string) => Promise<void>;
  /** Close the open session and show the new-session form. */
  showNew: () => void;
  /** True while the Archive page shows in place of a session. */
  showingArchive: boolean;
  /** Close the open session and show the Archive page. */
  showArchive: () => void;
  /**
   * Show the new-session form for `project`, with `text` in its message
   * box. The user still picks the agent and presses Send. Empty `text`
   * picks the project and keeps the project's unsent message. With
   * `taskLink` the session is linked to that task, and the form adds a
   * first message that names its key.
   */
  startDraft: (project: string, text: string, taskLink?: TaskLink) => void;
  /** The draft waiting for the new-session form, or null. */
  draft: SessionDraft | null;
  /** The form took the draft, so a later visit starts empty. */
  clearDraft: () => void;
  /** Hide a saved session under Archived, or show it again. */
  setArchived: (sessionId: string, archived: boolean, from: ArchiveFrom) => Promise<void>;
  /** Put a saved session On hold, or take it off hold. Holding ends a running session first. */
  setOnHold: (sessionId: string, onHold: boolean) => Promise<void>;
  /** Pause a working session (true), or ask a paused one to carry on (false). */
  setPaused: (sessionId: string, paused: boolean) => Promise<void>;
  /**
   * Pause every target: its orchestrators first, then the sessions that can
   * still pause. Resolves to the message to show, or null.
   */
  pauseAll: (targets: BulkTargets) => Promise<string | null>;
  /**
   * Cancel the running work of each target session that still has some, after
   * pausing its orchestrators as Pause All does. Resolves to the message to show, or null.
   */
  stopAll: (targets: BulkTargets) => Promise<string | null>;
  /** True while a Pause All or Stop All runs. */
  bulkBusy: boolean;
  /**
   * Move a saved session to another project, by key. It then runs in that
   * project's folder. A running session restarts there.
   */
  moveToProject: (sessionId: string, project: string) => Promise<void>;
  /** Mark a saved session complete (true) or not complete (false), or clear the mark (null). */
  setComplete: (sessionId: string, complete: boolean | null) => Promise<void>;
  /** Give a saved session a name. A running session keeps running. */
  rename: (sessionId: string, title: string) => Promise<void>;
  /** Delete a saved session for good. Closes it when it is open. */
  removeSession: (sessionId: string) => Promise<void>;
  /**
   * Delete archived sessions for good, one after another. One that is no
   * longer archived, or runs again, is skipped. Resolves to the message to
   * show when some were not deleted, or null.
   */
  removeArchived: (sessionIds: readonly string[]) => Promise<string | null>;
  projectName: (key: string) => string;
  /** The folder of the project with this key, or null when the project is not known. */
  projectDirectory: (key: string) => string | null;
  agentLabel: (id: string) => string;
  /** The key of the project whose sessions show, or null for every project. */
  projectFilter: string | null;
  /** The key of the project whose session was last open, or null before one opens. */
  lastViewedProject: string | null;
  /**
   * With no `projectFilter`: the keys of the projects whose sessions show,
   * such as a group's members, or null for every project.
   */
  scopeFilter: ReadonlySet<string> | null;
  /** Every orchestrator. The list pins those in view. */
  orchestrators: OrchestratorSummary[];
  /** True once the orchestrators were read at least once. */
  orchestratorsLoaded: boolean;
  /** True while agents and orchestrators are both on. The orchestrator views show only then. */
  orchestratorsOn: boolean;
  refreshOrchestrators: () => Promise<void>;
  /** The open orchestrator's id, or null. While one is open, `feed` is its live run's. */
  orchestratorId: string | null;
  /** Open an orchestrator's view. */
  openOrchestrator: (id: string) => void;
  /** True while the form for a new orchestrator shows. */
  creatingOrchestrator: boolean;
  /** Show the form for a new orchestrator. */
  showNewOrchestrator: () => void;
  /** The name of the orchestrator with this id, or null when it is not known. */
  orchestratorName: (id: string) => string | null;
}

const AgentSessionsContext = createContext<AgentSessionsState | null>(null);

/** Window events the project pages send when the project list changes. */
const PROJECT_EVENTS = ["project-added", "project-updated", "project-removed"] as const;

/**
 * Holds the agent sessions state for a project's Sessions area, so the
 * sidebar session list and the session pane stay in step. It stays mounted
 * while the user is elsewhere, so sessions keep running and the open
 * session is kept. It reads the agent CLIs the first time `active` is true
 * (a Sessions area shows), not at app start. It reads the projects each
 * time `active` turns true, and again when a project page reports a change.
 *
 * `project` is the key of the project open in the Workspace, or null for
 * none. The session list shows only its sessions. When it changes to
 * another project, an open session of a different project closes and the
 * new-session form shows instead.
 *
 * `scope` limits the All sessions view to some projects (a group's
 * members), or is null for every project. Unused while `project` is set.
 * When it changes, an open session of a project outside it closes.
 *
 * Orchestrators are read, listened for and reported to only while agents
 * and orchestrators are both on. Turning them off forgets the open one and
 * the list. The Sessions area is shown only while agents are on, so
 * `active` already implies agents.
 */
export function AgentSessionsProvider({ active, project = null, scope = null, children }: {
  active: boolean;
  project?: string | null;
  scope?: ReadonlySet<string> | null;
  children: ReactNode;
}) {
  const [agents, setAgents] = useState<AgentSetup[]>([]);
  const [projects, setProjects] = useState<ProjectOption[]>([]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [feed, setFeed] = useState<SessionFeed | null>(null);
  // Unrelated failures, such as projects or the agent CLIs.
  const [error, setError] = useState<string | null>(null);
  // Each list's own failure. A successful read clears only its own.
  const [sessionsError, setSessionsError] = useState<string | null>(null);
  const [orchestratorsError, setOrchestratorsError] = useState<string | null>(null);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [draft, setDraft] = useState<SessionDraft | null>(null);
  const [orchestrators, setOrchestrators] = useState<OrchestratorSummary[]>([]);
  const [orchestratorsLoaded, setOrchestratorsLoaded] = useState(false);
  const [orchestratorId, setOrchestratorId] = useState<string | null>(null);
  const [creatingOrchestrator, setCreatingOrchestrator] = useState(false);
  const [showingArchive, setShowingArchive] = useState(false);
  // The listener reads the open session id without re-subscribing.
  const openId = useRef<string | null>(null);
  /** Errors waiting for their session to open, by session id. */
  const heldErrors = useRef(new Map<string, string>());
  // Both settings are read separately: hooks cannot sit behind a condition.
  const agentsOn = useAgentSessionsEnabled() === true;
  const orchestratorSettingOn = useOrchestratorsEnabled() === true;
  const orchestratorsOn = agentsOn && orchestratorSettingOn;

  // The refresh stays the same function, so the listeners that call it are
  // not re-subscribed on each toggle. It reads the current setting from a ref.
  const orchestratorsOnRef = useRef(orchestratorsOn);
  useLayoutEffect(() => {
    orchestratorsOnRef.current = orchestratorsOn;
  }, [orchestratorsOn]);

  // Every caller goes through here, so nothing lists orchestrators while
  // they are off. The command would refuse anyway. The check sits inside the
  // read, so a follow-up read that starts after the setting turned off does
  // not reach the backend either.
  const refreshOrchestrators = useMemo(
    () =>
      mergedRefresh(async () => {
        if (!orchestratorsOnRef.current) return;
        try {
          const list = await listOrchestrators();
          // A read still in flight when the setting turned off is dropped.
          if (!orchestratorsOnRef.current) return;
          setOrchestrators(list);
          setOrchestratorsLoaded(true);
          setOrchestratorsError(null);
        } catch (e: unknown) {
          if (orchestratorsOnRef.current) setOrchestratorsError(`Could not list the orchestrators: ${String(e)}`);
        }
      }),
    [],
  );

  // Calls made while a read runs share one follow-up read, so a burst of
  // change events does not start a read each. See `mergedRefresh`.
  const refreshSessions = useMemo(
    () =>
      mergedRefresh(async () => {
        try {
          setSessions(await listSessions());
          setSessionsError(null);
        } catch (e: unknown) {
          setSessionsError(`Could not list the sessions: ${String(e)}`);
        }
      }),
    [],
  );

  const refreshAgents = useCallback(async () => {
    try {
      setAgents(await listAgents());
    } catch (e: unknown) {
      setError(`Could not check the agent CLIs: ${String(e)}`);
    }
  }, []);

  // Settings > Coding agents sends the agents each time it checks them or
  // saves a switch, so New Session never offers an agent turned off there.
  useEffect(() => {
    const handler = (event: Event) => {
      const announced = announcedAgentClis(event);
      if (announced !== null) setAgents(announced);
    };
    window.addEventListener(AGENT_CLIS_CHANGED_EVENT, handler);
    return () => window.removeEventListener(AGENT_CLIS_CHANGED_EVENT, handler);
  }, []);

  // Only projects with a folder can host a session. Read-only and archived
  // ones stay listed, so their sessions keep their names, and are marked.
  // The pickers leave archived ones out.
  const refreshProjects = useCallback(async () => {
    try {
      const summaries = await loadProjectSummaries();
      setProjects(
        summaries
          .filter((s) => s.directory)
          .map((s) => ({
            key: projectKeyOf(s),
            name: s.name,
            directory: s.directory,
            readOnly: s.read_only === true,
            archived: isArchived(s),
          })),
      );
    } catch (e: unknown) {
      setError(`Could not load projects: ${String(e)}`);
    }
  }, []);

  // A session whose worktree and branch are gone is checked once, when the
  // list first loads. The list is read at once, and again after the check.
  const sweepSessions = useCallback(async () => {
    try {
      await sweepCompleteSessions();
    } catch (e: unknown) {
      console.warn("[agentSessions] could not check finished sessions:", e);
    }
    await refreshSessions();
  }, [refreshSessions]);

  useEffect(() => {
    if (!active || loaded) return;
    setLoaded(true);
    void refreshAgents();
    void refreshSessions();
    void sweepSessions();
  }, [active, loaded, refreshAgents, refreshSessions, sweepSessions]);

  // Orchestrators run while they are on, even with the Sessions area closed,
  // so the list is read when they turn on. Events keep it current after that.
  useEffect(() => {
    if (orchestratorsOn) void refreshOrchestrators();
  }, [orchestratorsOn, refreshOrchestrators]);

  // The backend changed the list without a session event, such as an
  // archive a check made. Read it again.
  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen(SESSIONS_CHANGED_EVENT, () => {
      void refreshSessions();
      // Their worker counts follow what the sessions do.
      void refreshOrchestrators();
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for session changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [refreshSessions, refreshOrchestrators]);

  // A queue that moves changes the place of every session that waits in it.
  useEffect(() => {
    if (!agentsOn) return;
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen(QUEUES_CHANGED_EVENT, () => void refreshSessions())
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for queue changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [agentsOn, refreshSessions]);

  // Projects are read on every visit, not once: an agent can register one
  // through the MCP server, which sends no window event.
  useEffect(() => {
    if (active) void refreshProjects();
  }, [active, refreshProjects]);

  // Pick up projects added, renamed or removed elsewhere in the app.
  useEffect(() => {
    if (!loaded) return;
    const handler = () => void refreshProjects();
    for (const name of PROJECT_EVENTS) window.addEventListener(name, handler);
    return () => {
      for (const name of PROJECT_EVENTS) window.removeEventListener(name, handler);
    };
  }, [loaded, refreshProjects]);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      if (payload.sessionId === openId.current) {
        setFeed((prev) => (prev ? withLiveEvent(prev, payload) : prev));
      }
      // Read the Next Step bar's git state when a turn ends, so it is
      // ready when the user opens the chat. A new turn changes the work,
      // so the step kept from the last one is dropped.
      if (payload.event.type === "turnStarted") forgetNextStep(payload.sessionId);
      if (payload.event.type === "turnEnded") void peekNextStep(payload.sessionId);
      // A merge with no commit left the branch's newer commits unmerged.
      const { event } = payload;
      if (event.type === "gitActed" && event.action === "merge" && event.commit !== null && event.branch !== null && event.into) {
        noteMerged(payload.sessionId, event.branch, event.into);
      }
      if (LIST_CHANGING_EVENTS.has(payload.event.type)) {
        void refreshSessions();
        // A worker's or a run's state shows in the pinned orchestrators.
        void refreshOrchestrators();
      }
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for session events: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [refreshSessions, refreshOrchestrators]);

  useEffect(() => {
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    // A change can move a worker's stage, which the session list shows,
    // without any session event. Read both again.
    listen<string>(ORCHESTRATOR_CHANGED_EVENT, () => {
      void refreshOrchestrators();
      void refreshSessions();
    })
      .then((fn) => {
        if (subscribed) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for orchestrator changes: ${String(e)}`));
    return () => {
      subscribed = false;
      unlisten?.();
    };
  }, [refreshOrchestrators, refreshSessions]);

  /** Counts the chats loaded, so opening the same one again counts too. */
  const [openings, setOpenings] = useState(0);

  /** Follow a session's live events, then read what was saved. */
  const loadFeed = useCallback(async (sessionId: string) => {
    openId.current = sessionId;
    const held = heldErrors.current.get(sessionId) ?? null;
    heldErrors.current.delete(sessionId);
    setSessionError(held);
    setFeed(newFeed(sessionId));
    try {
      const saved = await loadTranscript(sessionId);
      setFeed((prev) => (prev && prev.sessionId === sessionId ? withTranscript(prev, saved) : prev));
      setOpenings((n) => n + 1);
    } catch (e: unknown) {
      setSessionError(`Could not load the conversation: ${String(e)}`);
      setFeed((prev) => (prev && prev.sessionId === sessionId ? withTranscript(prev, []) : prev));
    }
  }, []);

  const open = useCallback(
    async (sessionId: string) => {
      setOrchestratorId(null);
      setCreatingOrchestrator(false);
      setShowingArchive(false);
      setNotice(null);
      await loadFeed(sessionId);
    },
    [loadFeed],
  );

  const holdSessionError = useCallback((sessionId: string, message: string) => {
    heldErrors.current.set(sessionId, message);
  }, []);

  const showNew = useCallback(() => {
    openId.current = null;
    setSessionError(null);
    setNotice(null);
    setFeed(null);
    setOrchestratorId(null);
    setCreatingOrchestrator(false);
    setShowingArchive(false);
  }, []);

  const showArchive = useCallback(() => {
    showNew();
    setShowingArchive(true);
  }, [showNew]);

  const openOrchestrator = useCallback((id: string) => {
    setOrchestratorId(id);
    setCreatingOrchestrator(false);
    setShowingArchive(false);
    setSessionError(null);
    setNotice(null);
  }, []);

  const showNewOrchestrator = useCallback(() => {
    openId.current = null;
    setFeed(null);
    setOrchestratorId(null);
    setCreatingOrchestrator(true);
    setShowingArchive(false);
    setSessionError(null);
    setNotice(null);
  }, []);

  // Turning orchestrators off closes an open orchestrator, its form or its
  // run's conversation, and forgets the list. A plain session stays open.
  // Runs on a change of the setting only; it reads the state as it is then.
  useEffect(() => {
    if (orchestratorsOn) return;
    const runOpen = openId.current !== null && orchestrators.some((o) => o.run?.id === openId.current);
    if (orchestratorId !== null || creatingOrchestrator || runOpen) showNew();
    setOrchestrators([]);
    setOrchestratorsLoaded(false);
    setOrchestratorsError(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [orchestratorsOn]);

  // The chat just opened reads as ended, but the list says its agent runs.
  // It could take no message and Resume would refuse, so restart it. The
  // backend checks again, because the list can be a moment old.
  useEffect(() => {
    if (!feed?.loaded || !feed.view.exited) return;
    const openedId = feed.sessionId;
    if (!sessions.some((s) => s.id === openedId && s.running)) return;
    recoverSession(openedId)
      .then((restarted) => (restarted ? refreshSessions() : undefined))
      .catch((e: unknown) => {
        if (openId.current === openedId) setSessionError(`Could not restart the session: ${String(e)}`);
      });
    // Runs once each time a chat opens; the view and list are read as they
    // are then, so an exit while the chat is open does not start a check.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openings]);

  // Tell the backend which session the user is in while the window has
  // focus, so an orchestrator leaves that session to the user. Only while
  // orchestrators are on: the command refuses otherwise.
  const viewedSessionId = feed?.sessionId ?? null;
  useEffect(() => {
    if (!active || !orchestratorsOn) return;
    const report = () => {
      setFocusedSession(document.hasFocus() ? viewedSessionId : null).catch((e: unknown) =>
        console.warn("[orchestrators] could not report the open session", e),
      );
    };
    report();
    window.addEventListener("focus", report);
    window.addEventListener("blur", report);
    return () => {
      window.removeEventListener("focus", report);
      window.removeEventListener("blur", report);
      setFocusedSession(null).catch((e: unknown) => console.warn("[orchestrators] could not clear the open session", e));
    };
  }, [active, orchestratorsOn, viewedSessionId]);

  // Remember the open session's project for the next new session. A session
  // names its project by key, or by name for older sessions. One with no
  // known project, such as an orchestrator's run, leaves the last one.
  const [lastViewedProject, setLastViewedProject] = useState<string | null>(null);
  useEffect(() => {
    if (viewedSessionId === null) return;
    const viewed = sessions.find((s) => s.id === viewedSessionId)?.project;
    const known = projects.find((p) => p.key === viewed) ?? projects.find((p) => p.name === viewed);
    if (known) setLastViewedProject(known.key);
  }, [viewedSessionId, sessions, projects]);

  // An open orchestrator shows its live run's conversation. When a run
  // starts or ends, the feed follows. A deleted orchestrator closes.
  const openRunId = orchestrators.find((o) => o.id === orchestratorId)?.run?.id ?? null;
  const orchestratorKnown = orchestrators.some((o) => o.id === orchestratorId);
  useEffect(() => {
    if (orchestratorId === null) return;
    if (!orchestratorKnown) {
      // Gone from a list that has loaded: it was deleted, so it closes.
      if (orchestratorsLoaded) showNew();
      return;
    }
    if (openRunId === openId.current) return;
    if (openRunId !== null) {
      void loadFeed(openRunId);
    } else {
      openId.current = null;
      setFeed(null);
    }
  }, [orchestratorId, openRunId, orchestratorKnown, orchestratorsLoaded, loadFeed, showNew]);

  // Another project opened: a session of a different project does not stay
  // open under it. A session not in the list yet (a list still loading, or
  // one opened together with its project) stays open.
  const shownProject = useRef(project);
  useEffect(() => {
    const previous = shownProject.current;
    shownProject.current = project;
    if (project === null || project === previous || openId.current === null) return;
    const openSession = sessions.find((s) => s.id === openId.current);
    if (!openSession) return;
    const projectName = projects.find((p) => p.key === project)?.name;
    if (openSession.project !== project && openSession.project !== projectName) showNew();
    // Runs on a project change only; the lists are read as they are then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [project]);

  // The scope changed: a session of a project outside it does not stay
  // open. An empty scope is skipped, because it is also how a scope reads
  // while its projects load.
  useEffect(() => {
    if (project !== null || scope === null || scope.size === 0 || openId.current === null) return;
    const openSession = sessions.find((s) => s.id === openId.current);
    if (!openSession) return;
    const nameOf = (key: string) => projects.find((p) => p.key === key)?.name ?? key;
    if (sessionsForProjects([openSession], scope, nameOf).length === 0) showNew();
    // Runs on a scope change only; the lists are read as they are then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scope]);

  const startDraft = useCallback(
    (draftProject: string, text: string, taskLink?: TaskLink) => {
      showNew();
      setDraft((prev) => ({ id: (prev?.id ?? 0) + 1, project: draftProject, text, taskLink }));
    },
    [showNew],
  );

  const clearDraft = useCallback(() => setDraft(null), []);

  const setArchived = useCallback(
    async (sessionId: string, archived: boolean, from: ArchiveFrom) => {
      setSessionError(null);
      setNotice(null);
      try {
        const cleanups = await setSessionArchived(sessionId, archived, from);
        setNotice(archiveCleanupsMessage(cleanups));
      } catch (e: unknown) {
        if (e instanceof ArchiveCleanupUnreadable) {
          setNotice(`The session was ${archived ? "archived" : "unarchived"}, but Automatic could not tell what happened to its worktree.`);
        } else {
          setSessionError(`Could not ${archived ? "archive" : "unarchive"} the session: ${String(e)}`);
        }
      }
      await refreshSessions();
    },
    [refreshSessions],
  );

  const setOnHold = useCallback(
    async (sessionId: string, onHold: boolean) => {
      setSessionError(null);
      try {
        await setSessionOnHold(sessionId, onHold);
      } catch (e: unknown) {
        const action = onHold ? "Could not put the session on hold" : "Could not take the session off hold";
        setSessionError(`${action}: ${String(e)}`);
      }
      await refreshSessions();
    },
    [refreshSessions],
  );

  const setPaused = useCallback(
    async (sessionId: string, paused: boolean) => {
      setSessionError(null);
      try {
        const status = await (paused ? pauseSession(sessionId) : restartPausedSession(sessionId));
        if (status === "pending") setSessionError(PROMPT_PENDING_NOTICE);
      } catch (e: unknown) {
        setSessionError(`Could not ${paused ? "pause" : "restart"} the session: ${String(e)}`);
      }
      await refreshSessions();
    },
    [refreshSessions],
  );

  /** Runs one bulk action at a time. The provider keeps the flag, so leaving the view does not reset it. */
  const [bulkBusy, setBulkBusy] = useState(false);
  const bulkRunning = useRef(false);

  /** Runs a bulk action, then refreshes both lists. Resolves to the message to show, or null. */
  const runBulk = useCallback(
    async (verb: "pause" | "stop", targets: BulkTargets, eligible: (session: SessionSummary) => boolean, step: BulkStep) => {
      if (bulkRunning.current) return "Another pause or stop is still running.";
      bulkRunning.current = true;
      setBulkBusy(true);
      try {
        return await applyBulk(verb, targets, eligible, step);
      } finally {
        await refreshSessions();
        await refreshOrchestrators();
        bulkRunning.current = false;
        setBulkBusy(false);
      }
    },
    [refreshSessions, refreshOrchestrators],
  );

  const pauseAll = useCallback((targets: BulkTargets) => runBulk("pause", targets, canPause, pauseSession), [runBulk]);

  const stopAll = useCallback((targets: BulkTargets) => runBulk("stop", targets, canStopTurn, cancelTurn), [runBulk]);

  const moveToProject = useCallback(
    async (sessionId: string, project: string) => {
      setSessionError(null);
      setNotice(null);
      const name = projects.find((p) => p.key === project)?.name ?? project;
      try {
        await moveSessionToProject(sessionId, project);
        setNotice(`The session moved to ${name}.`);
      } catch (e: unknown) {
        setSessionError(`Could not move the session to ${name}: ${String(e)}`);
      }
      await refreshSessions();
    },
    [projects, refreshSessions],
  );

  const setComplete = useCallback(
    async (sessionId: string, complete: boolean | null) => {
      setSessionError(null);
      try {
        await setSessionComplete(sessionId, complete);
      } catch (e: unknown) {
        setSessionError(`Could not change whether the session is complete: ${String(e)}`);
      }
      await refreshSessions();
    },
    [refreshSessions],
  );

  const rename = useCallback(
    async (sessionId: string, title: string) => {
      setSessionError(null);
      try {
        await renameSession(sessionId, title);
      } catch (e: unknown) {
        setSessionError(`Could not rename the session: ${String(e)}`);
      }
      await refreshSessions();
    },
    [refreshSessions],
  );

  const removeSession = useCallback(
    async (sessionId: string) => {
      setSessionError(null);
      try {
        await deleteSession(sessionId);
        forgetFeatureChoice(sessionId);
        forgetNextStep(sessionId);
        saveDraft(sessionDraftKey(sessionId), EMPTY_DRAFT);
        if (openId.current === sessionId) showNew();
      } catch (e: unknown) {
        setSessionError(`Could not delete the session: ${String(e)}`);
      }
      await refreshSessions();
    },
    [refreshSessions, showNew],
  );

  const removeArchived = useCallback(
    async (sessionIds: readonly string[]) => {
      let failed = 0;
      let firstError: unknown = null;
      let skipped = 0;
      for (const id of sessionIds) {
        try {
          if (!(await deleteArchivedSession(id))) {
            skipped += 1;
            continue;
          }
          forgetFeatureChoice(id);
          forgetNextStep(id);
          saveDraft(sessionDraftKey(id), EMPTY_DRAFT);
          if (openId.current === id) showNew();
        } catch (e: unknown) {
          failed += 1;
          firstError ??= e;
        }
      }
      await refreshSessions();
      const problems: string[] = [];
      if (failed > 0) problems.push(`Could not delete ${failed} of ${sessionIds.length}: ${String(firstError)}`);
      if (skipped > 0) problems.push(`Skipped ${skipped} no longer archived, or in use.`);
      return problems.length > 0 ? problems.join(" ") : null;
    },
    [refreshSessions, showNew],
  );

  // The same order as `error` below, so this clears the one on screen.
  const dismissError = () => {
    if (sessionsError !== null) setSessionsError(null);
    else if (orchestratorsError !== null) setOrchestratorsError(null);
    else setError(null);
  };

  const value: AgentSessionsState = {
    agents,
    projects,
    sessions,
    feed,
    // A list's own failure shows before an unrelated one. See `error`.
    error: sessionsError ?? orchestratorsError ?? error,
    dismissError,
    sessionError,
    setSessionError,
    holdSessionError,
    notice,
    dismissNotice: () => setNotice(null),
    refreshAgents,
    refreshSessions,
    open,
    showNew,
    showingArchive,
    showArchive,
    startDraft,
    draft,
    clearDraft,
    setArchived,
    setOnHold,
    setPaused,
    pauseAll,
    stopAll,
    bulkBusy,
    moveToProject,
    setComplete,
    rename,
    removeSession,
    removeArchived,
    projectName: (key) => projects.find((p) => p.key === key)?.name ?? key,
    projectDirectory: (key) => projects.find((p) => p.key === key)?.directory ?? null,
    agentLabel: (id) => agents.find((a) => a.agent === id)?.label ?? id,
    projectFilter: project,
    lastViewedProject,
    scopeFilter: project === null ? scope : null,
    orchestrators,
    orchestratorsLoaded,
    orchestratorsOn,
    refreshOrchestrators,
    orchestratorId,
    openOrchestrator,
    creatingOrchestrator,
    showNewOrchestrator,
    orchestratorName: (id) => orchestrators.find((o) => o.id === id)?.name ?? null,
  };

  return <AgentSessionsContext.Provider value={value}>{children}</AgentSessionsContext.Provider>;
}

/** The shared agent sessions state. Throws outside `AgentSessionsProvider`. */
export function useAgentSessions(): AgentSessionsState {
  const state = useContext(AgentSessionsContext);
  if (!state) throw new Error("useAgentSessions must be used inside AgentSessionsProvider");
  return state;
}
