import { Plus } from "lucide-react";
import { whenLabel, type SessionSummary } from "../../../lib/agentSessions";
import { useAgentSessions } from "./AgentSessionsProvider";

/**
 * The Workspace sidebar: a button to start a session, then the saved
 * sessions, running ones first. Selecting one opens it in the main pane.
 * When a project is selected in the project column, only its sessions show.
 */
export default function SessionList({ onShowSessions }: {
  /** Shows the Agent Sessions pane, for when another tab is in front. */
  onShowSessions: () => void;
}) {
  const { sessions, feed, open, showNew, projectName, agentLabel, projectFilter } = useAgentSessions();
  const selectedId = feed?.sessionId ?? null;
  const visible = projectFilter === null ? sessions : sessions.filter((s) => s.project === projectFilter);
  const running = visible.filter((s) => s.running);
  const earlier = visible.filter((s) => !s.running);

  const row = (session: SessionSummary) => (
    <li key={session.id}>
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
        <div className="text-[11px] text-text-muted truncate">
          {session.running && <span className="text-success mr-1">●</span>}
          {agentLabel(session.agent)} · {projectName(session.project)}
          {!session.running && ` · ${whenLabel(session.updatedAt)}`}
        </div>
      </button>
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
            className={`w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium transition-colors ${
              selectedId === null ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
            }`}
          >
            <Plus size={14} className="shrink-0" />
            <span className="flex-1 text-left">New session</span>
          </button>
        </li>
      </ul>
      {running.length > 0 && (
        <div>
          <p className="px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">Running</p>
          <ul className="space-y-0.5">{running.map(row)}</ul>
        </div>
      )}
      {earlier.length > 0 && (
        <div>
          <p className="px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">Earlier</p>
          <ul className="space-y-0.5">{earlier.map(row)}</ul>
        </div>
      )}
      {projectFilter !== null && visible.length === 0 && (
        <p className="px-3 text-[12px] text-text-muted">No sessions in this project</p>
      )}
    </div>
  );
}
