import { useState } from "react";
import {
  activityKind,
  clockLabel,
  decisionLabel,
  foldRepeats,
  groupRuns,
  summaryText,
  targetLabel,
  type ActivityKind,
  type FoldedRow,
  type RunGroup,
} from "../../../lib/orchestratorActivity";
import { plainText, type Decision, type WorkItem } from "../../../lib/orchestrators";

type Filter = "all" | "refused" | "asked" | "done" | "note";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "refused", label: "Refused" },
  { id: "asked", label: "Asked you" },
  { id: "done", label: "Started and merged" },
  { id: "note", label: "Notes" },
];

const OUTCOME_STYLE: Record<ActivityKind, string> = {
  refused: "bg-danger/10 text-danger",
  asked: "bg-warning/15 text-warning",
  done: "bg-success/10 text-success",
  note: "bg-bg-input text-text-muted",
  routine: "bg-bg-input text-text-muted",
  other: "bg-bg-input text-text-muted",
};

/**
 * The Activity tab: what the orchestrator did, newest run first. Each row
 * shows the time, the action, what it acted on, the full reason and the
 * outcome, coloured by kind. Repeats in a row fold into one row that opens
 * to list each one. Filter chips narrow the list by kind. Run starts and
 * stops, pauses and engine notices stay hidden until the user asks.
 */
export default function OrchestratorActivity({
  decisions,
  work,
  projectName,
}: {
  /** Oldest first, as the ledger keeps them. */
  decisions: Decision[];
  work: WorkItem[];
  projectName: (key: string) => string;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const [showRoutine, setShowRoutine] = useState(false);
  if (decisions.length === 0) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">Nothing yet. What the orchestrator does shows here.</p>;
  }
  const kinds = decisions.map(activityKind);
  const count = (f: Filter) => (f === "all" ? kinds.filter((k) => k !== "routine").length : kinds.filter((k) => k === f).length);
  const shown = (d: Decision) => {
    const kind = activityKind(d);
    if (kind === "routine") return showRoutine && filter === "all";
    return filter === "all" || filter === kind;
  };
  const groups = groupRuns(decisions)
    .map((g) => ({ group: g, rows: foldRepeats(g.entries.filter(shown)) }))
    .filter(({ rows }) => rows.length > 0);
  return (
    <div className="flex-1 overflow-y-auto custom-scrollbar">
      <div className="sticky top-0 z-10 flex flex-wrap items-center gap-1.5 px-6 py-2.5 bg-bg-base border-b border-border-strong/40">
        {FILTERS.map((f) => (
          <button
            key={f.id}
            type="button"
            onClick={() => setFilter(f.id)}
            aria-pressed={filter === f.id}
            className={`px-2.5 py-1 rounded-full border text-[12px] transition-colors ${
              filter === f.id
                ? "border-brand/50 bg-bg-sidebar text-text-base"
                : "border-border-strong/40 text-text-muted hover:text-text-base"
            }`}
          >
            {f.label}
            <span className="ml-1 opacity-60">{count(f.id)}</span>
          </button>
        ))}
        <label className="ml-auto inline-flex items-center gap-1.5 text-[12px] text-text-muted">
          <input type="checkbox" checked={showRoutine} onChange={(e) => setShowRoutine(e.target.checked)} />
          Show run starts and stops
        </label>
      </div>
      {groups.length === 0 ? (
        <p className="px-6 py-5 text-[13px] text-text-muted">Nothing matches this filter.</p>
      ) : (
        groups.map(({ group, rows }) => (
          <section
            key={`${group.runId ?? "between"}-${group.start}`}
            aria-label={groupTitle(group)}
            className="px-6 pt-1.5 pb-2.5"
          >
            <h2 className="flex flex-wrap items-baseline gap-2.5 pt-3 pb-1.5 text-[11px] text-text-muted">
              <span className="font-semibold uppercase tracking-wider">{group.runId === null ? "Between runs" : "Run"}</span>
              <span>
                {groupSpan(group)} · {summaryText(group.summary)}
              </span>
            </h2>
            <ul>
              {rows.map((row) => (
                <ActivityRow
                  key={`${row.entries[0].at}-${row.entries[0].tool}-${row.entries[0].target ?? ""}`}
                  row={row}
                  work={work}
                  projectName={projectName}
                />
              ))}
            </ul>
          </section>
        ))
      )}
    </div>
  );
}

function groupTitle(group: RunGroup): string {
  return `${group.runId === null ? "Between runs" : "Run"} ${groupSpan(group)}`;
}

/** "04:33 to 04:41", "04:33 to now", or one time when the group has no end. */
function groupSpan(group: RunGroup): string {
  const start = clockLabel(group.start);
  if (group.live) return `${start} to now`;
  if (group.end === null || group.end === group.start) return start;
  return `${start} to ${clockLabel(group.end)}`;
}

function sentenceCase(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function ActivityRow({
  row,
  work,
  projectName,
}: {
  row: FoldedRow;
  work: WorkItem[];
  projectName: (key: string) => string;
}) {
  const [open, setOpen] = useState(false);
  const first = row.entries[0];
  const kind = activityKind(first);
  const folded = row.entries.length > 1;
  const targets = [...new Set(row.entries.map((d) => targetLabel(d, work, projectName)).filter((t): t is string => t !== null))];
  const body = (
    <>
      <span className="text-[11px] text-text-muted tabular-nums pt-px">{clockLabel(first.at)}</span>
      <span className="min-w-0">
        <span className="flex flex-wrap items-center gap-1.5 font-medium text-text-base">
          {decisionLabel(first)}
          {targets.map((t) => (
            <span key={t} className="px-1.5 py-px rounded bg-brand/15 text-[11px] font-normal">
              {t}
            </span>
          ))}
          {folded && <span className="text-[11px] font-normal text-text-muted">×{row.entries.length}</span>}
        </span>
        {!open && <span className="block mt-0.5 text-[12px] text-text-muted break-words">{plainText(first.reason)}</span>}
      </span>
      <span className={`px-2 py-0.5 rounded-full text-[11px] font-medium whitespace-nowrap ${OUTCOME_STYLE[kind]}`}>
        {sentenceCase(plainText(first.outcome))}
      </span>
    </>
  );
  const grid = "grid grid-cols-[64px_1fr_auto] gap-2.5 items-start";
  return (
    <li className="py-2 border-b border-border-strong/30 text-[13px]">
      {folded ? (
        <button type="button" onClick={() => setOpen(!open)} aria-expanded={open} className={`w-full text-left ${grid}`}>
          {body}
        </button>
      ) : (
        <div className={grid}>{body}</div>
      )}
      {open && (
        <ul className="mt-1.5 ml-[74px] space-y-1 text-[12px] text-text-muted">
          {row.entries.map((d, i) => {
            const target = targetLabel(d, work, projectName);
            return (
              <li key={`${d.at}-${i}`}>
                <span className="text-text-base">{clockLabel(d.at)}</span>
                {target ? ` · ${target}` : ""} · {plainText(d.reason)}
              </li>
            );
          })}
        </ul>
      )}
    </li>
  );
}
