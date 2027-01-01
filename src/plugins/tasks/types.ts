/** The shapes `core::tasks` sends. Times are RFC 3339 text. */

import type { TaskLink } from "../../lib/agentSessions";

/** Where a status sits in the flow of work. Rules use this and never the status's name. */
export type TaskStatusKind = "backlog" | "to_do" | "started" | "done" | "canceled";

export interface TaskStatus {
  id: string;
  name: string;
  color: string;
  kind: TaskStatusKind;
  /** False when the tracker sent a type the engine does not know, so `kind` is a guess. */
  recognized: boolean;
}

export type TaskPriority = "none" | "urgent" | "high" | "medium" | "low";

export interface Task {
  id: string;
  /** The key people use, such as `SHOP-142`. */
  key: string;
  title: string;
  status: TaskStatus;
  priority: TaskPriority;
  assignee: { id: string; name: string; is_me: boolean } | null;
  cycle: { id: string; name: string | null; number: number; is_current: boolean } | null;
  labels: string[];
  url: string;
  updated_at: string;
}

export interface TaskComment {
  id: string;
  author: string | null;
  /** Markdown that anyone in the tracker may have written. */
  body: string;
  created_at: string;
  parent_id: string | null;
}

export interface TaskDetail {
  task: Task;
  /** Markdown that anyone in the tracker may have written. */
  description: string;
  comments: TaskComment[];
  more_comments: boolean;
  fetched_at: string;
}

export interface TaskList {
  tasks: Task[];
  /** Whether the tracker has more open tasks than `tasks` holds. */
  more_open: boolean;
  /** The same for done and canceled tasks. */
  more_closed: boolean;
  fetched_at: string;
}

export type TaskErrorKind =
  | "invalid_key"
  | "key_refused"
  | "already_added"
  | "different_workspace"
  | "account_missing"
  | "account_damaged"
  | "secret_store"
  | "not_set_up"
  | "unreadable_settings"
  | "source_missing"
  | "not_found"
  | "no_access"
  | "rate_limited"
  | "unreachable"
  | "timed_out"
  | "bad_reply"
  | "failed";

/** Why a call failed. `message` is a sentence for the user. */
export interface TaskError {
  kind: TaskErrorKind;
  message: string;
  /** When to try again after a rate limit. */
  retry_at: string | null;
}

export interface NamedId {
  id: string;
  name: string;
}

/** Where a project's tasks come from. */
export interface TaskTracker {
  tracker: "linear";
  /** The id of an API key account. */
  account: string;
  project: NamedId;
}

/** An account that signs in with an API key. It never holds the key. */
export interface KeyAccount {
  id: string;
  label: string;
  workspace: NamedId;
  user: NamedId;
}

export interface KeyAccounts {
  accounts: KeyAccount[];
  /** Accounts whose record cannot be read. They can only be removed. */
  damaged: { id: string }[];
}

export interface LinearProjects {
  projects: NamedId[];
  more: boolean;
}

export interface RemovedKeyAccount {
  /** The names of the projects that need another account. */
  projects: string[];
  /** Why `projects` is not known. The key is gone anyway. */
  warning: string | null;
}

// ── Tasks and sessions compared ──────────────────────────────────────────────

/** What the engine needs to know about a task to compare it with its sessions. */
export interface TaskFacts {
  id: string;
  kind: TaskStatusKind;
  recognized: boolean;
  assignedToMe: boolean;
}

export type OutOfStepReason = "merged" | "no_session" | "session_open";

/** A task that disagrees with its sessions. */
export interface OutOfStep {
  taskId: string;
  reason: OutOfStepReason;
  /** The sessions that were merged, or that are open. Empty for `no_session`. */
  sessionIds: string[];
  /** For `merged`: the latest merge. Null when it is not known. */
  mergedAt: string | null;
}

/** Where a session's work stands. `unknown` is common, and never means merged. */
export type WorkState = "merged" | "unmerged" | "no_work" | "unknown";

export interface SessionTaskLink {
  sessionId: string;
  link: TaskLink;
  archived: boolean;
  /** Null when it was not read, because no rule needs it. */
  work: WorkState | null;
  mergedAt: string | null;
}

/** How tasks and a project's sessions compare. */
export interface TaskSessions {
  outOfStep: OutOfStep[];
  /** Every session with a link, archived ones included. */
  links: SessionTaskLink[];
  /** The ids of the sessions with no task that could have one. */
  withoutTask: string[];
}
