import type { ReactNode } from "react";
import { Bot, FileDiff, Gauge } from "lucide-react";
import type { RailChipId } from "../../../lib/contextRail";
import { availableChips } from "./rail/chips";
import {
  DETAILS_SIDEBAR_DEFAULT_WIDTH,
  formatElapsed,
  formatSubagentUsage,
  formatTokenCount,
  SESSION_CONVERSATION_MIN,
  subagentCountLabel,
  subagentElapsedMs,
  subagentTotalTokens,
  type SessionRepository,
  type SessionUsage,
  type SubagentEntry,
  type UsageSupport,
  type AgentId,
} from "../../../lib/agentSessions";
import { useOptionalRail } from "./rail/RailContext";
import { UsageBody } from "./rail/UsagePanel";
import SessionChangesSection from "./changes/SessionChangesSection";
import { STATUS_DOT, STATUS_LABEL, useNow } from "./SubagentGroup";

/**
 * The right sidebar of an open session. It lists the session's subagents,
 * when it has any, and then the panels pinned from the Context
 * Rail, as `children`. Usage and Changes are rail panels too. When the rail
 * cannot show them (the project folder is not known, or the project cannot
 * be read), the sidebar shows them itself, so the reading, Compact and the
 * changes stay reachable.
 */
export default function SessionSidebar({
  usage,
  changes,
  subagents = [],
  onShowSubagent,
  width = DETAILS_SIDEBAR_DEFAULT_WIDTH,
  children,
}: {
  /** The session's usage, shown here only when the rail cannot show it. */
  usage: {
    usage: SessionUsage | null;
    selectedModel: string | null;
    running: boolean;
    /** Compact the conversation. Absent while it cannot be compacted. */
    onCompact?: () => void;
    /** What the agent reports about usage. Missing: it reports usage and compacts. */
    support?: UsageSupport;
  };
  /** The session's changes, shown here only when the rail cannot show them. Null for a session that has none to show, such as an orchestrator run. */
  changes: { sessionId: string; projectKey: string; agent?: AgentId; repositories?: readonly SessionRepository[]; turnActive: boolean } | null;
  /** The session's subagents: the running ones first, then the finished ones. */
  subagents?: SubagentEntry[];
  /** Show a subagent in the transcript. Without it the rows are not buttons. */
  onShowSubagent?: (subagentId: string) => void;
  /** Width in px. The user sets it with the divider on the sidebar's left edge. */
  width?: number;
  children?: ReactNode;
}) {
  const rail = useOptionalRail();
  // The sidebar shows Usage and Changes itself when the rail cannot: there is
  // no rail, or the project cannot be read and the panel is not pinned. A
  // pinned panel shows below instead, so it is never shown twice.
  const sidebarShows = (id: RailChipId) =>
    rail === null || (Boolean(rail.project.projectError) && !rail.pinned.includes(id));
  const shownChanges = sidebarShows("changes") ? changes : null;
  // A pinned panel the rail can show now renders below, through PinnedPanels.
  const pinnedShown = rail !== null && rail.pinned.some((id) => availableChips(rail).includes(id));
  const sidebarEmpty = subagents.length === 0 && !sidebarShows("usage") && shownChanges === null && !pinnedShown;
  return (
    <aside
      aria-label="Session details"
      // The cap keeps the conversation readable when the window narrows
      // after the sidebar was widened.
      style={{ width, maxWidth: `calc(100% - ${SESSION_CONVERSATION_MIN}px)` }}
      className="shrink-0 border-l border-border-strong/40 bg-bg-input ui2:border-line ui2:bg-transparent overflow-y-auto custom-scrollbar [&>section:first-child]:border-t-0"
    >
      {sidebarShows("usage") && (
        <section aria-label="Usage" className="px-2.5 py-3 text-[12px] border-t border-border-strong/30">
          <h2 className="flex items-center gap-1.5 px-1.5 mb-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
            <Gauge size={12} aria-hidden="true" />
            Usage
          </h2>
          <UsageBody {...usage} />
        </section>
      )}
      {subagents.length > 0 && <SubagentList subagents={subagents} onShow={onShowSubagent} />}
      {shownChanges !== null && (
        <section aria-label="Changes" className="px-2.5 py-3 text-[12px] border-t border-border-strong/30">
          <h2 className="flex items-center gap-1.5 px-1.5 mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
            <FileDiff size={12} aria-hidden="true" />
            Changes
          </h2>
          <SessionChangesSection {...shownChanges} />
        </section>
      )}
      {children}
      {sidebarEmpty && <p className="px-4 py-3 text-[12px] text-text-muted">Pin a panel from the rail to keep it here.</p>}
    </aside>
  );
}

/**
 * The session's subagents: task, type, and for how long each ran. A running
 * row shows what the subagent does now. A finished row shows how it ended.
 */
function SubagentList({
  subagents,
  onShow,
}: {
  subagents: SubagentEntry[];
  onShow?: (subagentId: string) => void;
}) {
  const anyRunning = subagents.some((s) => s.status === "running");
  const now = useNow(anyRunning);
  const totalTokens = subagentTotalTokens(subagents);
  return (
    <section aria-label="Subagents" className="px-2.5 py-3 text-[12px] border-t border-border-strong/30">
      <h2 className="flex items-center gap-1.5 px-1.5 mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
        <Bot size={12} aria-hidden="true" />
        Subagents
        <span
          className={`ml-auto font-normal normal-case tracking-normal text-[11px] ${anyRunning ? "text-brand" : "text-text-muted"}`}
        >
          {subagentCountLabel(subagents)}
          {totalTokens !== null && ` · ${formatTokenCount(totalTokens)}`}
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
                {subagent.status === "running" ? (
                  subagent.activity && (
                    <span className="block truncate font-mono text-[11px] text-text-muted">{subagent.activity}</span>
                  )
                ) : (
                  <span className="block text-[11px] text-text-muted">{STATUS_LABEL[subagent.status]}</span>
                )}
              </span>
              <span className="shrink-0 flex flex-col items-end tabular-nums text-text-muted">
                <span>{elapsed === null ? "" : formatElapsed(elapsed)}</span>
                {subagent.usage && <span className="text-[11px]">{formatSubagentUsage(subagent.usage)}</span>}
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
