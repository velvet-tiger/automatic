import { QUEUE_COUNT_MAX } from "../../../lib/queues";

/** The choices for a number of runs at once, 1 to {@link QUEUE_COUNT_MAX}. */
export const COUNT_OPTIONS: { value: string; label: string }[] = Array.from({ length: QUEUE_COUNT_MAX }, (_, i) => ({
  value: String(i + 1),
  label: String(i + 1),
}));
