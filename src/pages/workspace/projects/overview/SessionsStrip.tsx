import {
  attentionLabel,
  backgroundTasksLabel,
  sessionState,
  whenLabel,
  type SessionSummary,
} from "../../../../lib/agentSessions";
import { stripSessions } from "../../../../lib/workspaceSessions";
import SessionDot from "../../../utilities/agent-sessions/SessionDot";

/**
 * The "Needs you / Running" strip on the Workspace front page. It lists
 * the running sessions of every project: the ones that need the user
 * first, then the others. Held and ended sessions are left out.
 *
 * A "Show all" link opens the All sessions view, which lists every saved
 * session. It shows whenever any session is saved, so ended, held and
 * archived sessions, and sessions of removed projects, stay reachable. With
 * no running session the strip is only that link. With no saved session
 * the strip does not show.
 *
 * `projectName` names a session's project. Selecting a row calls
 * `onOpen` with the session.
 */
export default function SessionsStrip({ sessions, projectName, onOpen, onShowAll }: {
  sessions: readonly SessionSummary[];
  projectName: (project: string) => string;
  onOpen: (session: SessionSummary) => void;
  onShowAll: () => void;
}) {
  if (sessions.length === 0) return null;
  const listed = stripSessions(sessions);
  const needsYou = listed.filter((s) => sessionState(s) === "needsYou").length;
  const running = listed.length - needsYou;

  return (
    <section
      aria-label="Sessions that need you or are running"
      className="overflow-hidden rounded-lg border border-border-strong/40 bg-bg-input"
    >
      <div
        className={`flex items-center gap-3 px-3 py-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted ${
          listed.length > 0 ? "border-b border-border-strong/40" : ""
        }`}
      >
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
        {listed.length === 0 && (
          <span className="normal-case tracking-normal font-normal">No sessions need you or are running</span>
        )}
        <button
          type="button"
          onClick={onShowAll}
          className="ml-auto normal-case tracking-normal font-medium text-brand hover:text-brand-hover transition-colors"
        >
          Show all {sessions.length} {sessions.length === 1 ? "session" : "sessions"}
        </button>
      </div>
      {listed.length > 0 && (
        <ul>
          {listed.map((session) => {
            const state = sessionState(session);
            const attention = attentionLabel(session.activity);
            const background = backgroundTasksLabel(session);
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
                    {background && <span className="text-[11px] text-text-muted"> · {background}</span>}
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
      )}
    </section>
  );
}
