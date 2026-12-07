import { useCallback, useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AlertCircle, Terminal } from "lucide-react";
import {
  AGENT_SESSION_EVENT,
  cancelTurn,
  listAgents,
  listSessions,
  loadTranscript,
  newFeed,
  respondPermission,
  resumeSession,
  sendPrompt,
  stopSession,
  withLiveEvent,
  withTranscript,
  type AgentSetup,
  type SessionEventPayload,
  type SessionFeed,
  type SessionSummary,
} from "../../lib/agentSessions";
import { loadProjectSummaries, projectKeyOf } from "../../lib/projectIdentity";
import NewSession, { type ProjectOption } from "./agent-sessions/NewSession";
import SessionList from "./agent-sessions/SessionList";
import SessionPanel from "./agent-sessions/SessionPanel";

/** Events after which the session list is read again. */
const LIST_CHANGING_EVENTS = new Set(["started", "userPrompt", "exited"]);

/**
 * Agent sessions: chat with the user's own Claude Code or Codex CLI in a
 * project's folder. Sessions keep running when this page closes; opening
 * one reads its saved transcript and follows its live events.
 */
export default function AgentSessions() {
  const [agents, setAgents] = useState<AgentSetup[]>([]);
  const [projects, setProjects] = useState<ProjectOption[]>([]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [feed, setFeed] = useState<SessionFeed | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sessionError, setSessionError] = useState<string | null>(null);
  // The listener reads the open session id without re-subscribing.
  const openId = useRef<string | null>(null);

  const refreshSessions = useCallback(async () => {
    try {
      setSessions(await listSessions());
    } catch (e: unknown) {
      setError(`Could not list the sessions: ${String(e)}`);
    }
  }, []);

  const refreshAgents = useCallback(async () => {
    try {
      setAgents(await listAgents());
    } catch (e: unknown) {
      setError(`Could not check the agent CLIs: ${String(e)}`);
    }
  }, []);

  useEffect(() => {
    void refreshAgents();
    void refreshSessions();
    loadProjectSummaries()
      .then((summaries) =>
        setProjects(summaries.filter((s) => s.directory).map((s) => ({ key: projectKeyOf(s), name: s.name }))),
      )
      .catch((e: unknown) => setError(`Could not load projects: ${String(e)}`));
  }, [refreshAgents, refreshSessions]);

  useEffect(() => {
    let active = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      if (payload.sessionId === openId.current) {
        setFeed((prev) => (prev ? withLiveEvent(prev, payload) : prev));
      }
      if (LIST_CHANGING_EVENTS.has(payload.event.type)) void refreshSessions();
    })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      })
      .catch((e: unknown) => setError(`Could not listen for session events: ${String(e)}`));
    return () => {
      active = false;
      unlisten?.();
    };
  }, [refreshSessions]);

  /** Open a session: follow its live events, then read what was saved. */
  const open = useCallback(async (sessionId: string) => {
    openId.current = sessionId;
    setSessionError(null);
    setFeed(newFeed(sessionId));
    try {
      const saved = await loadTranscript(sessionId);
      setFeed((prev) => (prev && prev.sessionId === sessionId ? withTranscript(prev, saved) : prev));
    } catch (e: unknown) {
      setSessionError(`Could not load the conversation: ${String(e)}`);
      setFeed((prev) => (prev && prev.sessionId === sessionId ? withTranscript(prev, []) : prev));
    }
  }, []);

  const showNew = () => {
    openId.current = null;
    setFeed(null);
  };

  const act = (action: () => Promise<void>) => {
    setSessionError(null);
    action().catch((e: unknown) => setSessionError(String(e)));
  };

  const projectName = (key: string) => projects.find((p) => p.key === key)?.name ?? key;
  const agentLabel = (id: string) => agents.find((a) => a.agent === id)?.label ?? id;
  const openSession = feed ? sessions.find((s) => s.id === feed.sessionId) : undefined;

  return (
    <div className="flex flex-col h-full">
      <div className="border-b border-border-strong/40 px-5 py-3 flex items-center gap-2 bg-bg-base shrink-0">
        <Terminal size={15} className="text-brand" />
        <span className="text-[13px] font-medium text-text-base">Agent Sessions</span>
      </div>
      {error && (
        <div className="flex items-start gap-2 px-5 py-2 text-[12px] text-danger border-b border-border-strong/40">
          <AlertCircle size={14} className="mt-0.5 shrink-0" />
          <span className="break-words">{error}</span>
        </div>
      )}
      <div className="flex-1 flex min-h-0">
        <SessionList
          sessions={sessions}
          agents={agents}
          selectedId={feed?.sessionId ?? null}
          projectName={projectName}
          onSelect={(id) => void open(id)}
          onNew={showNew}
        />
        {feed && openSession ? (
          <SessionPanel
            key={openSession.id}
            session={openSession}
            agentLabel={agentLabel(openSession.agent)}
            projectName={projectName(openSession.project)}
            view={feed.view}
            loading={!feed.loaded}
            error={sessionError}
            onSend={(text) => act(() => sendPrompt(openSession.id, text))}
            onCancel={() => act(() => cancelTurn(openSession.id))}
            onAnswer={(requestId, optionId) => act(() => respondPermission(openSession.id, requestId, optionId))}
            onStop={() => act(() => stopSession(openSession.id))}
            onResume={async () => {
              setSessionError(null);
              try {
                await resumeSession(openSession.id);
                await refreshSessions();
              } catch (e: unknown) {
                setSessionError(String(e));
              }
            }}
          />
        ) : (
          <NewSession
            agents={agents}
            projects={projects}
            onRecheck={refreshAgents}
            onStarted={(id) => {
              // Open it once the list has it, so the chat replaces this pane.
              void refreshSessions().then(() => open(id));
            }}
          />
        )}
      </div>
    </div>
  );
}
