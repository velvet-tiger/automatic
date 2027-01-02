import { useState, type ReactNode } from "react";
import { AlertCircle, Info } from "lucide-react";
import {
  cancelTurn,
  compactSession,
  respondPermission,
  answerQuestion,
  answerSessionRequest,
  repositoryNames,
  resumeSession,
  sessionSetTrust,
  trustSessionSet,
  untrustedFolders,
  DEFAULT_CHOICE,
  listModels,
  saveEffort,
  saveMode,
  saveModel,
  sendPrompt,
  restartTurn,
  setSessionWorkType,
  PROMPT_PENDING_NOTICE,
  setChoice,
  startingChoice,
  switchAgent,
  setPermissionMode,
  trustWorktree,
  worktreeTrust,
  type FolderTrust,
  type SessionFeed,
  type SessionSummary,
  type SetFolderTrust,
} from "../../lib/agentSessions";
import type { ProjectEditorTab } from "../../lib/contextRail";
import { useSessionStartLayers } from "../../lib/sessionDefaultsSetting";
import { sessionProjectKey } from "../../lib/workspaceSessions";
import { useProjectGroups } from "../../lib/useProjectGroups";
import { useAgentSessions } from "./agent-sessions/AgentSessionsProvider";
import ArchivedSessions from "./agent-sessions/ArchivedSessions";
import DismissButton from "./agent-sessions/DismissButton";
import NewOrchestrator from "./agent-sessions/NewOrchestrator";
import NewSession from "./agent-sessions/NewSession";
import { SetTrustReview, TrustReview } from "./agent-sessions/TrustReview";
import OrchestratorView from "./agent-sessions/OrchestratorView";
import SessionPanel from "./agent-sessions/SessionPanel";
import { sendFromComposer } from "./agent-sessions/composerSend";
import { useOptionalTerminal } from "../../components/terminal/TerminalContext";
import type { EngineLinks } from "./agent-sessions/EngineMessageCard";

/** What the user must trust before a session resumes: its worktree, or the folders of a session over several repositories. */
type ResumeReview =
  | { kind: "folder"; sessionId: string; trust: FolderTrust }
  | { kind: "set"; sessionId: string; folders: SetFolderTrust[] };

/**
 * Agent sessions: chat with the user's own Claude Code or Codex CLI in a
 * project's folder. This is the pane of a project's Sessions area: the
 * session list sits to its left, and this pane shows the open session,
 * or the form to start one. Sessions keep running when the user leaves the
 * area.
 *
 * When the provider shows one project (`projectFilter`), the form starts
 * sessions in that project only. In the All sessions view (a null
 * `projectFilter`) it offers every project with a folder, or only those
 * in `scopeFilter` when the view shows a group.
 * `newSessionBlocked` says why the project cannot take a new session; the
 * reason then shows in place of the form. The Archive page, opened from the
 * list, also shows in this pane. `onOpenSettings` opens the open
 * session's project in its Settings area, at a tab when given, from the
 * session's Context Rail. `onShowInProject` opens the open session in its
 * project's own Sessions area. Views that show more than one project pass
 * it; the button shows only for a session whose project is known.
 * `onOpenGit` opens the open session's project in its Git area, from the
 * session's git actions while the Git plugin is on. `onOpenServer` shows one
 * of the project's dev servers in its Servers area, from the Context Rail.
 */
