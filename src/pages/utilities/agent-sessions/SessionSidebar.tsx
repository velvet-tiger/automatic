import type { ReactNode } from "react";
import { Bot, FileDiff, Gauge } from "lucide-react";
import type { RailChipId } from "../../../lib/contextRail";
import { availableChips } from "./rail/chips";
import {
  DETAILS_SIDEBAR_DEFAULT_WIDTH,
  formatElapsed,
  SESSION_CONVERSATION_MIN,
  subagentElapsedMs,
  type SessionUsage,
  type SubagentEntry,
} from "../../../lib/agentSessions";
import { useOptionalRail } from "./rail/RailContext";
import { UsageBody } from "./rail/UsagePanel";
import ChangesSection from "./changes/ChangesSection";
import { STATUS_DOT, useNow } from "./SubagentGroup";

/**
 * The right sidebar of an open session. It shows the subagents still
 * working, while there are any, and then the panels pinned from the Context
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
  };
  /** The session's changes, shown here only when the rail cannot show them. */
  changes: { sessionId: string; turnActive: boolean };
  /** The subagents still working. */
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
  // A pinned panel the rail can show now renders below, through PinnedPanels.
  const pinnedShown = rail !== null && rail.pinned.some((id) => availableChips(rail).includes(id));
  const sidebarEmpty = subagents.length === 0 && !sidebarShows("usage") && !sidebarShows("changes") && !pinnedShown;
  return (
    <aside
      aria-label="Session details"
      // The cap keeps the conversation readable when the window narrows
      // after the sidebar was widened.
      style={{ width, maxWidth: `calc(100% - ${SESSION_CONVERSATION_MIN}px)` }}
      className="shrink-0 border-l border-border-strong/40 bg-bg-input overflow-y-auto custom-scrollbar [&>section:first-child]:border-t-0"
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
      {subagents.length > 0 && <RunningSubagents subagents={subagents} onShow={onShowSubagent} />}
      {sidebarShows("changes") && (
        <section aria-label="Changes" className="px-2.5 py-3 text-[12px] border-t border-border-strong/30">
          <h2 className="flex items-center gap-1.5 px-1.5 mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
            <FileDiff size={12} aria-hidden="true" />
            Changes
          </h2>
          <ChangesSection sessionId={changes.sessionId} turnActive={changes.turnActive} />
        </section>
      )}
      {children}
      {sidebarEmpty && <p className="px-4 py-3 text-[12px] text-text-muted">Pin a panel from the rail to keep it here.</p>}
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
