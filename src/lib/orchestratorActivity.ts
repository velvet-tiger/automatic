/**
 * The orchestrator ledger's decisions and notes in the words the orchestrator
 * view shows: labels, kinds, run groups and folded repeats. Pure functions
 * over `Ledger` data from `./orchestrators`. The backend writes decisions
 * oldest first and keeps the last 100 (src-tauri/src/orchestrators/).
 */
import { plainText, type Decision, type WorkItem, type WorkStage } from "./orchestrators";

/** Plain words for each stage of the work an orchestrator started. */
export const STAGE_LABEL: Record<WorkStage, string> = {
  working: "Working",
  waiting: "Waiting",
  question: "Asking",
  ended: "Ended",
  review: "In review",
  mergeQueue: "Ready to merge",
  done: "Merged",
};

/** True while a work item still has a live session. */
export function isLiveWork(item: WorkItem): boolean {
  return item.stage !== "ended" && item.stage !== "done";
}

/** Plain words for each kind of decision. */
export const DECISION_LABEL: Record<string, string> = {
  orch_start_session: "Started a session",
  orch_send: "Sent a message",
  orch_answer: "Answered a question",
  orch_note: "Kept a note",
  orch_escalate: "Asked for you",
  orch_resolve: "Cleared a question",
  orch_run_checks: "Ran checks",
  orch_merge: "Merged",
  orch_hold: "Put a session on hold",
  orch_resume: "Took a session off hold",
  orch_archive: "Archived a session",
  engine: "Automatic",
  run: "Run",
  pause: "Paused",
  resume: "Resumed",
};

/** The label for a decision's tool, or the tool name when it has none. */
export function decisionLabel(d: Decision): string {
  return DECISION_LABEL[d.tool] ?? d.tool;
}

/** The words for one decision: what it did and why. */
export function decisionText(d: Decision): string {
  return `${decisionLabel(d)}: ${plainText(d.reason)}`;
}

/**
 * A note key as a title: dashes become spaces, the first letter is upper
 * case, and a task ref prefix such as "vel-658" stays a ref ("VEL-658").
 */