export default function AgentSessions({
  onOpenSettings,
  onShowInProject,
  onOpenGit,
  onOpenServer,
  newSessionBlocked = null,
}: {
  onOpenSettings: (projectKey: string, tab?: ProjectEditorTab) => void;
  onShowInProject?: (project: string) => void;
  onOpenGit?: (projectKey: string) => void;
  onOpenServer?: (projectKey: string, serverId: string) => void;
  newSessionBlocked?: string | null;
}) {
  const {
    agents,
    projects,
    sessions,
    feed,
    error,
    dismissError,
    sessionError,
    setSessionError,
    holdSessionError,
    notice,
    dismissNotice,
    refreshAgents,
    refreshSessions,
    open,
    projectName,
    projectDirectory,
    projectFilter,
    lastViewedProject,
    scopeFilter,
    draft,
    clearDraft,
    startDraft,
    setArchived,
    setPaused,
    rename,
    showNew,
    showingArchive,
    orchestratorId,
    creatingOrchestrator,
    openOrchestrator,
    refreshOrchestrators,
    orchestratorsOn,
  } = useAgentSessions();

  const act = (action: () => Promise<void>) => {
    setSessionError(null);
    action().catch((e: unknown) => setSessionError(String(e)));
  };

  const openSession = feed ? sessions.find((s) => s.id === feed.sessionId) : undefined;
  // The same rule as a project's Sessions area (newSessionBlockedReason): the
  // provider lists only projects with a folder, and read-only ones are left
  // out of All sessions' form. A project's own area shows the reason instead.
  // A scoped All sessions view (a group) offers only the scope's projects.
  const formProjects =
    projectFilter === null
      ? projects.filter((p) => !p.readOnly && (scopeFilter === null || scopeFilter.has(p.key)))
      : projects.filter((p) => p.key === projectFilter);

  const startLayers = useSessionStartLayers();
  const { groups: projectGroups } = useProjectGroups();
  const terminal = useOptionalTerminal();

  // The worktree a resume needs the user to review before its session starts.
  const [review, setReview] = useState<ResumeReview | null>(null);
  const [trusting, setTrusting] = useState(false);

  /** The trust to review when `session` runs in a worktree that is not trusted, else null. */
  const reviewFor = async (session: SessionSummary): Promise<ResumeReview | null> => {
    if (session.repositories?.some((r) => r.branch)) {
      const folders = untrustedFolders(await sessionSetTrust(session.project, session.folder, repositoryNames(session), session.agent));
      return folders.length === 0 ? null : { kind: "set", sessionId: session.id, folders };
    }
    if (!session.worktreeBranch) return null;
    const trust = await worktreeTrust(session.project, session.folder, session.agent);
    return trust.trusted ? null : { kind: "folder", sessionId: session.id, trust };
  };

  /** Show the trust review of `session`'s worktree after a start that failed, when it needs one. */
  const showReview = async (session: SessionSummary) => {
    try {
      setReview(await reviewFor(session));
    } catch (e: unknown) {
      // The start's own error is on the page already. A folder that is no
      // worktree has nothing to review.
      console.warn("[agent-sessions] could not read the worktree's trust", e);
    }
  };

  const resume = async (session: SessionSummary) => {
    setSessionError(null);
    setReview(null);
    try {
      await resumeSession(session.id);
      await refreshSessions();
    } catch (e: unknown) {
      setSessionError(String(e));
      await showReview(session);
    }
  };

  const trustAndResume = async (session: SessionSummary, shown: ResumeReview) => {
    setTrusting(true);
    try {
      if (shown.kind === "set") await trustSessionSet(session.project, session.folder, shown.folders);
      else await trustWorktree(session.project, session.folder, shown.trust);
      await resume(session);
    } catch (e: unknown) {
      setSessionError(String(e));
      // The folder may have changed since, so show them as they are now.
      setReview(await reviewFor(session).catch(() => null));
    } finally {
      setTrusting(false);
    }
  };

  // Messages and notices in a chat name other sessions by id; the chat names them by title.
  const engineLinks: EngineLinks = {
    title: (id) => sessions.find((s) => s.id === id)?.title ?? null,
    open: (id) => void open(id),
    exists: (id) => sessions.some((s) => s.id === id),
  };

  /** The chat pane for `openSession`, whose live feed is `feed`. `aboveComposer` shows right above its message box. `orchestratorScope` names what the orchestrator works on when the session is its run, and is null for any other session. */
  const panelFor = (
    openSession: SessionSummary,
    feed: SessionFeed,
    aboveComposer: ReactNode = null,
    showInProject?: () => void,
    orchestratorScope: string | null = null,
  ) => (
    <SessionPanel
      key={openSession.id}
      session={openSession}
      aboveComposer={
        review?.sessionId === openSession.id && !openSession.running ? (
          <div className="mb-2">
            {review.kind === "set" ? (
              <SetTrustReview
                folders={review.folders}
                busy={trusting}
                onTrust={() => void trustAndResume(openSession, review)}
                onCancel={() => setReview(null)}
              />
            ) : (
              <TrustReview
                trust={review.trust}
                busy={trusting}
                onTrust={() => void trustAndResume(openSession, review)}
                onCancel={() => setReview(null)}
              />
            )}
          </div>
        ) : (
          aboveComposer
        )
      }
      engineLinks={engineLinks}
      agents={agents}
      projectName={projectName(openSession.project)}
      projectDirectory={projectDirectory(openSession.project)}
      taskProjectKey={sessionProjectKey(openSession.project, projects)}
      orchestratorScope={orchestratorScope}
      // An orchestrator run takes no place in the queue.
      hasMergeQueue={orchestratorScope === null}
      onOpenProject={(tab) => onOpenSettings(openSession.project, tab)}
      onOpenGitArea={onOpenGit ? () => onOpenGit(openSession.project) : undefined}
      onOpenServer={onOpenServer ? (serverId) => onOpenServer(openSession.project, serverId) : undefined}
      onShowInProject={showInProject}
      onOpenInNewSession={
        // Only where the form would take the project; elsewhere it would refuse it.
        newSessionBlocked === null && formProjects.some((p) => p.key === openSession.project)
          ? (text) => startDraft(openSession.project, text)
          : undefined
      }
      view={feed.view}
      loading={!feed.loaded}
      error={sessionError}
      onDismissError={() => setSessionError(null)}
      onSend={(text, attachments, press) =>
        sendFromComposer(text, attachments, {
          agent: feed.view.agent ?? openSession.agent,
          sendPrompt: (message, files, merge) => sendPrompt(openSession.id, message, files, merge),
          compact: () => compactSession(openSession.id),
          runInTerminal: terminal
            ? // The user typed it, so it runs at once in a command tab of its own.
              (command) => terminal.runCommand({ folder: openSession.folder, command })
            : null,
          setError: setSessionError,
        }, press)
      }
      onRunCommand={
        terminal
          ? // The agent wrote it, so the panel shows it and runs it only when the user presses Run.
            (command) => terminal.requestRun({ folder: openSession.folder, command })
          : undefined
      }
      onRestartTurn={() =>
        act(async () => {
          if ((await restartTurn(openSession.id)) === "pending") setSessionError(PROMPT_PENDING_NOTICE);
        })
      }
      // A run is paused through its orchestrator.
      onSetPaused={orchestratorScope !== null ? undefined : async (paused) => {
        await setPaused(openSession.id, paused);
        // Restarting an ended session resumes it, which can need a review.
        if (!paused && !openSession.running) await showReview(openSession);
      }}
      onSetWorkType={orchestratorScope !== null ? undefined : async (workType) => {
        setSessionError(null);
        try {
          if ((await setSessionWorkType(openSession.id, workType)) === "pending") setSessionError(PROMPT_PENDING_NOTICE);
        } catch (e: unknown) {
          setSessionError(`Could not change the work type: ${String(e)}`);
        }
        await refreshSessions();
      }}
      onArchive={() => void setArchived(openSession.id, true, "chat")}
      onRename={(title) => void rename(openSession.id, title)}
      onCancel={() => act(() => cancelTurn(openSession.id))}
      onCompact={() =>
        act(async () => {
          if ((await compactSession(openSession.id)) === "pending") setSessionError(PROMPT_PENDING_NOTICE);
        })
      }
      onAnswer={(requestId, optionId) => act(() => respondPermission(openSession.id, requestId, optionId))}
      onAnswerQuestion={(requestId, answers) => act(() => answerQuestion(openSession.id, requestId, answers))}
      onAnswerSessionRequest={async (shown, answer) => {
        // The card shows a failure, so it is not put on the page as well.
        await answerSessionRequest(openSession.id, shown, answer);
        // So that Open session finds the new one in the list.
        await refreshSessions();
      }}
      onSetMode={(mode) =>
        act(async () => {
          await setPermissionMode(openSession.id, mode);
          // The next new chat in this project starts in this mode.
          saveMode(openSession.project, mode);
        })
      }
      onSetChoice={(choice) =>
        act(async () => {
          await setChoice(openSession.id, choice);
          // The next time this model runs in this project, it starts at this effort.
          const agent = feed.view.agent ?? openSession.agent;
          saveModel(openSession.project, agent, choice.model);
          saveEffort(openSession.project, agent, choice.model, choice.effort);
        })
      }
      onSwitchAgent={(agent, plan) =>
        act(async () => {
          // The new agent starts on the model last chosen for it in this
          // project, as a new chat does, with that model's own effort,
          // else on the new session defaults.
          const choice = await listModels(agent, plan)
            .then((models) => startingChoice(openSession.project, agent, models, startLayers))
            .catch((e: unknown) => {
              console.warn(`[agent-sessions] could not list the ${agent} models`, e);
              return DEFAULT_CHOICE;
            });
          await switchAgent(openSession.id, agent, choice, plan);
          await refreshSessions();
        })
      }
      onResume={() => resume(openSession)}
    />
  );


  return (
    <div className="flex flex-col h-full">
      {error && (
        <div className="flex items-start gap-2 px-5 py-2 text-[12px] text-danger border-b border-border-strong/40">
          <AlertCircle size={14} className="mt-0.5 shrink-0" />
          <span className="min-w-0 flex-1 break-words">{error}</span>
          <DismissButton onClick={dismissError} />
        </div>
      )}
      {notice && (
        <div role="status" className="flex items-start gap-2 px-5 py-2 text-[12px] text-text-muted border-b border-border-strong/40">
          <Info size={14} className="mt-0.5 shrink-0" />
          <span className="min-w-0 flex-1 break-words">{notice}</span>
          <DismissButton onClick={dismissNotice} />
        </div>
      )}
      <div className="flex-1 flex min-h-0">
        {orchestratorsOn && creatingOrchestrator ? (
          <NewOrchestrator
            onSaved={(saved) => {
              void refreshOrchestrators().then(() => openOrchestrator(saved.id));
            }}
            onCancel={showNew}
          />
        ) : orchestratorsOn && orchestratorId !== null ? (
          <OrchestratorView
            key={orchestratorId}
            id={orchestratorId}
            runPanel={(run, aboveComposer, scopeName) =>
              feed && feed.sessionId === run.id ? panelFor(run, feed, aboveComposer, undefined, scopeName) : null
            }
          />
        ) : feed && openSession ? (
          panelFor(
            openSession,
            feed,
            null,
            // A project's own area has nowhere to jump to. A session whose
            // project was removed has no project page to open.
            onShowInProject && projectFilter === null && projectDirectory(openSession.project) !== null
              ? () => onShowInProject(openSession.project)
              : undefined,
          )
        ) : showingArchive ? (
          <ArchivedSessions key={projectFilter} />
        ) : newSessionBlocked !== null ? (
          <div className="flex-1 flex items-center justify-center p-8">
            <p className="max-w-sm text-center text-[13px] text-text-muted">{newSessionBlocked}</p>
          </div>
        ) : (
          <NewSession
            agents={agents}
            projects={formProjects}
            groups={projectGroups}
            sessions={sessions}
            preferredProject={projectFilter}
            lastViewedProject={lastViewedProject}
            draft={draft}
            onDraftUsed={clearDraft}
            onRecheck={refreshAgents}
            onStarted={(id, sendError, formShown) => {
              // Opening the session shows the error. A user who has moved on
              // sees it when they open the session.
              if (sendError !== null) holdSessionError(id, sendError);
              // Open it once the list has it, so the chat replaces this pane.
              // The first message can take a while to send. A user who opened
              // something else meanwhile stays there.
              void refreshSessions().then(() => (formShown ? open(id) : undefined));
            }}
          />
        )}
      </div>
    </div>
  );
}
