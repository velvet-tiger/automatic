import { uiText } from "../../../../lib/i18n";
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
 * the running sessions in `sessions`: the ones that need the user first,
 * then the others. Held and ended sessions are left out. The caller limits
 * `sessions` to the page's scope: every project, a group, or Other Projects.
 *
 * A "Show all" link opens the Sessions view of that scope. It shows
 * whenever `sessions` holds any session, so ended, held and archived
 * sessions stay reachable. With no running session the strip is only that
 * link. With no session and no `error` the strip does not show.
 *
 * `error` says why the scope's sessions could not be read. `projectName`
 * names a session's project. Selecting a row calls `onOpen` with the
 * session.
 */
export default function SessionsStrip({ sessions, error = null, projectName, onOpen, onShowAll }: {
  sessions: readonly SessionSummary[];
  error?: string | null;
  projectName: (project: string) => string;
  onOpen: (session: SessionSummary) => void;
  onShowAll: () => void;
}) {
  if (sessions.length === 0 && error === null) return null;
  const listed = stripSessions(sessions);
  const needsYou = listed.filter((s) => sessionState(s) === "needsYou").length;
  const running = listed.length - needsYou;

  return (
    <section
      aria-label={uiText("Sessions that need you or are running")}
      className="overflow-hidden rounded-lg border border-border-strong/40 bg-bg-input"
    >
      <div
        className={`flex items-center gap-3 px-3 py-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted ${
          listed.length > 0 ? "border-b border-border-strong/40" : ""
        }`}
      >
        {needsYou > 0 && (
          <span className="flex items-center gap-1.5 text-warning">
            <SessionDot state="needsYou" /> {uiText("Needs you ·")} {needsYou}
          </span>
        )}
        {running > 0 && (
          <span className="flex items-center gap-1.5">
            <SessionDot state="working" /> {uiText("Running ·")} {running}
          </span>
        )}
        {listed.length === 0 && error === null && (
          <span className="normal-case tracking-normal font-normal">{uiText("No sessions need you or are running")}</span>
        )}
        {error !== null && (
          <span role="alert" className="min-w-0 truncate normal-case tracking-normal font-normal text-warning" title={error}>
            {error}
          </span>
        )}
        {sessions.length > 0 && (
          <button
            type="button"
            onClick={onShowAll}
            className="ml-auto normal-case tracking-normal font-medium text-brand hover:text-brand-hover transition-colors"
          >
            {uiText("Show all")} {sessions.length} {sessions.length === 1 ? uiText("session") : uiText("sessions")}
          </button>
        )}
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
                    {session.title ?? uiText("New session")}
                    {attention && <span className="text-[11px] font-medium text-warning"> · {attention}</span>}
                    {background && <span className="text-[11px] text-text-muted"> · {background}</span>}
                  </span>
                  <span className="min-w-0 truncate text-[12px] text-text-muted">{projectName(session.project)}</span>
                  <span className="text-right text-[11px] text-text-muted">
                    {state === "working" || session.activitySince === null ? uiText("Running") : whenLabel(session.activitySince)}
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
