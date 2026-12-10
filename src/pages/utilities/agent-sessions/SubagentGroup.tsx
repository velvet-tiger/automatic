import { useEffect, useState } from "react";
import { Bot, ChevronDown, ChevronRight } from "lucide-react";
import { MarkdownPreview } from "../../../components/MarkdownPreview";
import {
  formatElapsed,
  subagentElapsedMs,
  subagentGroupElapsedMs,
  type SubagentEntry,
  type SubagentStatus,
} from "../../../lib/agentSessions";

/** The time now, updated every second while `ticking` is true. */
function useNow(ticking: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!ticking) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [ticking]);
  return now;
}

const STATUS_LABEL: Record<SubagentStatus, string> = {
  running: "Running",
  completed: "Done",
  failed: "Failed",
  stopped: "Stopped",
};

const STATUS_DOT: Record<SubagentStatus, string> = {
  running: "bg-brand animate-pulse",
  completed: "bg-success",
  failed: "bg-danger",
  stopped: "bg-text-muted",
};

/**
 * Subagents started together, as one block: how many, how many still work,
 * and for each its task, what it does now, its status and how long it ran.
 * A row opens to show the subagent's final reply.
 */
export default function SubagentGroup({ subagents }: { subagents: SubagentEntry[] }) {
  const working = subagents.filter((s) => s.status === "running").length;
  const now = useNow(working > 0);
  const elapsed = subagentGroupElapsedMs(subagents, now);
  const [open, setOpen] = useState(true);
  const count = subagents.length === 1 ? "1 subagent" : `${subagents.length} subagents`;
  const summary = working > 0 ? `${working} working` : "All finished";

  return (
    <section aria-label={count} className="rounded-xl border border-border-strong/40 bg-bg-input text-[12px]">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="w-full flex items-center gap-3 px-3 py-2.5 text-left"
      >
        <span className="flex -space-x-1.5 shrink-0" aria-hidden>
          {subagents.slice(0, 3).map((s) => (
            <span
              key={s.subagentId}
              className="w-6 h-6 rounded-full border border-border-strong/40 bg-bg-base flex items-center justify-center"
            >
              <Bot size={12} className="text-text-muted" />
            </span>
          ))}
        </span>
        <span className="flex-1 min-w-0">
          <span className="block font-medium text-text-base">{count}</span>
          <span className={`block ${working > 0 ? "text-brand" : "text-text-muted"}`}>{summary}</span>
        </span>
        <span className="tabular-nums text-text-muted">{elapsed === null ? "" : formatElapsed(elapsed)}</span>
        {open ? (
          <ChevronDown size={14} className="text-text-muted" />
        ) : (
          <ChevronRight size={14} className="text-text-muted" />
        )}
      </button>
      {open && (
        <ul className="border-t border-border-strong/40 divide-y divide-border-strong/40">
          {subagents.map((subagent) => (
            <SubagentRow key={subagent.subagentId} subagent={subagent} now={now} />
          ))}
        </ul>
      )}
    </section>
  );
}

function SubagentRow({ subagent, now }: { subagent: SubagentEntry; now: number }) {
  const elapsed = subagentElapsedMs(subagent, now);
  return (
    <li>
      <details className="group">
        <summary className="flex items-center gap-3 px-3 py-2 cursor-pointer select-none list-none hover:bg-surface-hover [&::-webkit-details-marker]:hidden">
          <span className="relative w-6 h-6 shrink-0 rounded-full border border-border-strong/40 bg-bg-base flex items-center justify-center">
            <Bot size={12} className="text-text-muted" />
            <span
              aria-hidden
              className={`absolute -bottom-0.5 -right-0.5 w-2 h-2 rounded-full ring-2 ring-bg-input ${STATUS_DOT[subagent.status]}`}
            />
          </span>
          <span className="flex-1 min-w-0">
            <span className="flex items-baseline gap-2 min-w-0">
              <span className="truncate font-medium text-text-base">{subagent.title}</span>
              {subagent.agentType && <span className="shrink-0 text-text-muted">{subagent.agentType}</span>}
            </span>
            {subagent.activity && <span className="block truncate font-mono text-text-muted">{subagent.activity}</span>}
          </span>
          <span className="shrink-0 text-text-muted">{STATUS_LABEL[subagent.status]}</span>
          <span className="shrink-0 w-10 text-right tabular-nums text-text-muted">
            {elapsed === null ? "" : formatElapsed(elapsed)}
          </span>
          <ChevronRight size={14} className="shrink-0 text-text-muted transition-transform group-open:rotate-90" />
        </summary>
        <div className="px-3 pb-3 pl-12">
          {subagent.report.trim() !== "" ? (
            <MarkdownPreview
              content={subagent.report}
              className="text-text-base break-words max-h-64 overflow-y-auto custom-scrollbar [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
            />
          ) : (
            <p className="text-text-muted">
              {subagent.status === "running" ? "No reply yet." : "The subagent sent no reply."}
            </p>
          )}
        </div>
      </details>
    </li>
  );
}
