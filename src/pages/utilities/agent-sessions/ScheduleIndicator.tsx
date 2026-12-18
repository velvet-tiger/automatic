import { Clock } from "lucide-react";
import { scheduleLabel } from "../../../lib/orchestrators";

/**
 * A clock that marks an orchestrator wakes on a schedule. Its label and
 * tooltip say how often it wakes. An orchestrator without a schedule gets
 * no mark. `minutes` is its schedule, or null; `paused` is its state.
 */
export default function ScheduleIndicator({ minutes, paused, size = 11 }: { minutes: number | null; paused: boolean; size?: number }) {
  if (minutes === null) return null;
  const label = scheduleLabel(minutes, paused);
  return (
    <span role="img" aria-label={label} title={label} className="shrink-0 inline-flex text-text-muted">
      <Clock size={size} aria-hidden="true" />
    </span>
  );
}
