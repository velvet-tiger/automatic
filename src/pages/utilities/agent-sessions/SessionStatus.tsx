import { Children, Fragment, type ReactNode } from "react";
import {
  attentionLabel,
  backgroundTasksLabel,
  isPaused,
  pauseLabel,
  sessionDotState,
  waitingSince,
  waitLabel,
  whenLabel,
  type SessionSummary,
} from "../../../lib/agentSessions";
import { useUi2 } from "../../../lib/ui2";
import SessionDot from "./SessionDot";

/**
 * The second line of a session row: a dot for what the session is doing,
 * what it needs from the user, then `children` (the agent and project),
 * then how long ago it last changed.
 *
 * - On hold: an On hold dot. The user set this, so it replaces what the
 *   session is doing. The group heading already says On hold, so the words
 *   are for screen readers only, which cannot see the dot.
 * - Paused: a Paused dot. "Pausing" shows until the turn ends. After that
 *   the word is for screen readers only, as for On hold.
 * - Needs you: an amber dot and "Question" or "Approval needed".
 * - Working: a pulsing blue dot. Between turns with a background task still
 *   awaited, also "Waiting on background task" and when the last turn ended.
 * - Your turn: a green dot and when the last turn ended. With a server left
 *   running, also "1 background task running". When the agent gave a reason,
 *   or the orchestrator it asked can no longer reply, that comes last.
 * - Waiting on others: its own dot, "Waiting on" the orchestrator or the
 *   session's place in a queue, and when the session asked.
 * - Not running: when it was last used.
 *
 * UI 2.0 puts the time at the right edge, and joins `children` to the words
 * before it only when there are any, since a row can have nothing to add.
 * There, `dot={false}` leaves the dot to a caller that draws it beside the
 * title, and the line is not drawn at all when nothing is left to show on it,
 * unless `keepLine` holds its height so every row in a list is as tall.
 */
export default function SessionStatus({ session, dot = true, keepLine = false, children }: {
  session: SessionSummary;
  dot?: boolean;
  keepLine?: boolean;
  children: ReactNode;
}) {
  const ui2 = useUi2();
  const held = session.onHold === true;
  const paused = isPaused(session) ? pauseLabel(session) : null;
  const attention = session.running && !held ? attentionLabel(session.activity) : null;
  const background = held ? null : backgroundTasksLabel(session);
  // After the agent and project, so a long reason is cut and they are not.
  const wait = held || paused !== null ? null : waitLabel(session);
  const hasDetails = Children.toArray(children).length > 0;
  const state = sessionDotState(session);
  const since = waitingSince(session);
  const when = !session.running
    ? whenLabel(session.updatedAt)
    : since !== null
      ? whenLabel(since)
      : null;
  if (ui2) {
    const pausing = paused === "Pausing" ? paused : null;
    const words = [pausing, attention, background].filter((part) => part !== null);
    const showDot = dot && state !== null;
    if (!keepLine && !showDot && words.length === 0 && !hasDetails && wait === null && !when) {
      const setAside = held ? "On hold" : paused;
      return setAside !== null ? <span className="sr-only">{setAside}</span> : null;
    }
    return (
      <div className="mt-0.5 flex min-h-4 items-center gap-1.5 text-[11.5px] leading-4 text-text-subtle">
        {showDot && (
          <span className="flex shrink-0">
            <SessionDot state={state} />
          </span>
        )}
        <span className="min-w-0 truncate" title={wait ?? undefined}>
          {held && <span className="sr-only">On hold: </span>}
          {paused === "Paused" && <span className="sr-only">Paused: </span>}
          {words.map((word, i) => (
            <Fragment key={word}>
              {i > 0 && " · "}
              <span className={word === attention ? "font-medium text-warning-text" : undefined}>{word}</span>
            </Fragment>
          ))}
          {words.length > 0 && hasDetails && " · "}
          {children}
          {wait !== null && (words.length > 0 || hasDetails) && " · "}
          {wait !== null && <bdi data-session-wait>{wait}</bdi>}
        </span>
        {when && <span className="ml-auto shrink-0 tabular-nums">{when}</span>}
      </div>
    );
  }
  return (
    <div className="text-[11px] text-text-muted truncate" title={wait ?? undefined}>
      {state !== null && (
        <span className="mr-1">
          <SessionDot state={state} />
        </span>
      )}
      {held && <span className="sr-only">On hold: </span>}
      {paused === "Paused" && <span className="sr-only">Paused: </span>}
      {paused === "Pausing" && <span>Pausing · </span>}
      {attention && <span className="font-medium text-warning">{attention} · </span>}
      {background && <span>{background} · </span>}
      {children}
      {wait !== null && hasDetails && " · "}
      {wait !== null && <bdi data-session-wait>{wait}</bdi>}
      {when && ` · ${when}`}
    </div>
  );
}
