/**
 * The orchestrator ledger's decisions and notes in the words the orchestrator
 * view shows: labels, kinds, run groups and folded repeats. Pure functions
 * over `Ledger` data from `./orchestrators`. The backend writes decisions
 * oldest first and keeps the last 100 (src-tauri/src/orchestrators/).
 */
import { plainText, type Decision, type WorkItem, type WorkRow, type WorkStatus } from "./orchestrators";

/** True while a work item still has a live session. */
export function isLiveWork(item: WorkItem): boolean {
  return item.stage !== "ended" && item.stage !== "done";
}

/** Plain words for what a worker in the Work list is doing now. */
export const STATUS_LABEL: Record<WorkStatus, string> = {
  working: "Working",
  approval: "Needs approval",
  question: "Asking",
  background: "Background tasks",
  heldByPause: "Held: paused by you",
  heldByOrchestrator: "Held by the orchestrator",
  heldByUser: "Held by you",
  pausedByUser: "Paused by you",
  idle: "Idle",
  review: "In review",
  mergeQueue: "Ready to merge",
  done: "Merged",
  ended: "Ended",
};

/** What a row's worker is doing, in plain words. A hold by another orchestrator names it. */
export function statusLabel(row: WorkRow): string {
  if (row.status === "heldByOrchestrator" && row.heldBy) {
    return `Held by ${row.heldByName ?? "another orchestrator"}`;
  }
  return STATUS_LABEL[row.status];
}

/** True while a worker's work is still open: not merged and not ended. */
export function isLiveStatus(status: WorkStatus): boolean {
  return status !== "ended" && status !== "done";
}

/** Plain words for each kind of decision. */
export const DECISION_LABEL: Record<string, string> = {
  orch_start_session: "Started a session",
  orch_send: "Sent a message",
  orch_answer: "Answered a question",
  orch_note: "Kept a note",
  user_note: "You changed a note",
  orch_escalate: "Asked for you",
  orch_resolve: "Cleared a question",
  orch_end_run: "Ended its run",
  orch_run_checks: "Ran checks",
  orch_merge: "Merged",
  orch_hold: "Put a session on hold",
  orch_resume: "Took a session off hold",
  orch_archive: "Archived a session",
  orch_restart_review: "Restarted a review",
  orch_message: "Sent a message to an orchestrator",
  message_received: "Got a message from an orchestrator",
  session_message_received: "Got a message from a session",
  engine: "Automatic",
  run: "Run",
  pause: "Paused",
  resume: "Resumed",
};

