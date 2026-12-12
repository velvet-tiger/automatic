import type { ReactNode } from "react";
import { Bot, FoldVertical, Gauge } from "lucide-react";
import {
  DETAILS_SIDEBAR_DEFAULT_WIDTH,
  formatElapsed,
  SESSION_CONVERSATION_MIN,
  subagentElapsedMs,
  type SessionUsage,
  type SubagentEntry,
} from "../../../lib/agentSessions";
import { STATUS_DOT, useNow } from "./SubagentGroup";
import { appliedLimits, UsageDetails } from "./UsageBars";

/**
 * The right sidebar of an open session. It shows the full plan and context
 * reading that the usage popover above the message box also shows, so the
 * user can keep it in view. A limit for one model shows only while that
 * model is selected. An ended session has no usage: its numbers are out
 * of date. While the session runs, a button compacts the conversation. It
 * is disabled while a turn runs. The subagents still working follow, while there are any, and
 * then the panels pinned from the Context Rail, as `children`.
 */
export default function SessionSidebar({
  usage,
  selectedModel,
  running,
  onCompact,
  subagents = [],
  onShowSubagent,
  width = DETAILS_SIDEBAR_DEFAULT_WIDTH,
  children,
}: {
  usage: SessionUsage | null;
  selectedModel: string | null;
  running: boolean;
  /** Compact the conversation. Absent while it cannot be compacted, such
   * as during a turn: the button is then disabled. */
  onCompact?: () => void;
  /** The subagents still working. */
  subagents?: SubagentEntry[];
  /** Show a subagent in the transcript. Without it the rows are not buttons. */
  onShowSubagent?: (subagentId: string) => void;
  /** Width in px. The user sets it with the divider on the sidebar's left edge. */
  width?: number;
  children?: ReactNode;
}) {
  const limits = usage ? appliedLimits(usage, selectedModel) : [];
  const hasReading = usage !== null && (usage.plan !== null || limits.length > 0 || usage.context !== null);

  return (
    <aside
      aria-label="Session details"
      // The cap keeps the conversation readable when the window narrows
      // after the sidebar was widened.
      style={{ width, maxWidth: `calc(100% - ${SESSION_CONVERSATION_MIN}px)` }}
      className="shrink-0 border-l border-border-strong/40 bg-bg-input overflow-y-auto custom-scrollbar"
    >
      <section className="px-4 py-3 text-[12px]">
        <h2 className="flex items-center gap-1.5 mb-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
          <Gauge size={12} aria-hidden="true" />
          Usage
        </h2>
        {running && usage && hasReading ? (
          <UsageDetails usage={usage} limits={limits} now={new Date()} />
        ) : (
          <p className="text-text-muted">
            {running ? "The agent has not reported usage yet." : "Usage shows while the session runs."}
          </p>
        )}
        {running && (
          <button
            type="button"
            onClick={onCompact}
            disabled={!onCompact}
            title={
              onCompact
                ? "Replace the conversation so far with a summary, to free context"
                : "You can compact once the current turn ends"
            }
            className="mt-3 inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md border border-border-strong/40 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-50 disabled:cursor-not-allowed disabled:hover:bg-transparent"
          >
            <FoldVertical size={12} aria-hidden="true" />
            Compact now
          </button>
        )}
      </section>
      {subagents.length > 0 && <RunningSubagents subagents={subagents} onShow={onShowSubagent} />}
      {children}
    </aside>
  );
}

/** The subagents still working: task, type, what each does now, and for how long. */
function RunningSubagents({
  subagents,
  onShow,
}: {
  subagents: SubagentEntry[];
  onShow?: (subagentId: string) => void;
}) {
  const now = useNow(true);
  return (
    <section aria-label="Running subagents" className="px-2.5 py-3 text-[12px] border-t border-border-strong/30">
      <h2 className="flex items-center gap-1.5 px-1.5 mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
        <Bot size={12} aria-hidden="true" />
        Subagents
        <span className="ml-auto font-normal normal-case tracking-normal text-[11px] text-brand">
          {subagents.length} working
        </span>
      </h2>
      <ul className="space-y-0.5">
        {subagents.map((subagent) => {
          const elapsed = subagentElapsedMs(subagent, now);
          const body = (
            <>
              <span
                aria-hidden
                className={`mt-[5px] w-2 h-2 shrink-0 rounded-full ${STATUS_DOT[subagent.status]}`}
              />
              <span className="flex-1 min-w-0">
                <span className="flex items-baseline gap-1.5 min-w-0">
                  <span className="truncate font-medium text-text-base">{subagent.title}</span>
                  {subagent.agentType && <span className="shrink-0 text-text-muted">{subagent.agentType}</span>}
                </span>
                {subagent.activity && (
                  <span className="block truncate font-mono text-[11px] text-text-muted">{subagent.activity}</span>
                )}
              </span>
              <span className="shrink-0 tabular-nums text-text-muted">
                {elapsed === null ? "" : formatElapsed(elapsed)}
              </span>
            </>
          );
          const rowClass = "w-full flex items-start gap-2 px-1.5 py-1.5 rounded-md text-left";
          return (
            <li key={subagent.subagentId}>
              {onShow ? (
                <button
                  type="button"
                  onClick={() => onShow(subagent.subagentId)}
                  title="Show in the conversation"
                  className={`${rowClass} hover:bg-surface-hover`}
                >
                  {body}
                </button>
              ) : (
                <div className={rowClass}>{body}</div>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
