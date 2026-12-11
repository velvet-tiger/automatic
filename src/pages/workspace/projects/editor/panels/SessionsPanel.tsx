import { useCallback, useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Plus } from "lucide-react";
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
 * Why a new session cannot start in the project, or null when it can. A
 * session runs in the project folder, so a project without one cannot take
 * a session. A read-only project cannot take one either.
 */
export function newSessionBlockedReason(hasFolder: boolean, readOnly: boolean): string | null {
  if (!hasFolder) return "This project has no folder, so a session has nowhere to run.";
  if (readOnly) return "This project is read-only, so it cannot take a new session.";
  return null;
}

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
  /** Whether the project has a folder. A session runs in it. */
  hasFolder: boolean;
  /** Whether the project is read-only. */
  readOnly: boolean;
  /** Shows the Workspace session pane. Called before the session opens. */
  onShowSessions: () => void;
}

/**
 * The project's Sessions tab: the Workspace agent sessions that ran in this
 * project, grouped by what they need from the user. Selecting one opens it
 * in the Workspace. The New session button opens the Workspace's new-session
 * form with this project picked.
 *
 * It reads the session list itself, because the shared Workspace state only
 * loads while the Workspace is in front. Session events keep it current.
 */
export function SessionsPanel({ projectKey, projectName, hasFolder, readOnly, onShowSessions }: SessionsPanelProps) {
  const { open, startDraft } = useAgentSessions();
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
  const blockedReason = newSessionBlockedReason(hasFolder, readOnly);
  // An empty message leaves the project's unsent message as it is.
  const newButton = (
    <button
      type="button"
      onClick={() => {
        startDraft(projectKey, "");
        onShowSessions();
      }}
      disabled={blockedReason !== null}
      title={blockedReason ?? undefined}
      className="flex w-fit items-center gap-2 px-3 py-1.5 rounded-md text-[13px] font-medium text-text-base bg-bg-input border border-border-strong/40 hover:bg-bg-sidebar transition-colors disabled:opacity-50 disabled:cursor-not-allowed disabled:hover:bg-bg-input"
    >
      <Plus size={14} className="shrink-0" />
      New session
    </button>
  );

  if (mine.length === 0) {
    return (
      <div className="space-y-4">
        {newButton}
        <SummaryCard title="Sessions">
          <p className="text-[13px] text-text-muted">No sessions have run in this project yet.</p>
        </SummaryCard>
      </div>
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
      {newButton}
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
