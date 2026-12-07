import { Plus } from "lucide-react";
import { whenLabel, type AgentSetup, type SessionSummary } from "../../../lib/agentSessions";

/**
 * The saved sessions, running ones first, with a button to start a new one.
 */
export default function SessionList({
  sessions,
  agents,
  selectedId,
  projectName,
  onSelect,
  onNew,
}: {
  sessions: SessionSummary[];
  agents: AgentSetup[];
  /** The open session, or null while the new-session pane shows. */
  selectedId: string | null;
  projectName: (key: string) => string;
  onSelect: (id: string) => void;
  onNew: () => void;
}) {
  const running = sessions.filter((s) => s.running);
  const earlier = sessions.filter((s) => !s.running);
  const agentLabel = (id: string) => agents.find((a) => a.agent === id)?.label ?? id;

  const row = (session: SessionSummary) => (
    <button
      key={session.id}
      onClick={() => onSelect(session.id)}
      className={`w-full text-left px-2.5 py-2 rounded-md transition-colors ${
        session.id === selectedId ? "bg-surface-active" : "hover:bg-surface-hover"
      }`}
    >
      <div className="text-[12px] text-text-base truncate">{session.title ?? "New session"}</div>
      <div className="text-[11px] text-text-muted truncate">
        {session.running && <span className="text-success mr-1">●</span>}
        {agentLabel(session.agent)} · {projectName(session.project)}
        {!session.running && ` · ${whenLabel(session.updatedAt)}`}
      </div>
    </button>
  );

  return (
    <div className="w-[220px] shrink-0 border-r border-border-strong/40 bg-bg-sidebar flex flex-col">
      <div className="p-2.5">
        <button
          onClick={onNew}
          className={`w-full flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-md text-[12px] border border-border-strong/40 transition-colors ${
            selectedId === null ? "bg-surface-active text-text-base" : "bg-bg-input text-text-base hover:bg-surface-hover"
          }`}
        >
          <Plus size={12} />
          New session
        </button>
      </div>
      <div className="flex-1 overflow-y-auto px-2.5 pb-2.5 space-y-1 custom-scrollbar">
        {running.length > 0 && <p className="px-1 pt-2 pb-1 text-[11px] text-text-muted">Running</p>}
        {running.map(row)}
        {earlier.length > 0 && <p className="px-1 pt-2 pb-1 text-[11px] text-text-muted">Earlier</p>}
        {earlier.map(row)}
      </div>
    </div>
  );
}
