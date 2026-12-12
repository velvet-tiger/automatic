import { attentionLabel, sessionState, whenLabel, type SessionSummary } from "../../../../lib/agentSessions";
import { stripSessions } from "../../../../lib/workspaceSessions";
import SessionDot from "../../../utilities/agent-sessions/SessionDot";

/**
 * The "Needs you / Running" strip on the Workspace front page. It lists
 * the running sessions of every project: the ones that need the user
 * first, then the others. Held and ended sessions are left out. With no
 * running session the strip does not show.
 *
 * `projectName` names a session's project. Selecting a row calls
 * `onOpen` with the session.
 */
export default function SessionsStrip({ sessions, projectName, onOpen }: {
  sessions: readonly SessionSummary[];
  projectName: (project: string) => string;
  onOpen: (session: SessionSummary) => void;
}) {
  const listed = stripSessions(sessions);
  if (listed.length === 0) return null;
  const needsYou = listed.filter((s) => sessionState(s) === "needsYou").length;
  const running = listed.length - needsYou;

  return (
    <section
      aria-label="Sessions that need you or are running"
      className="overflow-hidden rounded-lg border border-border-strong/40 bg-bg-input"
    >
      <div className="flex items-center gap-3 border-b border-border-strong/40 px-3 py-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
        {needsYou > 0 && (
          <span className="flex items-center gap-1.5 text-warning">
            <SessionDot state="needsYou" /> Needs you · {needsYou}
          </span>
        )}
        {running > 0 && (
          <span className="flex items-center gap-1.5">
            <SessionDot state="working" /> Running · {running}
          </span>
        )}
      </div>
      <ul>
        {listed.map((session) => {
          const state = sessionState(session);
          const attention = attentionLabel(session.activity);
          return (
            <li key={session.id} className="border-t border-border-strong/20 first:border-t-0">
              <button
                type="button"
                onClick={() => onOpen(session)}
                className="grid w-full grid-cols-[14px_minmax(0,1fr)_minmax(0,160px)_80px] items-center gap-2.5 px-3 py-2 text-left transition-colors hover:bg-bg-sidebar"
              >
                <span className="text-[11px] leading-none">{state !== null && <SessionDot state={state} />}</span>
                <span className="min-w-0 truncate text-[13px] text-text-base">
                  {session.title ?? "New session"}
                  {attention && <span className="text-[11px] font-medium text-warning"> · {attention}</span>}
                </span>
                <span className="min-w-0 truncate text-[12px] text-text-muted">{projectName(session.project)}</span>
                <span className="text-right text-[11px] text-text-muted">
                  {state === "working" || session.activitySince === null ? "Running" : whenLabel(session.activitySince)}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
