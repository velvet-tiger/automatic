import type { TaskLink } from "../../lib/agentSessions";
import type {
  KeyAccount,
  SessionTaskLink,
  Task,
  TaskComment,
  TaskDetail,
  TaskError,
  TaskErrorKind,
  TaskList,
  TaskSessions,
  TaskStatusKind,
  TaskTracker,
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
