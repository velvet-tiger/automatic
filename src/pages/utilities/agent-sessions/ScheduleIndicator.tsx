import { Clock } from "lucide-react";
import { scheduleLabel, type ScheduleFields } from "../../../lib/orchestrators";

/**
 * A clock that marks an orchestrator wakes on a schedule. Its label and
 * tooltip say how often it wakes. An orchestrator without a schedule gets
 * no mark. `schedule` holds its schedule fields; `paused` is its state.
 */
export default function ScheduleIndicator({ schedule, paused, size = 11 }: { schedule: ScheduleFields; paused: boolean; size?: number }) {
  const label = scheduleLabel(schedule, paused);
  if (label === null) return null;
  return (
    <span role="img" aria-label={label} title={label} className="shrink-0 inline-flex text-text-muted">
      <Clock size={size} aria-hidden="true" />
    </span>
  );
}
