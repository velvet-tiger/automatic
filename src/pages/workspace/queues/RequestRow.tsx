import { whenLabel } from "../../../lib/agentSessions";
import type { QueueRequest } from "../../../lib/queues";
import { UI2_QUIET, UI2_ROW } from "../../../lib/ui2Classes";
import { QUEUE_ROW_BUTTON } from "./queueClasses";

/** A session that has a turn, with Free slot. `now` is in milliseconds since the epoch. */
export function RunningRow({ request, now, busy, onOpen, onFreeSlot }: {
  request: QueueRequest;
  now: number;
  busy: boolean;
  onOpen: () => void;
  onFreeSlot: () => void;
}) {
  return (
    <RequestRow
      request={request}
      place="Running"
      when={`Started ${whenLabel(request.since, new Date(now))}`}
      onOpen={onOpen}
      action={{
        label: "Free slot",
        title: "Let the next session start. This does not stop the command.",
        onPress: onFreeSlot,
      }}
      busy={busy}
    />
  );
}

/** One session in a queue. `place` is Running, or its number among the waiting ones. */
export function RequestRow({ request, place, when, action, busy, onOpen }: {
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
        className={QUEUE_ROW_BUTTON}
      >
        {action.label}
      </button>
    </li>
  );
}
