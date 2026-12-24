import { uiText } from "../../../lib/i18n";
import { useEffect, useState } from "react";
import { AlertTriangle, Check, ChevronDown, ChevronRight, Circle, Loader2, Minus, X } from "lucide-react";
import {
  canCancel,
  countOf,
  formatSeconds,
  formatStepTime,
  START_STEPS,
  startHeadline,
  type StartProgress,
  type StartStep,
} from "./startProgress";

/** How often running times move on. */
const TICK_MS = 100;

/**
 * The start-up steps of a new session, under the message box while it
 * starts: a header that names the running step and the total time, then
 * one row per step with its state and time. A failed step shows its error.
 * `onRetry` starts again with the kept worktree, offered once the start
 * failed or was cancelled, and turned off while `retryBlocked` names why
 * it cannot start, such as an empty message box. The reason is its tooltip. `onCancel` is offered until "Start
 * agent" begins. Details lists the folder, branch and warnings. `folder`
 * is the project folder when the session runs there, or null when it runs
 * in a worktree not checked out yet.
 */
export default function StartSteps({
  progress,
  folder,
  onRetry,
  retryBlocked,
  onCancel,
}: {
  progress: StartProgress;
  folder: string | null;
  onRetry: () => void;
  retryBlocked: string | null;
  onCancel: () => void;
}) {
  const [detailsOpen, setDetailsOpen] = useState(false);
  const now = useNow(progress.outcome === "running");
  const headline = startHeadline(progress);
  const total = (progress.endedAt ?? now) - progress.startedAt;
  const stopped = progress.outcome === "failed" || progress.outcome === "cancelled";
  const warnings = progress.steps.flatMap((s) => s.warnings.map((w) => ({ step: s.id, text: w })));

  return (
    <section aria-label={uiText("Start-up steps")} className="px-1">
      <div className="flex items-baseline justify-between gap-3 px-1 pb-2 border-b border-border-strong/60">
        <p role="status" className="text-[12px] text-text-muted">
          {headline.text}
          {headline.current && <span className="ml-1 font-medium text-text-base">{headline.current}</span>}
        </p>
        <span className="text-[11px] text-text-muted opacity-70 tabular-nums">{formatSeconds(total)}</span>
      </div>
      <ol className="pt-1">
        {progress.steps.map((step) => (
          <StepRow key={step.id} step={step} now={now} />
        ))}
      </ol>
      <div className="flex items-center gap-4 pl-[32px] pt-2 text-[12px] text-text-muted">
        {stopped && (
          <button
            type="button"
            onClick={onRetry}
            disabled={retryBlocked !== null}
            title={retryBlocked ?? undefined}
            className="text-brand hover:underline disabled:opacity-40 disabled:no-underline"
          >
            {progress.outcome === "failed" ? uiText("Try again") : uiText("Start again")}
          </button>
        )}
        <button
          type="button"
          aria-expanded={detailsOpen}
          onClick={() => setDetailsOpen((open) => !open)}
          className="flex items-center gap-0.5 hover:text-text-base"
        >
          {detailsOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
          {uiText("Details")}
        </button>
        {canCancel(progress) && (
          <button type="button" onClick={onCancel} className="flex items-center gap-0.5 hover:text-text-base">
            <X size={12} />
            {uiText("Cancel")}
          </button>
        )}
      </div>
      {detailsOpen && (
        <div className="mt-1 ml-[32px] rounded-md bg-bg-input px-3 py-2.5 text-[11px] leading-relaxed text-text-muted space-y-0.5">
          {progress.worktree ? (
            <>
              <p>
                {uiText("Worktree:")} <code className="font-mono text-text-base break-all">{progress.worktree.folder}</code>
              </p>
              <p>
                {uiText("Branch:")} <code className="font-mono text-text-base">{progress.worktree.branch}</code>
              </p>
            </>
          ) : (
            <p>
              {folder === null ? uiText("No worktree yet.") : uiText("Folder: ")}
              {folder !== null && <code className="font-mono text-text-base break-all">{folder}</code>}
            </p>
          )}
          {warnings.map((w, i) => (
            <p key={i} className="text-warning">
              {START_STEPS.find((s) => s.id === w.step)?.label}: {w.text}
            </p>
          ))}
        </div>
      )}
    </section>
  );
}

/** `Date.now()`, moved on every {@link TICK_MS} while `ticking`. */
function useNow(ticking: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    setNow(Date.now());
    if (!ticking) return;
    const timer = window.setInterval(() => setNow(Date.now()), TICK_MS);
    return () => window.clearInterval(timer);
  }, [ticking]);
  return now;
}

const ROW_CLASS: Record<StartStep["state"], string> = {
  pending: "text-text-muted opacity-40",
  running: "text-text-base font-medium",
  done: "text-text-muted",
  skipped: "text-text-muted opacity-60",
  failed: "text-danger",
  waiting: "text-warning",
};

function StepRow({ step, now }: { step: StartStep; now: number }) {
  const label = START_STEPS.find((s) => s.id === step.id)?.label ?? step.id;
  const warned = step.state === "done" && step.warnings.length > 0;
  return (
    <li data-step={step.id} data-state={step.state}>
      <div className="grid grid-cols-[16px_1fr_auto] items-center gap-2.5 px-1.5 py-[5px] text-[12px]">
        <span className={`flex h-[16px] w-[16px] items-center justify-center ${ROW_CLASS[step.state]}`}>
          <StepIcon state={step.state} />
        </span>
        <span className={ROW_CLASS[step.state]}>{label}</span>
        <span className={`text-[11px] tabular-nums ${resultClass(step, warned)}`}>{resultText(step, now)}</span>
      </div>
      {step.state === "failed" && step.error && (
        <p className="mb-1.5 ml-[32px] mr-1.5 mt-0.5 rounded-r-md border-l-2 border-danger bg-danger/5 px-2.5 py-2 text-[12px] text-text-muted break-words">
          {step.error}
        </p>
      )}
    </li>
  );
}

function StepIcon({ state }: { state: StartStep["state"] }) {
  switch (state) {
    case "pending":
      return <Circle size={11} />;
    case "running":
      return <Loader2 size={12} className="animate-spin text-brand" />;
    case "done":
      return <Check size={12} />;
    case "skipped":
      return <Minus size={12} />;
    case "failed":
      return <X size={12} />;
    case "waiting":
      return <AlertTriangle size={11} />;
  }
}

/** The words or time at the end of a step's row. */
function resultText(step: StartStep, now: number): string {
  switch (step.state) {
    case "pending":
      return "";
    case "running":
      return formatSeconds(now - (step.startedAt ?? now));
    case "failed":
      return "failed";
    case "waiting":
    case "skipped":
      return step.note ?? "";
    case "done":
      if (step.warnings.length > 0) return countOf(step.warnings.length, "warning", "warnings");
      if (step.note !== null) return step.note;
      return step.startedAt !== null && step.endedAt !== null ? formatStepTime(step.endedAt - step.startedAt) : "";
  }
}

function resultClass(step: StartStep, warned: boolean): string {
  if (warned || step.state === "waiting") return "text-warning";
  if (step.state === "failed") return "text-danger";
  if (step.state === "running") return "text-brand";
  return "text-text-muted opacity-80";
}
