import { useCallback, useEffect, useState } from "react";
import { CircleAlert, Gauge, RefreshCw } from "lucide-react";
import { AgentIcon } from "../../components/AgentIcon";
import { recheckForNewSessions, useAgentCommands } from "../../components/terminal/AgentCommands";
import {
  limitBarClass,
  paceGapLabel,
  paceLabel,
  paceReading,
  resetLabel,
  severityTextClass,
  type AgentAction,
  type AgentChoice,
  type UsageLimit,
} from "../../lib/agentSessions";
import { accountLine, fixAction, hasReset, noLimitsReason, planKey, problemOf } from "../../lib/planUsage";
import { UI2_BUTTON, UI2_PAGE_INTRO, UI2_ROW_BUTTON, UI2_TITLE_ICON, UI2_TOOL_PAGE, UI2_TOOL_SCROLL, UI2_TOOL_TITLE } from "../../lib/ui2Classes";
import { usePlanUsage, type PlanState } from "./usePlanUsage";

/** How often pace and reset times follow the clock. */
const CLOCK_TICK_MS = 60_000;

const BUTTON =
  "inline-flex items-center gap-1.5 rounded-md border border-border-strong/40 bg-bg-input text-[12px] text-text-base transition-colors hover:bg-surface-hover disabled:cursor-default disabled:opacity-50";

/** A limit's row: its name, bar and percent, then its pace and reset time, on a second line in a narrow page. */
const LIMIT_ROW =
  "grid grid-cols-[120px_minmax(0,1fr)_72px] items-center gap-x-3.5 gap-y-0.5 text-[12px] @2xl:grid-cols-[120px_minmax(0,1fr)_72px_96px_150px]";

/**
 * Tools > Usage: how much of each installed coding agent plan is used, with
 * the pace and reset time of every limit. Each plan's CLI is asked directly,
 * with no session, so it uses no quota. `onOpenAgentSettings` opens
 * Settings > Coding agents. Leave it out while that page is hidden.
 */
export default function Usage({ onOpenAgentSettings }: { onOpenAgentSettings?: () => void }) {
  const { plans, someOff, listError, busy, refresh, reload, retry } = usePlanUsage();
  const onCommandEnded = useCallback(() => {
    reload();
    recheckForNewSessions();
  }, [reload]);
  const { running, run } = useAgentCommands(onCommandEnded);
  const [runError, setRunError] = useState<string | null>(null);
  const now = useClock();

  const runAction = async (action: AgentAction, choice: AgentChoice) => {
    setRunError(null);
    const problem = await run(action.command, choice);
    if (problem !== null) setRunError(`Could not run "${action.label}": ${problem}`);
  };

  // An agent that is not installed is left out once that is known.
  const installed = (plans ?? []).filter((p) => p.setup?.state !== "notInstalled");
  const shown = installed.filter((p) => p.setup !== null || problemOf(p) !== null);
  const showsPace = shown.some((p) => noLimitsReason(p) === null && p.reading?.usage.limits.some((l) => paceOf(l, now) !== null));

  return (
    <div className={`flex-1 h-full overflow-y-auto p-8 custom-scrollbar bg-bg-base ${UI2_TOOL_SCROLL}`}>
      <div className={`@container max-w-4xl mx-auto ${UI2_TOOL_PAGE}`}>
        <div className="flex items-start gap-4 mb-6">
          <div className={`p-3 rounded-xl bg-icon-agent/10 border border-icon-agent/20 shrink-0 ${UI2_TITLE_ICON}`}>
            <Gauge size={20} className="text-icon-agent" />
          </div>
          <div className="min-w-0 flex-1">
            <h1 className={`text-2xl font-semibold text-text-base mb-2 ${UI2_TOOL_TITLE}`}>Usage</h1>
            <p className={`text-[13px] text-text-muted ${UI2_PAGE_INTRO}`}>How much of each coding agent plan you have used.</p>
          </div>
          <div className="flex shrink-0 items-center gap-2.5 text-[12px] text-text-subtle">
            <span role="status">{busy ? checkingText(installed) : checkedText(shown, now)}</span>
            <button type="button" onClick={refresh} disabled={busy} className={`${BUTTON} h-7 px-2.5 ${UI2_BUTTON}`}>
              <RefreshCw size={12} aria-hidden="true" className={busy ? "animate-spin motion-reduce:animate-none" : ""} />
              Refresh
            </button>
          </div>
        </div>

        {listError && <Problem text={`Could not read the settings: ${sentence(listError)}`} />}
        {runError && <Problem text={sentence(runError)} />}

        {shown.length > 0 ? (
          <ul
            aria-label="Plans"
            className="space-y-3 ui2:space-y-0 ui2:overflow-hidden ui2:rounded-[10px] ui2:border ui2:border-line"
          >
            {shown.map((plan) => (
              <PlanRow
                key={planKey(plan.choice)}
                plan={plan}
                now={now}
                running={running}
                onAction={(a) => void runAction(a, plan.choice)}
                onRetry={() => retry(plan.choice)}
              />
            ))}
          </ul>
        ) : busy ? (
          <p className="text-[13px] text-text-muted">Checking the coding agents…</p>
        ) : (
          !listError && <NoAgents someOff={someOff} onOpenAgentSettings={onOpenAgentSettings} />
        )}
        {showsPace && (
          <p className="mt-3 flex items-center gap-2 text-[12px] text-text-subtle">
            <span aria-hidden="true" className="h-3 w-0.5 shrink-0 bg-text-base" />
            The line on each bar shows where an even rate of use would be now.
          </p>
        )}
      </div>
    </div>
  );
}

