import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import {
  nextStepSummary,
  parseNextStep,
  type NextStep,
  type NextStepAction,
  type NextStepActions,
  type NextStepSummary,
} from "./nextStep";
import { useOptionalRail } from "./rail/RailContext";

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

/** What a button does, for its tooltip. */
function describe(action: NextStepAction): string {
  switch (action.kind) {
    case "send":
      return `Sends: ${action.message}`;
    case "archive":
      return "Archives this chat. Removes its worktree if it has no changes and the setting is on. You can unarchive it from the session list.";
  }
}

/** The bordered button every next-step action uses, quiet or not. */
const ACTION_BUTTON_CLASS =
  "shrink-0 px-2 py-0.5 rounded-md border border-border-strong/40 text-[11px] text-text-base hover:bg-surface-hover transition-colors";

/** The header. Its file count is a link that opens the Changes panel. */
function SummaryText({ summary, onOpenChanges }: { summary: NextStepSummary; onOpenChanges: () => void }) {
  if (summary.files === null) return <>{summary.text}</>;
  return (
    <>
      <button
        type="button"
        onClick={onOpenChanges}
        title="Open Changes"
        className="underline decoration-dotted underline-offset-[3px] hover:text-text-base transition-colors"
      >
        {summary.files}
      </button>
      {summary.text}
    </>
  );
}

/**
 * The Next Step bar, under the agent's last reply when a turn ends. One
 * line: what git says about the work, then a small button for each likely
 * next step. Every button is optional and nothing runs on its own. A quiet
 * state shows as muted text with the same buttons and no close button.
 * The file count opens the Changes panel: pinned in the sidebar when the
 * session has a rail, else the sidebar, which then shows Changes itself.
 */
export default function NextStepBar({
  step,
  actions,
  sessionFolder,
  onRun,
  onOpenSidebar,
  onClose,
}: {
  step: NextStep;
  actions: NextStepActions;
  sessionFolder: string;
  onRun: (action: NextStepAction) => void;
  /** Opens the session sidebar. */
  onOpenSidebar: () => void;
  onClose: () => void;
}) {
  const rail = useOptionalRail();
  const summary = nextStepSummary(step, sessionFolder);
  // Pinning opens the sidebar too.
  const openChanges = () => (rail ? rail.pin("changes") : onOpenSidebar());

  if (actions.quiet) {
    return (
      <p aria-label="Next step" className="flex flex-wrap items-center gap-1.5 text-[12px] text-text-muted">
        <span className="mr-1">
          <SummaryText summary={summary} onOpenChanges={openChanges} />
        </span>
        {actions.actions.map((action) => (
          <button
            key={action.id}
            type="button"
            onClick={() => onRun(action)}
            title={describe(action)}
            className={ACTION_BUTTON_CLASS}
          >
            {action.label}
          </button>
        ))}
      </p>
    );
  }

  return (
    <section aria-label="Next step" className="flex flex-wrap items-center gap-1.5 text-[12px] text-text-muted">
      <span className="truncate min-w-0 mr-1">
        <SummaryText summary={summary} onOpenChanges={openChanges} />
      </span>
      {actions.actions.map((action) => (
        <button
          key={action.id}
          type="button"
          onClick={() => onRun(action)}
          title={describe(action)}
          className={ACTION_BUTTON_CLASS}
        >
          {action.label}
        </button>
      ))}
      <button
        type="button"
        onClick={onClose}
        aria-label="Hide until the next reply"
        title="Hide until the next reply"
        className="shrink-0 flex items-center justify-center w-[20px] h-[20px] rounded-md hover:bg-surface-hover hover:text-text-base transition-colors"
      >
        <X size={11} />
      </button>
    </section>
  );
}
