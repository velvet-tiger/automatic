import { uiText } from "../../../../lib/i18n";
import { FoldVertical } from "lucide-react";
import { FULL_USAGE_SUPPORT, type SessionUsage, type UsageSupport } from "../../../../lib/agentSessions";
import { appliedLimits, UsageDetails } from "../UsageBars";
import { useRail } from "./RailContext";

/**
 * The session's full plan and context reading, the same one the usage
 * popover above the message box shows. A limit for one model shows only
 * while that model is selected. An ended session has no usage: its numbers
 * are out of date. While the session runs, a button compacts the
 * conversation. It is disabled while `onCompact` is absent, as during a turn.
 * An agent that reports no usage, such as Cursor, says so plainly, and one
 * that cannot compact shows no button.
 */
export function UsageBody({
  usage,
  selectedModel,
  running,
  onCompact,
  support = FULL_USAGE_SUPPORT,
}: {
  usage: SessionUsage | null;
  selectedModel: string | null;
  running: boolean;
  onCompact?: () => void;
  support?: UsageSupport;
}) {
  const limits = usage ? appliedLimits(usage, selectedModel) : [];
  const hasReading = usage !== null && (usage.plan !== null || limits.length > 0 || usage.context !== null);
  return (
    <div className="px-1.5">
      {!support.reportsUsage ? (
        <p className="text-text-muted">{support.label} {uiText("does not report plan limits or context use.")}</p>
      ) : running && usage && hasReading ? (
        <UsageDetails usage={usage} limits={limits} now={new Date()} />
      ) : (
        <p className="text-text-muted">
          {running ? uiText("The agent has not reported usage yet.") : uiText("Usage shows while the session runs.")}
        </p>
      )}
      {running && support.compacts && (
        <button
          type="button"
          onClick={onCompact}
          disabled={!onCompact}
          title={
            onCompact
              ? uiText("Replace the conversation so far with a summary, to free context")
              : uiText("You can compact once the current turn ends")
          }
          className="mt-3 inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md border border-border-strong/40 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-50 disabled:cursor-not-allowed disabled:hover:bg-transparent"
        >
          <FoldVertical size={12} aria-hidden="true" />
          {uiText("Compact now")}
        </button>
      )}
    </div>
  );
}

/** The Usage panel in the rail and the sidebar. Compacting closes its popover. */
export function UsagePanel({ onDone }: { onDone?: () => void }) {
  const rail = useRail();
  const { compact } = rail;
  return (
    <UsageBody
      usage={rail.usage}
      selectedModel={rail.selectedModel}
      running={rail.running}
      support={rail.usageSupport}
      onCompact={
        compact
          ? () => {
              compact();
              onDone?.();
            }
          : undefined
      }
    />
  );
}
