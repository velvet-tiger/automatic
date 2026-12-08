import { useCallback, useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  AGENT_SESSION_EVENT,
  LIST_CHANGING_EVENTS,
  groupSessions,
  listSessions,
  SESSION_GROUPS,
  type AgentId,
  type SessionEventPayload,
  type SessionSummary,
} from "../../../../../lib/agentSessions";
import { useAgentSessions } from "../../../../utilities/agent-sessions/AgentSessionsProvider";
import SessionStatus from "../../../../utilities/agent-sessions/SessionStatus";
import { SummaryCard } from "../SummaryCharts";

/**
 * Names for the agents a Workspace session can run. The Workspace reads
 * these from the installed CLIs, which this tab does not check.
 */
const AGENT_LABELS: Record<AgentId, string> = {
  claude: "Claude Code",
  codex: "Codex CLI",
};

/**
 * The sessions that ran in one project. A session names its project by
 * local_key, or by name for sessions saved before keys existed.
 */
export function sessionsForProject(
  sessions: readonly SessionSummary[],
  projectKey: string,
  projectName: string,
): SessionSummary[] {
  return sessions.filter((s) => s.project === projectKey || s.project === projectName);
}

interface SessionsPanelProps {
  /** The project's local_key. */
  projectKey: string;
  projectName: string;
  /** Shows the Workspace session pane. Called before the session opens. */
  onShowSessions: () => void;
}

/**
 * The project's Sessions tab: the Workspace agent sessions that ran in this
 * project, grouped by what they need from the user. Selecting one opens it
 * in the Workspace.
 *
 * It reads the session list itself, because the shared Workspace state only
 * loads while the Workspace is in front. Session events keep it current.
 */
export function SessionsPanel({ projectKey, projectName, onShowSessions }: SessionsPanelProps) {
  const { open } = useAgentSessions();
  const [sessions, setSessions] = useState<SessionSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setSessions(await listSessions());
      setError(null);
    } catch (e: unknown) {
      setError(`Could not list the sessions: ${String(e)}`);
    }
  }, []);

  useEffect(() => {
    void refresh();
    let subscribed = true;
    let unlisten: UnlistenFn | null = null;
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      if (LIST_CHANGING_EVENTS.has(payload.event.type)) void refresh();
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
  }, [refresh]);

  if (error) {
    return <p className="text-[13px] text-danger">{error}</p>;
  }
  if (sessions === null) {
    return <p className="text-[13px] text-text-muted">Loading sessions…</p>;
  }

  const mine = sessionsForProject(sessions, projectKey, projectName);
  if (mine.length === 0) {
    return (
      <SummaryCard title="Sessions">
        <p className="text-[13px] text-text-muted">
          No sessions have run in this project yet. Start one from the Workspace.
        </p>
      </SummaryCard>
    );
  }

  const groups = groupSessions(mine);

  const row = (session: SessionSummary) => (
    <li key={session.id}>
      <button
        type="button"
        onClick={() => {
          onShowSessions();
          void open(session.id);
        }}
        className="w-full text-left px-2 py-1.5 -mx-2 rounded-md hover:bg-bg-sidebar transition-colors"
      >
        <div className="text-[13px] font-medium text-text-base truncate">{session.title ?? "New session"}</div>
        <SessionStatus session={session}>{AGENT_LABELS[session.agent] ?? session.agent}</SessionStatus>
      </button>
    </li>
  );

  return (
    <div className="space-y-4">
      {SESSION_GROUPS.map(
        ({ key, title }) =>
          groups[key].length > 0 && (
            <SummaryCard key={key} title={title} aside={String(groups[key].length)}>
              <ul className="space-y-0.5">{groups[key].map(row)}</ul>
            </SummaryCard>
          ),
      )}
    </div>
  );
}
