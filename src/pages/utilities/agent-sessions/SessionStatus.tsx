import { attentionLabel, whenLabel, type SessionSummary } from "../../../lib/agentSessions";

/**
 * The second line of a session row: a dot for what the session is doing,
 * what it needs from the user, then `children` (the agent and project),
 * then how long ago it last changed.
 *
 * - Needs you: an amber dot and "Question" or "Approval needed".
 * - Working: a pulsing green dot.
 * - Waiting: a green dot and when the last turn ended.
 * - Not running: when it was last used.
 */
export default function SessionStatus({ session, children }: { session: SessionSummary; children: React.ReactNode }) {
  const attention = session.running ? attentionLabel(session.activity) : null;
  const when = !session.running
    ? whenLabel(session.updatedAt)
    : session.activity === "waiting" && session.activitySince
      ? whenLabel(session.activitySince)
      : null;
  return (
    <div className="text-[11px] text-text-muted truncate">
      {session.running && <Dot session={session} />}
      {attention && <span className="font-medium text-warning">{attention} · </span>}
      {children}
      {when && ` · ${when}`}
    </div>
  );
}

function Dot({ session }: { session: SessionSummary }) {
  if (attentionLabel(session.activity)) {
    return (
      <span className="text-warning mr-1" aria-hidden="true">
        ●
      </span>
    );
  }
  if (session.activity === "working") {
    return (
      <span className="text-success mr-1 animate-pulse" aria-hidden="true">
        ●
      </span>
    );
  }
  return (
    <span className="text-success mr-1" aria-hidden="true">
      ●
    </span>
  );
}
