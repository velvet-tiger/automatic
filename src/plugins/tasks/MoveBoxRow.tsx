import { boxLabel, offerLine, untickedWords } from "./moveWords";
import { SMALL_BUTTON } from "./parts";
import type { MoveBox } from "./useMoveOffer";

/**
 * The tick box beside a button that can change a task's status. Where the
 * project always does it, a sentence says so instead. Nothing shows when the
 * button changes no status.
 */
export function MoveBoxRow({ box, trigger, taskKey, disabled = false, className = "" }: {
  box: MoveBox;
  trigger: "start" | "merge";
  taskKey: string;
  disabled?: boolean;
  className?: string;
}) {
  const { offer, error, loading, ticked, setTicked, retry } = box;
  const look = `text-[11px] text-text-muted ${className}`;
  if (error !== null) {
    return (
      <div role="status" className={`flex flex-wrap items-center gap-x-2 gap-y-1 ${look}`}>
        <span className="min-w-0 break-words">Automatic cannot offer to move {taskKey} now. {error.message}</span>
        {error.kind !== "rate_limited" && (
          <button type="button" className={SMALL_BUTTON} aria-label={`Check ${taskKey} again`} disabled={loading || disabled} onClick={retry}>
            Try again
          </button>
        )}
      </div>
    );
  }
  if (offer === null) return null;
  if (!offer.show || offer.to === null) {
    const line = offerLine(offer, trigger, taskKey);
    return line === null ? null : <p className={`break-words ${look}`}>{line}.</p>;
  }
  const why = untickedWords(offer);
  return (
    <div className={`flex flex-wrap items-center gap-x-2 ${look}`}>
      <label className="flex min-w-0 items-center gap-1.5 text-text-base">
        <input type="checkbox" checked={ticked} disabled={disabled} onChange={(e) => setTicked(e.target.checked)} className="accent-brand" />
        <span className="min-w-0 break-words">{boxLabel(trigger, taskKey, offer.to.name)}</span>
      </label>
      {why !== null && <span className="min-w-0 break-words">{why}.</span>}
    </div>
  );
}
