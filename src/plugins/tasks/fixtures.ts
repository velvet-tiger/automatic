import type { TaskLink } from "../../lib/agentSessions";
import type {
  KeyAccount,
  MoveOffer,
  ProjectStatuses,
  ProjectTeam,
  SessionTaskLink,
  ShownMove,
  StatusUpdates,
  Task,
  TaskComment,
  TaskDetail,
  TaskError,
  TaskErrorKind,
  TaskList,
  TaskSessions,
  TaskStatusKind,
  TaskTracker,
  TeamStatus,
} from "./types";

/** Names a team could choose. None of them says what kind the status is. */
export const STATUS_NAMES: Readonly<Record<TaskStatusKind, string>> = {
  backlog: "Someday",
  to_do: "Done talking",
  started: "Cooking",
  done: "In Progress no more",
  canceled: "Nope",
};

export function task(key: string, kind: TaskStatusKind = "started", over: Partial<Task> = {}): Task {
  return {
    id: `id-${key}`,
    key,
    title: `Title of ${key}`,
    status: { id: `s-${kind}`, name: STATUS_NAMES[kind], color: "#5E6AD2", kind, recognized: true },
    priority: "medium",
    assignee: { id: "sam", name: "Sam", is_me: true },
    cycle: { id: "c14", name: null, number: 14, is_current: true },
    labels: [],
    url: `https://linear.app/acme/issue/${key}`,
    updated_at: "2026-12-30T01:00:00Z",
    ...over,
  };
}

export function taskList(tasks: Task[], over: Partial<TaskList> = {}): TaskList {
  return { tasks, more_open: false, more_closed: false, fetched_at: new Date().toISOString(), ...over };
}

export function comment(id: string, over: Partial<TaskComment> = {}): TaskComment {
  return { id, author: "Ana", body: `Body of ${id}`, created_at: "2026-12-29T01:00:00Z", parent_id: null, ...over };
}

export function detailOf(from: Task, over: Partial<TaskDetail> = {}): TaskDetail {
  return {
    task: from,
    description: `Description of ${from.key}`,
    comments: [],
    more_comments: false,
    fetched_at: new Date().toISOString(),
    ...over,
  };
}

export function taskError(kind: TaskErrorKind, message = `Reason for ${kind}.`, retryAt: string | null = null): TaskError {
  return { kind, message, retry_at: retryAt };
}

export function keyAccount(id: string, label = "Acme", over: Partial<KeyAccount> = {}): KeyAccount {
  return { id, label, workspace: { id: "acme", name: "Acme" }, user: { id: "sam", name: "Sam" }, ...over };
}

export const TRACKER: TaskTracker = { tracker: "linear", account: "acc-1", project: { id: "p1", name: "Storefront" } };

/** A link to the task `key` of {@link task}, made with {@link TRACKER}. */
export function link(key: string, over: Partial<TaskLink> = {}): TaskLink {
  return { tracker: "linear", account: TRACKER.account, taskId: `id-${key}`, key, ...over };
}

export function sessionLink(sessionId: string, key: string, over: Partial<SessionTaskLink> = {}): SessionTaskLink {
  return { sessionId, link: link(key), archived: false, work: null, mergedAt: null, ...over };
}

export function taskSessions(over: Partial<TaskSessions> = {}): TaskSessions {
  return { outOfStep: [], links: [], withoutTask: [], ...over };
}

// ── Changing a status ────────────────────────────────────────────────────────

/** A status as {@link task} has it, or another one of the same kind with its own `id` and `name`. */
export function teamStatus(kind: TaskStatusKind, over: Partial<TeamStatus> = {}): TeamStatus {
  return { ...task("X-1", kind).status, order: 0, selectable: true, ...over };
}

/** A team with the statuses {@link task} uses, in the order of the work, and a second started one: "Tasting". */
export function team(over: Partial<ProjectTeam> = {}): ProjectTeam {
  const statuses = [
    teamStatus("backlog"),
    teamStatus("to_do"),
    teamStatus("started"),
    teamStatus("started", { id: "s-review", name: "Tasting" }),
    teamStatus("done"),
    teamStatus("canceled"),
  ].map((status, order) => ({ ...status, order }));
  return {
    id: "team-1",
    name: "Shop",
    statuses,
    targets: { default_start: "s-started", default_pull_request: "s-review", default_merge: "s-done", merged: "s-done" },
    ...over,
  };
}

export function projectStatuses(teams: ProjectTeam[] = [team()], over: Partial<ProjectStatuses> = {}): ProjectStatuses {
  return { teams, more: false, ...over };
}

export function statusUpdates(over: Partial<StatusUpdates> = {}): StatusUpdates {
  return { mode: "offer", on_start: { to: "default" }, on_pull_request: { to: "default" }, on_merge: { to: "default" }, since: null, ...over };
}

/** An offer to move a started task to done, with its box ticked. */
export function moveOffer(over: Partial<MoveOffer> = {}): MoveOffer {
  return {
    show: true,
    mode: "offer",
    from: task("X-1").status,
    to: task("X-1", "done").status,
    ticked: true,
    reason: null,
    moveTask: { taskId: "id-SHOP-142", statusId: "s-done", evenIfOthersOpen: false },
    ...over,
  };
}

export function shownMove(over: Partial<ShownMove> = {}): ShownMove {
  return {
    id: "move-1",
    trigger: "merge",
    link: link("SHOP-142"),
    step: "done",
    from: { id: "s-started", name: STATUS_NAMES.started },
    to: { id: "s-done", name: STATUS_NAMES.done },
    atMs: 1_000,
    canRetry: false,
    canUndo: false,
    canAnswer: false,
    isWaiting: false,
    ...over,
  };
}