/** The current time, kept up to date each minute. */
function useClock(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), CLOCK_TICK_MS);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

/** `text` ending in one full stop. */
function sentence(text: string): string {
  return `${text.trim().replace(/\.$/, "")}.`;
}

/** The time of `at`, in milliseconds, with its day when that is not today. */
function clockLabel(at: number, now: Date): string {
  const when = new Date(at);
  if (when.toDateString() !== now.toDateString()) return resetLabel(at / 1000, now);
  return when.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

function checkingText(plans: PlanState[]): string {
  const checking = plans.filter((p) => p.checking).length;
  return checking === 0 ? "Checking…" : `Checking ${checking} of ${plans.length} ${plans.length === 1 ? "plan" : "plans"}`;
}

/** When the oldest reading shown was taken. A failed plan says its own time on its row. */
function checkedText(plans: PlanState[], now: Date): string {
  const times = plans.filter((p) => problemOf(p) === null).flatMap((p) => (p.reading ? [p.reading.at] : []));
  return times.length === 0 ? "" : `Checked ${clockLabel(Math.min(...times), now)}`;
}

/** Where `limit` stands against an even rate. Null when unknown, or when its window has ended. */
function paceOf(limit: UsageLimit, now: Date) {
  return hasReset(limit, now) ? null : paceReading(limit, now);
}

function Problem({ text }: { text: string }) {
  return (
    <p role="alert" className="mb-3 text-[13px] text-danger ui2:text-danger-text">
      {text}
    </p>
  );
}

function NoAgents({ someOff, onOpenAgentSettings }: { someOff: boolean; onOpenAgentSettings?: () => void }) {
  return (
    <div className="rounded-xl border border-border-strong/40 bg-bg-input px-5 py-11 text-center text-[13px] ui2:rounded-[10px] ui2:border-line ui2:bg-transparent">
      <p className="font-medium text-text-base">No coding agents found</p>
      <p className="mt-1 text-text-subtle">
        {onOpenAgentSettings
          ? "Install Claude Code or Codex, or set its location, to see its plan here."
          : "Install Claude Code or Codex to see its plan here."}
      </p>
      {someOff && (
        <p className="mt-1 text-text-subtle">
          {onOpenAgentSettings ? "Agents turned off in Settings > Coding agents are not listed." : "Agents that are turned off are not listed."}
        </p>
      )}
      {onOpenAgentSettings && (
        <button type="button" onClick={onOpenAgentSettings} className={`${BUTTON} mt-3.5 h-7 px-2.5 ${UI2_BUTTON}`}>
          Open Coding agents settings
        </button>
      )}
    </div>
  );
}

function PlanRow({
  plan,
  now,
  running,
  onAction,
  onRetry,
}: {
  plan: PlanState;
  now: Date;
  /** The commands that have not ended yet. */
  running: ReadonlySet<string>;
  onAction: (action: AgentAction) => void;
  onRetry: () => void;
}) {
  const { choice, setup, reading, checking } = plan;
  const name = choice.label;
  const action = setup !== null ? fixAction(setup) : null;
  const reason = noLimitsReason(plan);
  const problem = problemOf(plan);
  const retryable = problem !== null || setup?.state === "unknown";
  return (
    <li
      aria-label={name}
      className="rounded-xl border border-border-strong/40 bg-bg-input px-4 py-3.5 ui2:rounded-none ui2:border-0 ui2:border-t ui2:border-line ui2:bg-transparent ui2:first:border-t-0"
    >
      <div className="flex min-h-[26px] items-center gap-2.5">
        <AgentIcon agentId={choice.agent} size={16} />
        <span className="shrink-0 text-[13px] font-medium text-text-base">{name}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] text-text-subtle">{accountLine(plan)}</span>
        {checking ? (
          <span className="shrink-0 text-[12px] text-text-subtle">Checking…</span>
        ) : action !== null ? (
          <button
            type="button"
            onClick={() => onAction(action)}
            disabled={running.has(action.command)}
            aria-label={`${action.label}: ${name}`}
            className={`${BUTTON} h-[26px] shrink-0 px-2 ${UI2_ROW_BUTTON}`}
          >
            {action.label}
          </button>
        ) : (
          retryable && (
            <button
              type="button"
              onClick={onRetry}
              aria-label={`Try again: ${name}`}
              className={`${BUTTON} h-[26px] shrink-0 px-2 ${UI2_ROW_BUTTON}`}
            >
              Try again
            </button>
          )
        )}
      </div>
      <div className="mt-1 pl-[26px]">
        {problem !== null && (
          <p className="mb-1.5 flex items-start gap-1.5 text-[12px] text-warning-text">
            <CircleAlert size={13} aria-hidden="true" className="mt-0.5 shrink-0" />
            <span>
              Could not check this plan: {sentence(problem)}
              {reading !== null && ` These figures are from ${clockLabel(reading.at, now)}.`}
            </span>
          </p>
        )}
        {reason !== null ? (
          <p className="text-[12px] text-text-subtle">{reason}</p>
        ) : reading !== null ? (
          <ul className="space-y-2 py-1">
            {reading.usage.limits.map((limit) => (
              <LimitRow key={limit.label} limit={limit} now={now} />
            ))}
          </ul>
        ) : (
          checking && <LoadingBars />
        )}
      </div>
    </li>
  );
}

