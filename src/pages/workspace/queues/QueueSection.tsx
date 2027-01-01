import { useId } from "react";
import { whenLabel } from "../../../lib/agentSessions";
import { queueFacts, type QueueRequest, type QueueView } from "../../../lib/queues";
import { UI2_BOX, UI2_HEADING, UI2_QUIET } from "../../../lib/ui2Classes";
import { QUEUE_ROW_BUTTON } from "./queueClasses";
import { RequestRow, RunningRow } from "./RequestRow";

/** What the user can do with a queue and its rows. */
export interface QueueActions {
  onOpenSession: (sessionId: string) => void;
  onFreeSlot: (request: QueueRequest) => void;
  onRemove: (request: QueueRequest) => void;
  onSetPaused: (paused: boolean) => void;
  onEdit: () => void;
  onDelete: () => void;
}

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
            className={QUEUE_ROW_BUTTON}
          >
            {queue.paused ? "Resume" : "Pause"}
          </button>
          <button type="button" disabled={busy} aria-label={`Edit ${name}`} onClick={actions.onEdit} className={QUEUE_ROW_BUTTON}>
            Edit
          </button>
          <button type="button" disabled={busy} aria-label={`Delete ${name}`} onClick={actions.onDelete} className={QUEUE_ROW_BUTTON}>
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
              <RunningRow
                key={request.sessionId}
                request={request}
                now={now}
                busy={busy}
                onOpen={() => actions.onOpenSession(request.sessionId)}
                onFreeSlot={() => actions.onFreeSlot(request)}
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
