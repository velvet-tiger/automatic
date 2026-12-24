import { uiText } from "../../../lib/i18n";
import { useEffect, useRef, useState } from "react";
import {
  contextPercent,
  contextSegments,
  deferredParts,
  formatTokens,
  limitApplies,
  limitBarClass,
  paceLabel,
  paceReading,
  resetLabel,
  severityBarClass,
  severityOf,
  severityTextClass,
  type ContextUsage,
  type UsageLimit,
  type SessionUsage,
  type UsageSeverity,
} from "../../../lib/agentSessions";

/**
 * The plan limits and context use of a running session, as small bars that
 * sit above the message box on the right. Clicking them opens the full
 * list above the bars, never over the message box: the plan, each limit
 * with its reset time, and the context tokens with what fills them.
 * A limit for one model shows only while that model is selected.
 * Shows nothing until the agent reports usage.
 */
export default function UsageBars({ usage, selectedModel }: { usage: SessionUsage | null; selectedModel: string | null }) {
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

  const limits = usage ? appliedLimits(usage, selectedModel) : [];
  if (!usage || (limits.length === 0 && !usage.context)) return null;
  const context = usage.context ? contextPercent(usage.context) : null;
  const now = new Date();

  return (
    <div ref={ref} className="relative flex justify-end mb-1.5">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-label={uiText("Plan limits and context use")}
        className="flex items-center gap-3 px-2 py-1 rounded-md text-[12px] text-text-muted hover:bg-surface-hover hover:text-text-base transition-colors"
      >
        {limits.map((limit) => (
          <Meter
            key={limit.label}
            label={limit.label}
            percent={limit.percent}
            severity={limit.severity}
            barClass={limitBarClass(limit, now)}
          />
        ))}
        {context !== null && (
          <Meter label={uiText("Context")} percent={context} severity={severityOf(context)} barClass={severityBarClass(severityOf(context))} />
        )}
      </button>
      {open && (
        <div
          role="dialog"
          aria-label={uiText("Plan limits and context use")}
          className="absolute right-0 bottom-full mb-1 z-50 w-[320px] rounded-md bg-bg-input border border-border-strong/40 shadow-lg p-3 text-[12px]"
        >
          <UsageDetails usage={usage} limits={limits} now={now} />
        </div>
      )}
    </div>
  );
}

/** The limits that apply while `selectedModel` is selected. */
export function appliedLimits(usage: SessionUsage, selectedModel: string | null): UsageLimit[] {
  return usage.limits.filter((limit) => limitApplies(limit, selectedModel));
}

/**
 * The full plan and context reading: the plan, each limit with its reset
 * time and pace, and the context tokens with what fills them. The usage
 * popover and the session's right sidebar both show it. `limits` are the
 * ones that apply to the selected model.
 */
export function UsageDetails({ usage, limits, now }: { usage: SessionUsage; limits: UsageLimit[]; now: Date }) {
  return (
    <>
      {usage.plan && <p className="text-text-base mb-2">{usage.plan} {uiText("plan")}</p>}
      <ul className="space-y-1.5">
        {limits.map((limit) => {
          const pace = paceReading(limit, now);
          return (
            <li key={limit.label}>
              <div className="flex items-baseline justify-between gap-3">
                <span className="text-text-base truncate">{limit.label}</span>
                <span className={`shrink-0 text-right ${severityTextClass(limit.severity) || "text-text-muted"}`}>
                  {Math.round(limit.percent)}{uiText("% used")}
                  {limit.resetsAt !== null ? uiText(" · resets {0}", resetLabel(limit.resetsAt)) : ""}
                </span>
              </div>
              {pace !== null && <p className="text-right text-text-muted">{paceLabel(pace)}</p>}
            </li>
          );
        })}
      </ul>
      {usage.context && (
        <div className={limits.length > 0 ? "mt-2 pt-2 border-t border-border-strong/40" : ""}>
          <div className="flex items-baseline justify-between gap-3">
            <span className="text-text-base">{uiText("Context")}</span>
            <span className="text-text-muted text-right">
              {usage.context.usedTokens.toLocaleString()} {uiText("of")} {usage.context.maxTokens.toLocaleString()} {uiText("tokens")}
            </span>
          </div>
          <ContextBreakdown context={usage.context} />
        </div>
      )}
    </>
  );
}

/** One label, bar and percent. The text takes the severity colour; the bar takes `barClass`. */
function Meter({
  label,
  percent,
  severity,
  barClass,
}: {
  label: string;
  percent: number;
  severity: UsageSeverity;
  barClass: string;
}) {
  return (
    <span className={`flex items-center gap-1.5 whitespace-nowrap ${severityTextClass(severity)}`}>
      {label}
      <span className="w-10 h-1.5 rounded-sm bg-text-muted/25 overflow-hidden">
        {/* Width is the live percent, so it cannot be a fixed utility class. */}
        <span className={`block h-full ${barClass}`} style={{ width: `${percent}%` }} />
      </span>
      {Math.round(percent)}%
    </span>
  );
}

/**
 * What fills the context: a stacked bar, a row per part with its tokens and
 * share of the window, the parts the agent can load but has not, and when
 * the agent compacts. Shows only what the agent reported.
 */
function ContextBreakdown({ context }: { context: ContextUsage }) {
  const segments = contextSegments(context);
  const deferred = deferredParts(context);
  if (segments.length === 0 && context.autoCompactAt === null) return null;
  return (
    <div className="mt-2 space-y-2">
      {segments.length > 0 && (
        <>
          <div className="flex h-1.5 rounded-sm overflow-hidden bg-text-muted/15" aria-hidden="true">
            {segments.map((segment, i) => (
              // Width is the live share, so it cannot be a fixed utility class.
              <span key={`${i}-${segment.label}`} className={`h-full ${segment.barClass}`} style={{ width: `${segment.percent}%` }} />
            ))}
          </div>
          <ul className="space-y-1">
            {segments.map((segment, i) => (
              <li key={`${i}-${segment.label}`} className="flex items-center justify-between gap-3">
                <span className="flex items-center gap-1.5 min-w-0 text-text-base">
                  <span className={`shrink-0 w-2 h-2 rounded-sm ${segment.barClass}`} aria-hidden="true" />
                  <span className="truncate">{segment.label}</span>
                </span>
                <span className="shrink-0 text-text-muted tabular-nums">
                  {formatTokens(segment.tokens)} · {percentLabel(segment.percent)}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
      {deferred.length > 0 && (
        <div>
          <p className="text-text-muted">{uiText("Not loaded")}</p>
          <ul className="mt-1 space-y-1">
            {deferred.map((part, i) => (
              <li key={`${i}-${part.label}`} className="flex items-center justify-between gap-3 text-text-muted">
                <span className="truncate">{part.label}</span>
                <span className="shrink-0 tabular-nums">{formatTokens(part.tokens)}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
      {context.autoCompactAt !== null && (
        <p className="text-text-muted">{uiText("Compacts automatically at")} {formatTokens(context.autoCompactAt)} {uiText("tokens")}</p>
      )}
    </div>
  );
}

/** A share of the window: "12.4%", or "<0.1%" for a part too small to round. */
function percentLabel(percent: number): string {
  if (percent > 0 && percent < 0.1) return "<0.1%";
  return `${percent.toFixed(1)}%`;
}
