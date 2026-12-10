import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import {
  nextStepSummary,
  parseNextStep,
  type NextStep,
  type NextStepAction,
  type NextStepActions,
} from "./nextStep";

/**
 * The session's next step, read from git each time `enabled` turns on.
 * `null` while it loads, when it is off, and when the read fails. A failed
 * read is logged rather than shown, because the bar only saves clicks.
 */
export function useNextStep(sessionId: string, enabled: boolean): NextStep | null {
  const [step, setStep] = useState<NextStep | null>(null);
  useEffect(() => {
    setStep(null);
    if (!enabled) return;
    let current = true;
    invoke<unknown>("agent_session_next_step", { sessionId })
      .then((reply) => {
        if (current) setStep(parseNextStep(reply));
      })
      .catch((e: unknown) => console.warn("[agent-sessions] could not read the next step", e));
    return () => {
      current = false;
    };
  }, [sessionId, enabled]);
  return step;
}

/** What a button does, for the preview line. */
function describe(action: NextStepAction): string {
  switch (action.kind) {
    case "send":
      return action.message;
    case "rework":
      return "Puts the cursor in the message box. Type what to change.";
    case "archive":
      return "Archives this chat. You can unarchive it from the session list.";
    case "hide":
      return "Hides this bar until the agent's next reply.";
  }
}

/**
 * The Next Step bar, under the agent's last reply when a turn ends. Shows
 * what git says about the work and a button for each likely next step.
 * Return in an empty message box runs a primary button that sends a
 * message; the panel handles that. Archive never runs from Return, since
 * it ends the session.
 */
export default function NextStepBar({
  step,
  actions,
  sessionFolder,
  onRun,
  onClose,
}: {
  step: NextStep;
  actions: NextStepActions;
  sessionFolder: string;
  onRun: (action: NextStepAction) => void;
  onClose: () => void;
}) {
  const [preview, setPreview] = useState<NextStepAction | null>(null);
  const buttons = [actions.primary, ...actions.others];

  return (
    <section aria-label="Next step" className="rounded-lg border border-border-strong/40 bg-bg-input overflow-hidden">
      <div className="flex items-center gap-2 px-3 py-2 border-b border-border-strong/30 text-[12px] text-text-muted">
        <span className="text-[10px] uppercase tracking-wider shrink-0">Next step</span>
        <span className="truncate text-text-base">{nextStepSummary(step, sessionFolder)}</span>
        <button
          type="button"
          onClick={onClose}
          aria-label="Hide until the next reply"
          title="Hide until the next reply"
          className="ml-auto shrink-0 flex items-center justify-center w-[22px] h-[22px] rounded-md hover:bg-surface-hover hover:text-text-base transition-colors"
        >
          <X size={12} />
        </button>
      </div>
      <div className="flex flex-wrap items-center gap-1.5 px-3 py-2.5">
        {buttons.map((action) => {
          const primary = action === actions.primary;
          return (
            <button
              key={action.id}
              type="button"
              onClick={() => onRun(action)}
              onMouseEnter={() => setPreview(action)}
              onFocus={() => setPreview(action)}
              onMouseLeave={() => setPreview(null)}
              onBlur={() => setPreview(null)}
              className={`flex items-center gap-1.5 px-3 py-1 rounded-md text-[12px] transition-colors ${
                primary
                  ? "bg-brand hover:bg-brand-hover text-white"
                  : "border border-border-strong/40 text-text-base hover:bg-surface-hover"
              }`}
            >
              {action.label}
              {primary && action.kind === "send" && <span className="font-mono text-[10px] opacity-70">↵</span>}
            </button>
          );
        })}
      </div>
      <p className="px-3 pb-2.5 text-[11px] text-text-muted break-words min-h-[16px]" aria-live="polite">
        {preview ? describe(preview) : "Hover over a button to see what it does."}
      </p>
    </section>
  );
}
