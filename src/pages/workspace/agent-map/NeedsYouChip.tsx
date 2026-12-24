import { uiText } from "../../../lib/i18n";
/**
 * The amber chip that counts what is waiting on the user. Each press
 * selects the next item on the map. Shows nothing when the count is 0.
 * `motion` false stops the dot's pulse.
 */
export default function NeedsYouChip({ count, motion, onStep }: { count: number; motion: boolean; onStep: () => void }) {
  if (count === 0) return null;
  return (
    <button
      type="button"
      onClick={onStep}
      title={uiText("Show the next item waiting on you")}
      className="inline-flex items-center gap-1.5 rounded-full border border-warning/55 bg-warning/10 px-2.5 py-1 text-[12px] font-semibold text-warning hover:bg-warning/20 focus:outline-hidden focus-visible:ring-2 focus-visible:ring-warning/50"
    >
      <span className={`h-[7px] w-[7px] rounded-full bg-warning ${motion ? "animate-pulse" : ""}`} aria-hidden="true" />
      {count} {uiText("waiting on you")}
    </button>
  );
}
