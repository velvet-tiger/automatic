/** The rules for tasks and the sessions linked to them. Nothing here reads or stores anything. */

import { attentionLabel, isPaused, sessionState, type SessionSummary, type TaskLink } from "../../lib/agentSessions";
import type { Comparison } from "./tasksStore";
import type { OutOfStep, Task, TaskFacts, TaskTracker, WorkState } from "./types";

/** What the engine compares. It gets no text of the task. */
export function factsOf(task: Task): TaskFacts {
  const { kind, recognized } = task.status;
  return { id: task.id, kind, recognized, assignedToMe: task.assignee?.is_me === true };
}

function isSameFact(a: TaskFacts, b: TaskFacts): boolean {
  return a.id === b.id && a.kind === b.kind && a.recognized === b.recognized && a.assignedToMe === b.assignedToMe;
}

/** Whether both hold the same tasks with the same facts, in any order. */
export function sameFacts(a: readonly TaskFacts[], b: readonly TaskFacts[]): boolean {
  if (a.length !== b.length) return false;
  const known = new Map(b.map((fact) => [fact.id, fact]));
  return a.every((fact) => {
    const other = known.get(fact.id);
    return other !== undefined && isSameFact(fact, other);
  });
}

// ── Links ────────────────────────────────────────────────────────────────────

/** A link to `task`, as read with `tracker`. It holds no text of the task. */
export function linkTo(task: Task, tracker: TaskTracker): TaskLink {
  return { tracker: tracker.tracker, account: tracker.account, taskId: task.id, key: task.key };
}

/** Whether the link was made with the tracker and account the project uses now. */
export function usesTracker(link: TaskLink, tracker: TaskTracker): boolean {
  return link.tracker === tracker.tracker && link.account === tracker.account;
}

/**
 * Whether `key` has the form the engine accepts for a link. The same rule as
 * in `core/tasks/link.rs`. The key goes into a first message, so a key that
 * holds other text must not start or link a session.
 */
export function isTaskKey(key: string): boolean {
  return /^[A-Za-z][A-Za-z0-9_]{0,19}-[0-9]{1,10}$/.test(key);
}

/** The first message of a session started from a task. It names the key and holds none of the task's text. */
export function firstMessage(key: string): string {
  return `Work on ${key}. Read the task and its comments first, then make the change and test it.`;
}

/** The name a session shows by. */
export function sessionTitle(session: Pick<SessionSummary, "title">): string {
  return session.title ?? "New session";
}

function newestFirst(a: SessionSummary, b: SessionSummary): number {
  return b.updatedAt.localeCompare(a.updatedAt);
}

/** The sessions linked to the task `id`, archived ones included, newest first. The session list decides, not a comparison. */
export function sessionsOfTask(id: string, sessions: readonly SessionSummary[], tracker: TaskTracker): SessionSummary[] {
  return sessions
    .filter(({ taskLink }) => taskLink?.taskId === id && taskLink.tracker === tracker.tracker)
    .sort(newestFirst);
}

/** What a comparison depends on in the session list, as one text. */
export function sessionsKey(sessions: readonly SessionSummary[]): string {
  return JSON.stringify(
    sessions.map((s) => [s.id, s.archived === true, s.taskLink?.taskId ?? null, s.taskLink?.account ?? null, s.workState ?? null]),
  );
}

// ── Out of step ──────────────────────────────────────────────────────────────

/**
 * The tasks out of step, by id. A comparison can be older than the screen, so
 * a result counts only while the task's facts and its links are still those
 * it was made from. `agentsOn` off leaves out tasks that only miss a session,
 * because none can start.
 */