function LimitRow({ limit, now }: { limit: UsageLimit; now: Date }) {
  const ended = hasReset(limit, now);
  const pace = paceOf(limit, now);
  const used = Math.round(limit.percent);
  return (
    <li className={LIMIT_ROW}>
      <span className="break-words text-text-base">{limit.label}</span>
      <span
        role="meter"
        aria-label={limit.label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={used}
        title={pace !== null ? paceLabel(pace) : undefined}
        className="relative block h-1.5 rounded-sm bg-text-muted/25"
      >
        {/* The width and the line's place are live percents, so they cannot be fixed utility classes. */}
        <span className={`block h-full rounded-sm ${limitBarClass(limit, now)}`} style={{ width: `${limit.percent}%` }} />
        {pace !== null && (
          <span aria-hidden="true" className="absolute -inset-y-[3px] -ml-px w-0.5 bg-text-base" style={{ left: `${pace.evenPercent}%` }} />
        )}
      </span>
      <span className={`text-right tabular-nums ${severityTextClass(limit.severity) || "text-text-base"}`}>{used}% used</span>
      <span className="col-span-2 col-start-2 flex gap-3.5 text-text-subtle @2xl:contents">
        <span className="tabular-nums @2xl:col-start-4">{pace !== null && paceGapLabel(pace.gap)}</span>
        <span className="@2xl:col-start-5">
          {limit.resetsAt !== null && (ended ? "has reset since" : `resets ${resetLabel(limit.resetsAt, now)}`)}
        </span>
      </span>
    </li>
  );
}

/** Bars that hold a plan's place while its first reading is on the way. */
function LoadingBars() {
  return (
    <div aria-hidden="true" className="space-y-3.5 py-2.5">
      <div className="h-1.5 rounded-sm bg-text-muted/25 animate-pulse motion-reduce:animate-none" />
      <div className="h-1.5 rounded-sm bg-text-muted/25 animate-pulse motion-reduce:animate-none" />
    </div>
  );
}
