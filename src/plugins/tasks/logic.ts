/** The rules of the task screens. Nothing here reads or stores anything. */

import { relativeTime } from "../../pages/workspace/projects/helpers";
import { isTaskKey } from "./sessionLogic";
import type { KnownStatuses } from "./tasksStore";
import type { ProjectTeam, Task, TaskComment, TaskDetail, TaskErrorKind, TaskList, TaskPriority, TaskStatusKind } from "./types";

export type TaskView = "mine" | "cycle" | "open";

export const TASK_VIEWS: { value: TaskView; label: string }[] = [
  { value: "mine", label: "My tasks" },
  { value: "cycle", label: "Current cycle" },
  { value: "open", label: "All open" },
];

export interface TaskGroup {
  kind: TaskStatusKind | "out_of_step";
  title: string;
  tasks: Task[];
}

/** The groups in the order they show, with the kind of status each one holds. */
const GROUPS: readonly { kind: TaskStatusKind; title: string }[] = [
  { kind: "started", title: "In progress" },
  { kind: "to_do", title: "Up next" },
  { kind: "backlog", title: "Backlog" },
  { kind: "done", title: "Done" },
  { kind: "canceled", title: "Canceled" },
];

export const KIND_TITLES = Object.fromEntries(GROUPS.map(({ kind, title }) => [kind, title])) as Readonly<Record<TaskStatusKind, string>>;

const PRIORITY_RANK: Readonly<Record<TaskPriority, number>> = { urgent: 0, high: 1, medium: 2, low: 3, none: 4 };

export const PRIORITY_LABEL: Readonly<Record<TaskPriority, string>> = {
  urgent: "Urgent",
  high: "High",
  medium: "Medium",
  low: "Low",
  none: "No priority",
};

export function isFinished(task: Task): boolean {
  return task.status.kind === "done" || task.status.kind === "canceled";
}

/** Most cycles have no name, only a number. Null for a task in no cycle. */
export function cycleLabel(task: Task): string | null {
  return task.cycle === null ? null : (task.cycle.name ?? `Cycle ${task.cycle.number}`);
}

function inView(task: Task, view: TaskView): boolean {
  if (view === "mine") return task.assignee?.is_me === true;
  if (view === "cycle") return task.cycle?.is_current === true;
  return true;
}

/**
 * The tasks to show, grouped by the kind of their status, highest priority
 * first. A view holds open tasks only. While the user searches, the finished
 * tasks of the view that match show too, so a finished key can be found.
 * The tasks in `outOfStep` form a first group of their own, whatever the view:
 * only the search applies to them. Groups with no task are left out.
 */
export function taskGroups(
  tasks: readonly Task[],
  view: TaskView,
  search: string,
  outOfStep: { has: (id: string) => boolean } = new Set<string>(),
): TaskGroup[] {
  const found = tasks.filter((task) => matchesSearch(`${task.key} ${task.title}`, search)).sort(byPriority);
  const searching = search.trim() !== "";
  const shown = found.filter((task) => !outOfStep.has(task.id) && inView(task, view) && (searching || !isFinished(task)));
  const groups: TaskGroup[] = [
    { kind: "out_of_step", title: "Out of step", tasks: found.filter((task) => outOfStep.has(task.id)) },
    ...GROUPS.map((group) => ({ ...group, tasks: shown.filter((task) => task.status.kind === group.kind) })),
  ];
  return groups.filter((group) => group.tasks.length > 0);
}

/**
 * The tasks of the Board, highest priority first. Unlike the groups it holds
 * finished tasks too. Canceled ones show only while the user searches, or
 * when they are out of step. Those show whatever the view.
 */
export function boardTasks(tasks: readonly Task[], view: TaskView, search: string, outOfStep: { has: (id: string) => boolean }): Task[] {
  const canceled = search.trim() !== "";
  return tasks
    .filter((task) => matchesSearch(`${task.key} ${task.title}`, search))
    .filter((task) => outOfStep.has(task.id) || (inView(task, view) && (canceled || task.status.kind !== "canceled")))
    .sort(byPriority);
}

/**
 * The team whose statuses hold the one of `task`, or why it is not known.
 * The engine gives the order and the targets. Nothing is guessed from a name.
 */
export function teamOf(task: Task, { result, error }: KnownStatuses): { team: ProjectTeam; why: null } | { team: null; why: string } {
  const team = result?.teams.find((found) => found.statuses.some((status) => status.id === task.status.id));
  if (team !== undefined) return { team, why: null };
  if (result === null) return { team: null, why: error === null ? "Reading the team's statuses…" : `The status cannot be changed here. ${error.message}` };
  if (result.more) return { team: null, why: "This project has more teams than Automatic reads, so this task's status can only be changed in Linear." };
  return { team: null, why: "Automatic does not know this status's team. Refresh, or change it in Linear." };
}

/** Whether `text` holds what the user typed. An empty search matches all. */
export function matchesSearch(text: string, search: string): boolean {
  return text.toLowerCase().includes(search.trim().toLowerCase());
}

function byPriority(a: Task, b: Task): number {
  return PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority];
}

