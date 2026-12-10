import type { ReactNode } from "react";
import { Gauge } from "lucide-react";
import type { SessionUsage } from "../../../lib/agentSessions";
import { appliedLimits, UsageDetails } from "./UsageBars";

/**
 * The right sidebar of an open session. It shows the full plan and context
 * reading that the usage popover above the message box also shows, so the
 * user can keep it in view. A limit for one model shows only while that
 * model is selected. An ended session has no usage: its numbers are out
 * of date. Panels pinned from the Context Rail follow, as `children`.
 */
export default function SessionSidebar({
  usage,
  selectedModel,
  running,
  children,
}: {
  usage: SessionUsage | null;
  selectedModel: string | null;
  running: boolean;
  children?: ReactNode;
}) {
  const limits = usage ? appliedLimits(usage, selectedModel) : [];
  const hasReading = usage !== null && (usage.plan !== null || limits.length > 0 || usage.context !== null);

  return (
    <aside
      aria-label="Session details"
      className="w-[300px] shrink-0 border-l border-border-strong/40 bg-bg-input overflow-y-auto custom-scrollbar"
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
      </section>
      {children}
    </aside>
  );
}
