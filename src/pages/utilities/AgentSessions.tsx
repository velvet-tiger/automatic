import { AlertCircle, Terminal } from "lucide-react";
import { cancelTurn, respondPermission, resumeSession, sendPrompt, stopSession } from "../../lib/agentSessions";
import { useAgentSessions } from "./agent-sessions/AgentSessionsProvider";
import NewSession from "./agent-sessions/NewSession";
import SessionPanel from "./agent-sessions/SessionPanel";

/**
 * Agent sessions: chat with the user's own Claude Code or Codex CLI in a
 * project's folder. The session list sits in the Workspace sidebar; this
 * pane shows the open session, or the form to start one. Sessions keep
 * running when the user leaves the section.
 */
export default function AgentSessions() {
  const {
    agents,
    projects,
    sessions,
    feed,
    error,
    sessionError,
    setSessionError,
    refreshAgents,
    refreshSessions,
    open,
    projectName,
    agentLabel,
  } = useAgentSessions();

  const act = (action: () => Promise<void>) => {
    setSessionError(null);
    action().catch((e: unknown) => setSessionError(String(e)));
  };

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