/** `list` with each task once, as its newest version. A task that changes status during a read can be in the answer twice. */
export function withUniqueTasks(list: TaskList): TaskList {
  const byId = new Map<string, Task>();
  for (const task of list.tasks) {
    const known = byId.get(task.id);
    if (known === undefined || Date.parse(task.updated_at) > Date.parse(known.updated_at)) byId.set(task.id, task);
  }
  return byId.size === list.tasks.length ? list : { ...list, tasks: [...byId.values()] };
}

/** The open tasks a session can be linked to that match the search: the user's own first, then by priority. */
export function tasksToLink(tasks: readonly Task[], search: string): Task[] {
  const others = (task: Task) => Number(task.assignee?.is_me !== true);
  return tasks
    .filter((task) => !isFinished(task) && isTaskKey(task.key) && matchesSearch(`${task.key} ${task.title}`, search))
    .sort((a, b) => others(a) - others(b) || byPriority(a, b));
}

/** Which tasks the list leaves out. The counts come from the list, because the caps belong to the engine. */
export function moreTasksNotices(list: TaskList, search: string, board = false): string[] {
  const finished = list.tasks.filter(isFinished).length;
  const open = list.tasks.length - finished;
  const notices: string[] = [];
  if (list.more_open) {
    notices.push(`Linear has more open tasks than the ${open} read here, so some may be missing.`);
  }
  if (list.more_closed && board) {
    notices.push(`Only the ${finished} most recently updated finished tasks are shown.`);
  } else if (list.more_closed && search.trim() !== "") {
    notices.push(`Only the ${finished} most recently updated finished tasks are searched.`);
  }
  return notices;
}

// ── The table ────────────────────────────────────────────────────────────────

export type TaskColumn = "key" | "title" | "status" | "priority" | "assignee" | "cycle";

export interface TaskSort {
  by: TaskColumn;
  down: boolean;
}

/** The sort after a press on the heading of `by`: up, then down, then none. */
export function nextSort(sort: TaskSort | null, by: TaskColumn): TaskSort | null {
  if (sort?.by !== by) return { by, down: false };
  return sort.down ? null : { by, down: true };
}

/** Compares two texts. A task without one goes last. */
function compareText(a: string | null | undefined, b: string | null | undefined): number {
  if (!a || !b) return Number(!a) - Number(!b);
  return a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
}

function compareBy(by: TaskColumn, a: Task, b: Task): number {
  switch (by) {
    case "key":
      return compareText(a.key, b.key);
    case "title":
      return compareText(a.title, b.title);
    // A group holds one kind, so only the names are left to compare.
    case "status":
      return compareText(a.status.name, b.status.name);
    case "priority":
      return PRIORITY_RANK[a.priority] - PRIORITY_RANK[b.priority];
    case "assignee":
      return compareText(a.assignee?.name, b.assignee?.name);
    case "cycle":
      return (a.cycle?.number ?? Infinity) === (b.cycle?.number ?? Infinity)
        ? 0
        : (a.cycle?.number ?? Infinity) - (b.cycle?.number ?? Infinity);
  }
}

/** `tasks` in the order of `sort`, or as they are without one. */
export function sortTasks(tasks: readonly Task[], sort: TaskSort | null): Task[] {
  if (sort === null) return [...tasks];
  return [...tasks].sort((a, b) => compareBy(sort.by, a, b) * (sort.down ? -1 : 1));
}

// ── The detail ───────────────────────────────────────────────────────────────

/** The newer of a list's row and a detail's task, by when each was read. */
export function newestTask(row: Task | null, list: TaskList | null, detail: TaskDetail | null): Task | null {
  if (detail === null) return row;
  if (row === null || list === null) return detail.task;
  return Date.parse(list.fetched_at) > Date.parse(detail.fetched_at) ? row : detail.task;
}

/** Each comment with its replies after it. A reply whose parent was not read stands alone. */
export function commentThreads(comments: readonly TaskComment[]): { comment: TaskComment; replies: TaskComment[] }[] {
  const read = new Set(comments.map((comment) => comment.id));
  return comments
    .filter((comment) => comment.parent_id === null || !read.has(comment.parent_id))
    .map((comment) => ({ comment, replies: comments.filter((reply) => reply.parent_id === comment.id) }));
}

/** How long ago `iso` was, for the middle of a sentence. */
export function age(iso: string): string {
  const text = relativeTime(iso);
  return text === "Yesterday" ? "yesterday" : text;
}

// ── Errors ───────────────────────────────────────────────────────────────────

export type NextStep = "retry" | "integrations" | "settings";

/**
 * The button beside a failed read, by the kind of failure. Null when only
 * waiting helps. Keys are managed in Integrations. `otherAccount` is whether
 * there is a saved account to choose in the task settings instead.
 */
export function nextStep(kind: TaskErrorKind, otherAccount: boolean): { step: NextStep; label: string } | null {
  switch (kind) {
    case "key_refused":
    case "no_access":
    case "account_damaged":
      return { step: "integrations", label: "Open Integrations" };
    case "account_missing":
      return otherAccount
        ? { step: "settings", label: "Choose account" }
        : { step: "integrations", label: "Open Integrations" };
    case "source_missing":
      return { step: "settings", label: "Choose project" };
    case "not_set_up":
    case "unreadable_settings":
      return { step: "settings", label: "Open settings" };
    case "rate_limited":
      return null;
    default:
      return { step: "retry", label: "Try again" };
  }
}
