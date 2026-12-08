import { useEffect, useRef, useState } from "react";
import {
  contextPercent,
  resetLabel,
  severityBarClass,
  severityOf,
  severityTextClass,
  type SessionUsage,
  type UsageSeverity,
} from "../../../lib/agentSessions";

/**
 * The plan limits and context use of a running session, as small bars that
 * sit above the message box on the right. Clicking them opens the full
 * list above the bars, never over the message box: the plan, each limit
 * with its reset time, and the context tokens.
 * Shows nothing until the agent reports usage.
 */
export default function UsageBars({ usage }: { usage: SessionUsage | null }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onMouseDown = (e: MouseEvent) => {
      if (ref.current && e.target instanceof Node && !ref.current.contains(e.target)) setOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  if (!usage || (usage.limits.length === 0 && !usage.context)) return null;
  const context = usage.context ? contextPercent(usage.context) : null;

  return (
    <div ref={ref} className="relative flex justify-end mb-1.5">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-label="Plan limits and context use"
        className="flex items-center gap-3 px-2 py-1 rounded-md text-[12px] text-text-muted hover:bg-surface-hover hover:text-text-base transition-colors"
      >
        {usage.limits.map((limit) => (
          <Meter key={limit.label} label={limit.label} percent={limit.percent} severity={limit.severity} />
        ))}
        {context !== null && <Meter label="Context" percent={context} severity={severityOf(context)} />}
      </button>
      {open && (
        <div
          role="dialog"
          aria-label="Plan limits and context use"
          className="absolute right-0 bottom-full mb-1 z-50 w-[320px] rounded-md bg-bg-input border border-border-strong/40 shadow-lg p-3 text-[12px]"
        >
          {usage.plan && <p className="text-text-base mb-2">{usage.plan} plan</p>}
          <ul className="space-y-1.5">
            {usage.limits.map((limit) => (
              <li key={limit.label} className="flex items-baseline justify-between gap-3">
                <span className="text-text-base truncate">{limit.label}</span>
                <span className={`shrink-0 text-right ${severityTextClass(limit.severity) || "text-text-muted"}`}>
                  {Math.round(limit.percent)}% used
                  {limit.resetsAt !== null ? ` · resets ${resetLabel(limit.resetsAt)}` : ""}
                </span>
              </li>
            ))}
          </ul>
          {usage.context && (
            <div
              className={`flex items-baseline justify-between gap-3 ${usage.limits.length > 0 ? "mt-2 pt-2 border-t border-border-strong/40" : ""}`}
            >
              <span className="text-text-base">Context</span>
              <span className="text-text-muted text-right">
                {usage.context.usedTokens.toLocaleString()} of {usage.context.maxTokens.toLocaleString()} tokens
              </span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** One label, bar and percent. */
function Meter({ label, percent, severity }: { label: string; percent: number; severity: UsageSeverity }) {
  return (
    <span className={`flex items-center gap-1.5 whitespace-nowrap ${severityTextClass(severity)}`}>
      {label}
      <span className="w-10 h-1.5 rounded-sm bg-text-muted/25 overflow-hidden">
        {/* Width is the live percent, so it cannot be a fixed utility class. */}
        <span className={`block h-full ${severityBarClass(severity)}`} style={{ width: `${percent}%` }} />
      </span>
      {Math.round(percent)}%
    </span>
  );
}
