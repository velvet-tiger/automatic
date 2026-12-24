import { uiText } from "../../../lib/i18n";
import { useState, type ReactNode } from "react";
import { AlertTriangle, Ban, CircleCheck, CircleDot, Dot, MessageCircleQuestionMark, NotebookPen } from "lucide-react";
import {
  actionLabel,
  activityKind,
  clockLabel,
  foldRepeats,
  groupRuns,
  outcomeText,
  refusalDetail,
  summaryText,
  targetLabel,
  type ActivityKind,
  type FoldedRow,
  type RunGroup,
} from "../../../lib/orchestratorActivity";
import { plainText, type Decision, type WorkItem } from "../../../lib/orchestrators";

type Filter = "all" | "refused" | "asked" | "done" | "note";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "all", get label() { return uiText("All"); } },
  { id: "refused", get label() { return uiText("Refused"); } },
  { id: "asked", get label() { return uiText("Asked you"); } },
  { id: "done", get label() { return uiText("Started and merged"); } },
  { id: "note", get label() { return uiText("Notes"); } },
];

/** The kinds each filter chip shows. Refused also holds what failed. */
const FILTER_KINDS: Record<Exclude<Filter, "all">, ActivityKind[]> = {
  refused: ["refused", "failed"],
  asked: ["asked"],
  done: ["done"],
  note: ["note"],
};

const OUTCOME_STYLE: Record<ActivityKind, string> = {
  refused: "bg-danger/10 text-danger",
  failed: "bg-danger/10 text-danger",
  asked: "bg-warning/15 text-warning",
  done: "bg-success/10 text-success",
  note: "bg-bg-input text-text-muted",
  routine: "bg-bg-input text-text-muted",
  other: "bg-bg-input text-text-muted",
};

/** The icon at the start of each row, coloured like its outcome. */
const KIND_ICON: Record<ActivityKind, ReactNode> = {
  refused: <Ban size={12} />,
  failed: <AlertTriangle size={12} />,
  asked: <MessageCircleQuestionMark size={12} />,
  done: <CircleCheck size={12} />,
  note: <NotebookPen size={12} />,
  routine: <CircleDot size={12} />,
  other: <Dot size={12} />,
};

/**
 * The Activity tab: what the orchestrator did, newest run first. Each row
 * shows the time, the action, what it acted on, the full reason and the
 * outcome, coloured by kind. Repeats in a row fold into one row that opens
 * to list each one. Filter chips narrow the list by kind. Run starts and
 * stops, pauses and resumes stay hidden until the user asks.
 */
export default function OrchestratorActivity({
  decisions,
  work,
  projectName,
  runLive,
}: {
  /** Oldest first, as the ledger keeps them. */
  decisions: Decision[];
  work: WorkItem[];
  projectName: (key: string) => string;
  /** True while the orchestrator has a live run. */
  runLive: boolean;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const [showRoutine, setShowRoutine] = useState(false);
  if (decisions.length === 0) {
    return <p className="px-6 py-5 text-[13px] text-text-muted">{uiText("Nothing yet. What the orchestrator does shows here.")}</p>;
  }
  const kinds = decisions.map(activityKind);
  const inFilter = (f: Filter, kind: ActivityKind) => (f === "all" ? kind !== "routine" : FILTER_KINDS[f].includes(kind));
  const count = (f: Filter) => kinds.filter((k) => inFilter(f, k)).length;
  const shown = (d: Decision) => {
    const kind = activityKind(d);
    if (kind === "routine") return showRoutine && filter === "all";
    return inFilter(filter, kind);
  };
  const groups = groupRuns(decisions, runLive)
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
          {uiText("Show run starts, stops and pauses")}
        </label>
      </div>
      {groups.length === 0 ? (
        <p className="px-6 py-5 text-[13px] text-text-muted">{uiText("Nothing matches this filter.")}</p>
      ) : (
        groups.map(({ group, rows }, index) => (
          <section
            key={`${index}-${group.runId ?? "between"}-${group.start}`}
            aria-label={groupTitle(group)}
            className="px-6 pt-1.5 pb-2.5"
          >
            <h2 className="flex flex-wrap items-baseline gap-2.5 pt-3 pb-1.5 text-[11px] text-text-muted">
              <span className="font-semibold uppercase tracking-wider">{group.runId === null ? uiText("Between runs") : uiText("Run")}</span>
              <span>
                {groupSpan(group)} · {summaryText(group.summary)}
              </span>
            </h2>
            <ul>
              {rows.map((row) => (
                <ActivityRow
                  key={rowKey(row)}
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

/** Keyed by the oldest entry, so a new repeat joining the row keeps it open. */
function rowKey(row: FoldedRow): string {
  const oldest = row.entries[row.entries.length - 1];
  return `${oldest.at}-${oldest.tool}-${oldest.target ?? ""}`;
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
  const detail = refusalDetail(first);
  const folded = row.entries.length > 1;
  const targets = [...new Set(row.entries.map((d) => targetLabel(d, work, projectName)).filter((t): t is string => t !== null))];
  const body = (
    <>
      <span className="text-[11px] text-text-muted tabular-nums pt-px">{clockLabel(first.at)}</span>
      <span aria-hidden="true" className={`inline-flex items-center justify-center w-5 h-5 rounded ${OUTCOME_STYLE[kind]}`}>
        {KIND_ICON[kind]}
      </span>
      <span className="min-w-0">
        <span className="flex flex-wrap items-center gap-1.5 font-medium text-text-base">
          {actionLabel(first)}
          {targets.map((t) => (
            <span key={t} className="px-1.5 py-px rounded bg-brand/15 text-[11px] font-normal">
              {t}
            </span>
          ))}
          {folded && <span className="text-[11px] font-normal text-text-muted">×{row.entries.length}</span>}
        </span>
        {!open && <span className="block mt-0.5 text-[12px] text-text-muted break-words">{plainText(first.reason)}</span>}
        {!open && detail && <span className="block mt-0.5 text-[12px] text-text-muted break-words">{detail}</span>}
      </span>
      <span className={`px-2 py-0.5 rounded-full text-[11px] font-medium whitespace-nowrap ${OUTCOME_STYLE[kind]}`}>
        {outcomeText(first)}
      </span>
    </>
  );
  const grid = "grid grid-cols-[64px_20px_1fr_auto] gap-2.5 items-start";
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
        <ul className="mt-1.5 ml-[104px] space-y-1 text-[12px] text-text-muted">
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
