import { useId } from "react";
import { whenLabel } from "../../../lib/agentSessions";
import { queueFacts, type QueueRequest, type QueueView } from "../../../lib/queues";
import { UI2_BOX, UI2_HEADING, UI2_QUIET, UI2_ROW, UI2_ROW_BUTTON } from "../../../lib/ui2Classes";

/** What the user can do with a queue and its rows. */
export interface QueueActions {
  onOpenSession: (sessionId: string) => void;
  onFreeSlot: (request: QueueRequest) => void;
  onRemove: (request: QueueRequest) => void;
  onSetPaused: (paused: boolean) => void;
  onEdit: () => void;
  onDelete: () => void;
}

const SMALL_BUTTON = `shrink-0 rounded-md border border-border-strong/40 px-2 py-0.5 text-[12px] text-text-muted transition-colors hover:bg-surface-hover hover:text-text-base focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50 disabled:cursor-not-allowed disabled:opacity-40 ${UI2_ROW_BUTTON}`;

/**
 * One queue: its name, rules and actions, then the sessions that have a turn
 * and the ones that wait, in order. Each waiting row says why it waits.
 * `busy` turns the actions off while one runs. `now` is the time the rows
 * count from, in milliseconds since the epoch.
 */
export default function QueueSection({ queue, now, busy, actions }: {
  queue: QueueView;
  now: number;
  busy: boolean;
  actions: QueueActions;
}) {
  const headingId = useId();
  const { name, useFor, maxRunning } = queue.settings;
  const empty = queue.running.length + queue.waiting.length === 0;
  return (
    <section aria-labelledby={headingId}>
      <div className="mb-2 flex flex-wrap items-start gap-x-3 gap-y-1">
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 flex-wrap items-baseline gap-x-2">
            <h2 id={headingId} className={`min-w-0 break-words text-[13px] font-semibold text-text-base ${UI2_HEADING}`}>
              {name}
            </h2>
            <span className={`text-[12px] text-text-muted ${UI2_QUIET}`}>
              {queue.running.length} of {maxRunning} running
            </span>
            {queue.paused && <span className="text-[12px] font-medium text-warning ui2:text-warning-text">Paused</span>}
          </div>
          <p className={`break-words text-[12px] text-text-muted ${UI2_QUIET}`}>{queueFacts(queue)}</p>
          <p className={`whitespace-pre-line break-words text-[12px] text-text-muted ${UI2_QUIET}`}>{useFor}</p>
        </div>
        <div className="flex shrink-0 gap-1">
          <button
            type="button"
            disabled={busy}
            aria-label={`${queue.paused ? "Resume" : "Pause"} ${name}`}
            title={queue.paused ? "Let turns start again" : "Start no new turns. Turns that run go on."}
            onClick={() => actions.onSetPaused(!queue.paused)}
            className={SMALL_BUTTON}
          >
            {queue.paused ? "Resume" : "Pause"}
          </button>
          <button type="button" disabled={busy} aria-label={`Edit ${name}`} onClick={actions.onEdit} className={SMALL_BUTTON}>
            Edit
          </button>
          <button type="button" disabled={busy} aria-label={`Delete ${name}`} onClick={actions.onDelete} className={SMALL_BUTTON}>
            Delete
          </button>
        </div>
      </div>
      <div className={`overflow-hidden rounded-lg border border-border-strong/40 bg-bg-input ${UI2_BOX}`}>
        {empty ? (
          <p className={`px-3.5 py-2.5 text-[12px] text-text-muted ${UI2_QUIET}`}>Nothing running or waiting.</p>
        ) : (
          <ul aria-label={`Sessions in ${name}`} className="divide-y divide-border-strong/40 ui2:divide-line">
            {queue.running.map((request) => (
              <RequestRow
                key={request.sessionId}
                request={request}
                place="Running"
                when={`Started ${whenLabel(request.since, new Date(now))}`}
                onOpen={() => actions.onOpenSession(request.sessionId)}
                action={{
                  label: "Free slot",
                  title: "Let the next session start. This does not stop the command.",
                  onPress: () => actions.onFreeSlot(request),
                }}
                busy={busy}
              />
            ))}
            {queue.waiting.map((request, index) => (
              <RequestRow
                key={request.sessionId}
                request={request}
                place={String(index + 1)}
                when={`Asked ${whenLabel(request.since, new Date(now))}`}
                onOpen={() => actions.onOpenSession(request.sessionId)}
                action={{
                  label: "Remove",
                  title: "Take this session out of the queue",
                  onPress: () => actions.onRemove(request),
                }}
                busy={busy}
              />
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}

/** One session in a queue. `place` is Running, or its number among the waiting ones. */
function RequestRow({ request, place, when, action, busy, onOpen }: {
  request: QueueRequest;
  place: string;
  when: string;
  action: { label: string; title: string; onPress: () => void };
  busy: boolean;
  onOpen: () => void;
}) {
  return (
    <li data-queue-request={request.sessionId} className={`flex items-start gap-3 px-3.5 py-2.5 ${UI2_ROW}`}>
      <span
        className={`w-14 shrink-0 text-[12px] leading-5 tabular-nums ${
          place === "Running" ? "text-brand ui2:text-text-base" : "text-text-muted ui2:text-text-subtle"
        }`}
      >
        {place}
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 flex-wrap items-baseline gap-x-2">
          <button
            type="button"
            title="Open this session"
            onClick={onOpen}
            className="min-w-0 max-w-full truncate text-left text-[13px] font-medium text-text-base hover:underline focus:outline-hidden focus-visible:underline"
          >
            <bdi>{request.sessionTitle}</bdi>
          </button>
          <span className={`text-[12px] text-text-muted ${UI2_QUIET}`}>{request.projectName}</span>
        </div>
        <p className="break-words text-[12px] text-text-base">
          <bdi>{request.title}</bdi>
        </p>
        <code className="block break-words font-mono text-[11.5px] leading-5 text-text-muted [overflow-wrap:anywhere]">{request.commands}</code>
        {request.reason !== null && (
          <p
            data-queue-blocked={request.blocked}
            className={`break-words text-[12px] ${request.blocked ? "text-warning ui2:text-warning-text" : "text-text-muted ui2:text-text-subtle"}`}
          >
            {request.reason}
          </p>
        )}
      </div>
      <span className={`shrink-0 text-[12px] leading-5 tabular-nums text-text-muted ${UI2_QUIET}`}>{when}</span>
      <button
        type="button"
        disabled={busy}
        title={action.title}
        aria-label={`${action.label}: ${request.sessionTitle}`}
        onClick={action.onPress}
        className={SMALL_BUTTON}
      >
        {action.label}
      </button>
    </li>
  );
}
