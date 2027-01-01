import { TriangleAlert } from "lucide-react";
import { age, nextStep, type NextStep } from "./logic";
import { BUTTON } from "./parts";
import type { TaskError } from "./types";

/**
 * Why a read failed, with the button that helps. `keptFrom` is when the
 * content still on screen was read, or null when there is none. `what` names
 * that content.
 */
export function ReadNotice({
  error,
  keptFrom,
  what,
  otherAccount,
  busy,
  onStep,
}: {
  error: TaskError;
  keptFrom: string | null;
  what: "tasks" | "this task";
  otherAccount: boolean;
  busy: boolean;
  onStep: (step: NextStep) => void;
}) {
  const next = nextStep(error.kind, otherAccount);
  return (
    <div role="alert" className="flex items-center gap-3 border-b border-warning/40 bg-warning/10 px-4 py-2 text-[12px] text-text-base">
      <TriangleAlert size={14} className="shrink-0 text-warning" aria-hidden="true" />
      <p className="min-w-0 flex-1 break-words">
        {keptFrom !== null && `Showing ${what} from ${age(keptFrom)}. `}
        {error.message}
      </p>
      {next !== null && (
        <button type="button" className={`${BUTTON} shrink-0`} disabled={busy} onClick={() => onStep(next.step)}>
          {next.label}
        </button>
      )}
    </div>
  );
}