export function outOfStepNow(
  { result, facts }: Pick<Comparison, "result" | "facts">,
  tasks: readonly Task[],
  sessions: readonly SessionSummary[],
  tracker: TaskTracker,
  agentsOn: boolean,
): Map<string, OutOfStep> {
  const found = new Map<string, OutOfStep>();
  if (result === null) return found;
  const compared = new Map(facts.map((fact) => [fact.id, fact]));
  const byId = new Map(tasks.map((task) => [task.id, task]));
  for (const entry of result.outOfStep) {
    const task = byId.get(entry.taskId);
    const fact = compared.get(entry.taskId);
    if (task === undefined || fact === undefined || !isSameFact(fact, factsOf(task))) continue;
    const now = sessionsOfTask(task.id, sessions, tracker);
    const current = withCurrentSessions(entry, now, result.links.filter((l) => l.link.taskId === task.id).map((l) => l.sessionId));
    if (current !== null && (agentsOn || current.reason !== "no_session")) found.set(task.id, current);
  }
  return found;
}

/** `entry` as the sessions linked `now` still bear out, or null. `known` are those the comparison saw. */
function withCurrentSessions(entry: OutOfStep, now: readonly SessionSummary[], known: readonly string[]): OutOfStep | null {
  switch (entry.reason) {
    case "no_session":
      return now.length === 0 ? entry : null;
    case "merged": {
      const linked = new Set(now.map((s) => s.id));
      return entry.sessionIds.every((id) => linked.has(id)) && now.every((s) => known.includes(s.id)) ? entry : null;
    }
    case "session_open": {
      const open = now.filter((s) => s.archived !== true && entry.sessionIds.includes(s.id)).map((s) => s.id);
      return open.length === 0 ? null : { ...entry, sessionIds: open };
    }
  }
}

/** The sessions the engine found with no task, newest first. One that was linked or archived since is left out. */
export function sessionsWithoutTask({ result }: Pick<Comparison, "result">, sessions: readonly SessionSummary[]): SessionSummary[] {
  const ids = new Set(result?.withoutTask ?? []);
  return sessions.filter((s) => ids.has(s.id) && !s.taskLink && s.archived !== true).sort(newestFirst);
}

// ── Words ────────────────────────────────────────────────────────────────────

/** The day of `iso` for the end of "Merged", with a space before it. Empty when it is not known. */
function onDay(iso: string | null, now: Date): string {
  const then = new Date(iso ?? "");
  if (Number.isNaN(then.getTime())) return "";
  const midnight = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(then)) / (24 * 60 * 60 * 1000));
  if (days === 0) return " today";
  if (days === 1) return " yesterday";
  const year = then.getFullYear() === now.getFullYear() ? undefined : "numeric";
  return ` on ${then.toLocaleDateString(undefined, { day: "numeric", month: "short", year })}`;
}

/** What is out of step: a few words for a row, and a sentence for the detail. */
export function outOfStepWords(found: OutOfStep, task: Task, now: Date = new Date()): { short: string; long: string } {
  const status = task.status.name;
  switch (found.reason) {
    case "merged": {
      const short = `Merged${onDay(found.mergedAt, now)}`;
      return { short, long: `${short}. Linear still says ${status}.` };
    }
    case "no_session":
      return { short: "No session", long: `Linear says ${status}. No session is working on it.` };
    case "session_open":
      return { short: "Session still open", long: `${status} in Linear. Its session is still open.` };
  }
}

const WORK_WORDS: Readonly<Record<WorkState, string | null>> = {
  merged: "merged",
  unmerged: "not merged",
  no_work: "no changes yet",
  // Common, and no error. Saying nothing cannot be taken for merged.
  unknown: null,
};

function stateWords(session: SessionSummary): string {
  if (session.archived === true) return "Archived";
  if (session.onHold === true) return "On hold";
  if (isPaused(session)) return "Paused";
  switch (sessionState(session)) {
    case "needsYou":
      return attentionLabel(session.activity) ?? "Needs you";
    case "working":
      return "Working";
    case "waiting":
      return "Your turn";
    case "onOthers":
      return "Waiting on others";
    case null:
      return "Ended";
  }
}

/** What a session is doing, and where its work stands when the last comparison read that. */
export function sessionWords(session: SessionSummary, { result }: Pick<Comparison, "result">): string {
  const link = result?.links.find((l) => l.sessionId === session.id && l.link.taskId === session.taskLink?.taskId);
  const work = link?.work ? WORK_WORDS[link.work] : null;
  return work === null ? stateWords(session) : `${stateWords(session)} · ${work}`;
}
