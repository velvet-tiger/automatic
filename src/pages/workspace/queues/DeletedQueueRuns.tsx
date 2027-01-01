import { useId } from "react";
import type { QueueRequest } from "../../../lib/queues";
import { UI2_BOX, UI2_HEADING, UI2_QUIET } from "../../../lib/ui2Classes";
import { RunningRow } from "./RequestRow";

/**
 * The runs whose queue was deleted while they had a turn. They hold their
 * slots until they end, so a heavy one can keep other queues waiting. Free
 * slot releases one. `now` is in milliseconds since the epoch.
 */
export default function DeletedQueueRuns({ runs, now, busy, onOpenSession, onFreeSlot }: {
  runs: readonly QueueRequest[];
  now: number;
  busy: boolean;
  onOpenSession: (sessionId: string) => void;
  onFreeSlot: (request: QueueRequest) => void;
}) {
  const headingId = useId();
  return (
    <section aria-labelledby={headingId}>
      <div className="mb-2">
        <h2 id={headingId} className={`text-[13px] font-semibold text-text-base ${UI2_HEADING}`}>
          Runs from deleted queues
        </h2>
        <p className={`text-[12px] text-text-muted ${UI2_QUIET}`}>
          Each keeps its slot until it ends. Heavy runs still count towards the limit for this computer.
        </p>
      </div>
      <div className={`overflow-hidden rounded-lg border border-border-strong/40 bg-bg-input ${UI2_BOX}`}>
        <ul aria-labelledby={headingId} className="divide-y divide-border-strong/40 ui2:divide-line">
          {runs.map((request) => (
            <RunningRow
              key={request.sessionId}
              request={request}
              now={now}
              busy={busy}
              onOpen={() => onOpenSession(request.sessionId)}
              onFreeSlot={() => onFreeSlot(request)}
            />
          ))}
        </ul>
      </div>
    </section>
  );
}