export function noteTitle(key: string): string {
  const ref = /^([a-z]+-\d+)(?:-|$)(.*)$/i.exec(key);
  if (ref) {
    const rest = ref[2].replace(/[-_]+/g, " ").trim();
    return rest === "" ? ref[1].toUpperCase() : `${ref[1].toUpperCase()} ${rest}`;
  }
  const words = key.replace(/[-_]+/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** The orch_note decisions that changed the note `key`, newest first. */
export function noteChanges(decisions: Decision[], key: string): Decision[] {
  return decisions.filter((d) => d.tool === "orch_note" && d.target === key).reverse();
}

/** How the Activity tab colours and filters a decision. */
export type ActivityKind = "refused" | "asked" | "done" | "note" | "routine" | "other";

/** Tools that log the orchestrator's own lifecycle, not its work. */
const ROUTINE_TOOLS = new Set(["run", "pause", "resume", "engine"]);

/** Tools whose success starts, checks, merges or archives work. */
const DONE_TOOLS = new Set(["orch_start_session", "orch_merge", "orch_archive", "orch_run_checks"]);

/** The outcome orch_run_checks logs when it waits on the user's approval. */
const CHECKS_ASKED = "asked the user to approve";

/** The kind of a decision, from its tool and outcome. */
export function activityKind(d: Decision): ActivityKind {
  const outcome = d.outcome.trim().toLowerCase();
  if (ROUTINE_TOOLS.has(d.tool)) return "routine";
  if (outcome.startsWith("refused")) return "refused";
  if (d.tool === "orch_escalate" || outcome === CHECKS_ASKED) return "asked";
  if (d.tool === "orch_note") return "note";
  if (!DONE_TOOLS.has(d.tool)) return "other";
  // Checks that failed or went unrecorded are a result, not work done.
  if (d.tool === "orch_run_checks") return outcome === "passed" ? "done" : "other";
  return outcome.startsWith("failed") ? "other" : "done";
}

/**
 * A short label for what a decision acted on: the task ref and title for a
 * session in `work`, the project's name for a project key, the note's title
 * for a note, otherwise the target text. Null for run ids and no target.
 * `projectName` returns the key itself for a key it does not know.
 */
export function targetLabel(d: Decision, work: WorkItem[], projectName: (key: string) => string): string | null {
  const target = d.target?.trim() ?? "";
  if (target === "" || d.tool === "run") return null;
  if (d.tool === "orch_note") return noteTitle(target);
  // orch_answer targets name the session and the request: "<session> <request>".
  const sessionId = target.split(/\s+/)[0];
  const item = work.find((w) => w.sessionId === sessionId);
  if (item) return item.externalRef ? `${item.externalRef} ${item.title}` : item.title;
  const project = projectName(target);
  if (project !== target) return project;
  return target;
}

/** True for a decision that starts a run. */
function isRunStart(d: Decision): boolean {
  return d.tool === "run" && d.outcome === "started a run";
}

/** True for a decision that ends a run. */
function isRunEnd(d: Decision): boolean {
  return d.tool === "run" && d.outcome.startsWith("ended the run");
}

/** Counts for a run group's header. Routine entries are not actions. */
export interface RunSummary {
  actions: number;
  refused: number;
  asked: number;
}

/** The decisions of one run, or of the time between runs. */
export interface RunGroup {
  /** The run's id, or null for entries outside any run. */
  runId: string | null;
  /** When the group starts. */
  start: string;
  /** When the run ended, or the last entry's time between runs. Null while it has no recorded end. */
  end: string | null;
  /** True for the newest run when it has not ended. */
  live: boolean;
  /** Newest first, run start and end included. */
  entries: Decision[];
  summary: RunSummary;
}

function summarise(entries: Decision[]): RunSummary {
  const kinds = entries.map(activityKind);
  return {
    actions: kinds.filter((k) => k !== "routine").length,
    refused: kinds.filter((k) => k === "refused").length,
    asked: kinds.filter((k) => k === "asked").length,
  };
}

/**
 * Group oldest-first decisions by run, newest group first. Entries between a
 * run's start and its end belong to that run. Entries outside any run form a
 * group with a null run id. A run end with no start in the list (the backend
 * dropped it at the cap) turns the entries before it into that run.
 */
export function groupRuns(decisions: Decision[]): RunGroup[] {
  type Open = { runId: string | null; start: string; end: string | null; ended: boolean; entries: Decision[] };
  const groups: Open[] = [];
  let current: Open | null = null;
  for (const d of decisions) {
    if (isRunStart(d)) {
      current = { runId: d.target, start: d.at, end: null, ended: false, entries: [d] };
      groups.push(current);
      continue;
    }
    if (isRunEnd(d)) {
      if (current === null) {
        current = { runId: d.target, start: d.at, end: null, ended: false, entries: [] };
        groups.push(current);
      } else if (current.runId === null) {
        current.runId = d.target;
      }
      current.entries.push(d);
      current.end = d.at;
      current.ended = true;
      current = null;
      continue;
    }
    if (current === null) {
      current = { runId: null, start: d.at, end: null, ended: false, entries: [] };
      groups.push(current);
    }
    current.entries.push(d);
    if (current.runId === null) current.end = d.at;
  }
  const newest = groups.length - 1;
  return groups
    .map((g, i) => ({
      runId: g.runId,
      start: g.start,
      end: g.end,
      live: i === newest && g.runId !== null && !g.ended,
      entries: [...g.entries].reverse(),
      summary: summarise(g.entries),
    }))
    .reverse();
}

/** "8 actions, 4 refused, 2 asked you". Zero counts after the first are left out. */
export function summaryText(summary: RunSummary): string {
  const parts = [`${summary.actions} ${summary.actions === 1 ? "action" : "actions"}`];
  if (summary.refused > 0) parts.push(`${summary.refused} refused`);
  if (summary.asked > 0) parts.push(`${summary.asked} asked you`);
  return parts.join(", ");
}

/** One Activity row: a decision, or a run of repeats folded together. */
export interface FoldedRow {
  /** Newest first. Holds one entry unless repeats folded into it. */
  entries: Decision[];
}

/** Repeats further apart than this stay separate rows. */
const FOLD_WINDOW_MS = 60_000;

/**
 * Fold neighbouring entries with the same tool and outcome, each within 60
 * seconds of the one before, into one row. Keeps the order of `entries`.
 */
export function foldRepeats(entries: Decision[]): FoldedRow[] {
  const rows: FoldedRow[] = [];
  for (const d of entries) {
    const last = rows[rows.length - 1];
    const prev = last?.entries[last.entries.length - 1];
    if (prev && prev.tool === d.tool && prev.outcome === d.outcome && withinWindow(prev.at, d.at)) {
      last.entries.push(d);
    } else {
      rows.push({ entries: [d] });
    }
  }
  return rows;
}

function withinWindow(a: string, b: string): boolean {
  const gap = Math.abs(new Date(a).getTime() - new Date(b).getTime());
  return !Number.isNaN(gap) && gap <= FOLD_WINDOW_MS;
}

/** A time of day for today, or a short date and time for an older entry. */
export function clockLabel(iso: string, now: Date = new Date()): string {
  const when = new Date(iso);
  if (Number.isNaN(when.getTime())) return "";
  const time = when.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  if (when.toDateString() === now.toDateString()) return time;
  return `${when.toLocaleDateString(undefined, { day: "numeric", month: "short" })} ${time}`;
}