/** The label for a decision's tool, or the tool name when it has none. */
export function decisionLabel(d: Decision): string {
  return DECISION_LABEL[d.tool] ?? d.tool;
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

/** True when the note's title or text holds `query`, ignoring case. An empty query matches every note. */
export function noteMatches(key: string, text: string, query: string): boolean {
  const q = query.trim().toLowerCase();
  return q === "" || noteTitle(key).toLowerCase().includes(q) || text.toLowerCase().includes(q);
}

/** How the Activity tab colours and filters a decision. */
export type ActivityKind = "refused" | "failed" | "asked" | "done" | "note" | "routine" | "other";

/** Tools that log the orchestrator's own lifecycle, not its work. */
const ROUTINE_TOOLS = new Set(["run", "pause", "resume"]);

/** A run ending itself is routine, unless it was refused because workers were still open. */
const END_RUN_TOOL = "orch_end_run";

/** Tools that change a note: the orchestrator's, or the user's by hand. Their target is the note's key. */
const NOTE_TOOLS = new Set(["orch_note", "user_note"]);

/** Tools whose success starts, checks, merges or archives work. */
const DONE_TOOLS = new Set(["orch_start_session", "orch_restart_review", "orch_merge", "orch_archive", "orch_run_checks"]);

/** The outcome orch_run_checks logs when it waits on the user's approval. */
const CHECKS_ASKED = "asked the user to approve";

/**
 * Engine outcomes that also put an item in the Needs you list
 * (`Engine::note` in src-tauri/src/orchestrators/engine.rs).
 */
const ENGINE_ASKED = ["no verdict line", "set aside:", "not recorded:"];

/** True for a decision that starts a run. */
function isRunStart(d: Decision): boolean {
  return d.tool === "run" && d.outcome === "started a run";
}

/** True for a decision that ends a run. */
function isRunEnd(d: Decision): boolean {
  return d.tool === "run" && d.outcome.startsWith("ended the run");
}

/** True for a run that could not start. The backend logs it with no target. */
function isRunFailure(d: Decision): boolean {
  return d.tool === "run" && d.outcome.startsWith("failed to start");
}

/** The kind of a decision, from its tool and outcome. */
export function activityKind(d: Decision): ActivityKind {
  const outcome = d.outcome.trim().toLowerCase();
  if (isRunFailure(d)) return "failed";
  if (ROUTINE_TOOLS.has(d.tool)) return "routine";
  if (d.tool === END_RUN_TOOL) return outcome.startsWith("refused") ? "refused" : "routine";
  if (d.tool === "engine") return ENGINE_ASKED.some((p) => outcome.startsWith(p)) ? "asked" : "other";
  if (outcome.startsWith("refused")) return "refused";
  // orch_run_checks logs a failed check run as "failed", and an error as "failed: …".
  if (outcome.startsWith("failed:")) return "failed";
  if (d.tool === "orch_escalate" || outcome === CHECKS_ASKED) return "asked";
  if (NOTE_TOOLS.has(d.tool)) return "note";
  if (!DONE_TOOLS.has(d.tool)) return "other";
  if (d.tool === "orch_run_checks") return outcome === "passed" ? "done" : "other";
  return "done";
}

/** What a tool tried to do, for a decision that was refused or failed. */
const TRIED_LABEL: Record<string, string> = {
  orch_start_session: "Tried to start a session",
  orch_send: "Tried to send a message",
  orch_answer: "Tried to answer a question",
  orch_note: "Tried to keep a note",
  orch_escalate: "Tried to ask for you",
  orch_resolve: "Tried to clear a question",
  orch_end_run: "Tried to end its run",
  orch_run_checks: "Tried to run checks",
  orch_merge: "Tried to merge",
  orch_hold: "Tried to put a session on hold",
  orch_resume: "Tried to take a session off hold",
  orch_archive: "Tried to archive a session",
  orch_restart_review: "Tried to restart a review",
  orch_message: "Tried to message an orchestrator",
  message_received: "A message from an orchestrator did not arrive",
  session_message_received: "A message from a session did not arrive",
  run: "Could not start a run",
};

/**
 * A row's headline: what the decision did, or what it tried to do when it
 * was refused or failed.
 */
export function actionLabel(d: Decision): string {
  const kind = activityKind(d);
  if (kind === "refused" || kind === "failed") return TRIED_LABEL[d.tool] ?? `Tried: ${decisionLabel(d)}`;
  if (isRunStart(d)) return "Started a run";
  if (isRunEnd(d)) return "Ended the run";
  if (d.tool === "orch_run_checks" && d.outcome === CHECKS_ASKED) return "Asked to run checks";
  return decisionLabel(d);
}

/** Plain words for outcomes the backend logs as fixed strings. */
const OUTCOME_WORDS: Record<string, string> = {
  escalated: "Asked you",
  noted: "Noted",
  removed: "Removed",
  started: "Started",
  "started a run": "Started",
  "returned the existing worker": "Already running",
  sent: "Sent",
  answered: "Answered",
  resolved: "Cleared",
  received: "Received",
  "nothing to resolve": "Nothing to clear",
  passed: "Checks passed",
  failed: "Checks failed",
  [CHECKS_ASKED]: "Waiting on you",
  resumed: "Resumed",
  "no verdict line": "Waiting on you",
};

/**
 * A decision's outcome in plain words for its pill. Known outcomes map to
 * short words, rule ids to phrases (plainText), and the rest show as they
 * are, with the first letter upper case.
 */
export function outcomeText(d: Decision): string {
  const outcome = d.outcome.trim();
  const known = OUTCOME_WORDS[outcome];
  if (known) return known;
  if (isRunEnd(d)) return "Ended";
  if (isRunFailure(d)) return "Could not start";
  const paused = /^paused; held (\d+) worker\(s\)(?:; ended (\d+) worker\(s\) the user paused)?$/.exec(outcome);
  if (paused) {
    const held = paused[1] === "0" ? "" : `, held ${paused[1]}`;
    return `Paused${held}${paused[2] === undefined ? "" : `, ended ${paused[2]} you paused`}`;
  }
  if (/^resumed; /.test(outcome)) return "Resumed, some still held";
  if (/^set aside: |^not recorded: /.test(outcome)) return "Waiting on you";
  const text = plainText(outcome);
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/**
 * The message of a refused decision, such as which sessions hold the
 * slots, for a detail line under the outcome. The backend logs refusals as
 * "refused by <rule>: <message>". Null for anything else, or a refusal
 * logged with its rule alone. Session ids stay, since they name the holders.
 */
export function refusalDetail(d: Decision): string | null {
  const shown = d.outcome.replace(/\p{Cf}/gu, "").replace(/[\p{Cc}\p{Zl}\p{Zp}]/gu, " ").trim();
  const detail = /^refused by [^\s:]+:\s+(.+)$/.exec(shown);
  return detail ? detail[1] : null;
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
  if (NOTE_TOOLS.has(d.tool)) return noteTitle(target);
  // orch_answer targets name the session and the request: "<session> <request>".
  const sessionId = target.split(/\s+/)[0];
  const item = work.find((w) => w.sessionId === sessionId);
  if (item) return item.externalRef ? `${item.externalRef} ${item.title}` : item.title;
  const project = projectName(target);
  if (project !== target) return project;
  return target;
}

/** Counts for a run group's header. Routine entries are not actions. */
export interface RunSummary {
  actions: number;
  refused: number;
  failed: number;
  asked: number;
}

/** The decisions of one run, or of the time between runs. */
export interface RunGroup {
  /** The run's id, or null for entries outside any run. */
  runId: string | null;
  /** When the group starts. */
  start: string;
  /** When the run ended, or else its last entry's time. Null only for the newest run while it has no end. */
  end: string | null;
  /** True for the newest run while the orchestrator's run is live. */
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
    failed: kinds.filter((k) => k === "failed").length,
    asked: kinds.filter((k) => k === "asked").length,
  };
}

/**
 * Group oldest-first decisions by run, newest group first. A run starts at
 * its "started a run" entry. It closes at its "ended the run" entry, at a
 * pause, at a run that failed to start, or at the next run's start. The
 * backend logs no end when a pause or an exit stops a run, so those close
 * it here. Entries outside any run form a group with a null run id. A run
 * end with no start in the list (the backend dropped it at the cap) turns
 * the entries before it into that run. `runLive` says whether the
 * orchestrator has a live run now: only then is the newest open run live.
 */
export function groupRuns(decisions: Decision[], runLive: boolean): RunGroup[] {
  // `standalone` marks a group of a user's note edits. Those sit between runs, so
  // they never join a run's entries or its action count, and they leave an open run open.
  type Open = { runId: string | null; start: string; end: string | null; closed: boolean; standalone: boolean; entries: Decision[] };
  const groups: Open[] = [];
  let current: Open | null = null;
  const close = (end: string | null) => {
    if (current === null) return;
    current.end = end ?? current.entries[current.entries.length - 1]?.at ?? current.start;
    current.closed = true;
    current = null;
  };
  const add = (d: Decision) => {
    if (current === null) {
      current = { runId: null, start: d.at, end: d.at, closed: false, standalone: false, entries: [] };
      groups.push(current);
    }
    current.entries.push(d);
    if (current.runId === null) current.end = d.at;
  };
  // Joins the group before it only when the previous decision was also a
  // user edit, so back-to-back edits share one "Between runs" group. A run
  // action logged in between lands in the open run's group, so the next edit
  // starts a new group and keeps the groups in time order.
  let previousWasUserEdit = false;
  const addUserEdit = (d: Decision) => {
    const last = groups[groups.length - 1];
    if (previousWasUserEdit && last !== undefined && last.standalone) {
      last.entries.push(d);
      last.end = d.at;
      return;
    }
    groups.push({ runId: null, start: d.at, end: d.at, closed: true, standalone: true, entries: [d] });
  };
  for (const d of decisions) {
    const isUserEdit = d.tool === "user_note";
    if (isUserEdit) {
      addUserEdit(d);
    } else if (isRunStart(d)) {
      close(null);
      current = { runId: d.target, start: d.at, end: null, closed: false, standalone: false, entries: [d] };
      groups.push(current);
    } else if (isRunEnd(d)) {
      if (current === null) {
        current = { runId: d.target, start: d.at, end: null, closed: false, standalone: false, entries: [] };
        groups.push(current);
      } else if (current.runId === null) {
        current.runId = d.target;
      }
      current.entries.push(d);
      close(d.at);
    } else if (d.tool === "pause" && current?.runId != null) {
      current.entries.push(d);
      close(d.at);
    } else if (isRunFailure(d)) {
      if (current?.runId != null) close(null);
      add(d);
    } else {
      add(d);
    }
    previousWasUserEdit = isUserEdit;
  }
  // Only the newest run can be live. User-edit groups are skipped, so an open run stays live after one.
  const newestRun = [...groups].reverse().find((g) => !g.standalone);
  return groups
    .map((g) => {
      const live = g === newestRun && g.runId !== null && !g.closed && runLive;
      return {
        runId: g.runId,
        start: g.start,
        // An open run that is not live ended without a log entry: its last entry stands in.
        end: live ? null : (g.end ?? g.entries[g.entries.length - 1].at),
        live,
        entries: [...g.entries].reverse(),
        summary: summarise(g.entries),
      };
    })
    .reverse();
}

/** "8 actions, 4 refused, 2 asked you". Zero counts after the first are left out. */
export function summaryText(summary: RunSummary): string {
  const parts = [`${summary.actions} ${summary.actions === 1 ? "action" : "actions"}`];
  if (summary.refused > 0) parts.push(`${summary.refused} refused`);
  if (summary.failed > 0) parts.push(`${summary.failed} failed`);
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
