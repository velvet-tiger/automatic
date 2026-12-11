import { attentionLabel, sessionState, whenLabel, type SessionSummary } from "../../../lib/agentSessions";
import SessionDot from "./SessionDot";

/**
 * The second line of a session row: a dot for what the session is doing,
 * what it needs from the user, then `children` (the agent and project),
 * then how long ago it last changed.
 *
 * - On hold: an On hold dot and the words "On hold". The user set this, so
 *   it replaces what the session is doing.
 * - Needs you: an amber dot and "Question" or "Approval needed".
 * - Working: a pulsing blue dot.
 * - Waiting: a green dot and when the last turn ended.
 * - Not running: when it was last used.
 */
export default function SessionStatus({ session, children }: { session: SessionSummary; children: React.ReactNode }) {
  const held = session.onHold === true;
  const attention = session.running && !held ? attentionLabel(session.activity) : null;
  const state = held ? "onHold" : sessionState(session);
  const when = !session.running
    ? whenLabel(session.updatedAt)
    : session.activity === "waiting" && session.activitySince
      ? whenLabel(session.activitySince)
      : null;
  return (
    <div className="text-[11px] text-text-muted truncate">
      {state !== null && (
        <span className="mr-1">
          <SessionDot state={state} />
        </span>
      )}
      {held && <span className="font-medium text-on-hold">On hold · </span>}
      {attention && <span className="font-medium text-warning">{attention} · </span>}
      {children}
      {when && ` · ${when}`}
    </div>
  );
}
