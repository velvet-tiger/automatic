/** The task commands, with every failure as a `TaskError`. */

import { invoke } from "@tauri-apps/api/core";
import type { TaskLink, TaskMoveTrigger } from "../../lib/agentSessions";
import type {
  KeyAccount,
  KeyAccounts,
  LinearProjects,
  MoveOffer,
  PickedStatus,
  ProjectStatuses,
  RemovedKeyAccount,
  ShownMove,
  StatusUpdates,
  TaskDetail,
  TaskError,
  TaskErrorKind,
  TaskFacts,
  TaskList,
  TaskSessions,
  TaskTracker,
} from "./types";

const ERROR_KINDS: Readonly<Record<TaskErrorKind, true>> = {
  invalid_key: true,
  key_refused: true,
  already_added: true,
  different_workspace: true,
  account_missing: true,
  account_damaged: true,
  secret_store: true,
  not_set_up: true,
  unreadable_settings: true,
  source_missing: true,
  not_found: true,
  no_access: true,
  rate_limited: true,
  unreachable: true,
  timed_out: true,
  bad_reply: true,
  failed: true,
};

/**
 * `error` as a `TaskError`. Anything else, such as Tauri's own text about a
 * wrong argument, could repeat an API key. It becomes a fixed sentence and is
 * not logged.
 */
export function toTaskError(error: unknown): TaskError {
  if (typeof error === "object" && error !== null && "kind" in error && "message" in error) {
    const { kind, message } = error;
    if (typeof kind === "string" && Object.prototype.hasOwnProperty.call(ERROR_KINDS, kind) && typeof message === "string") {
      const retryAt = "retry_at" in error && typeof error.retry_at === "string" ? error.retry_at : null;
      return { kind: kind as TaskErrorKind, message, retry_at: retryAt };
    }
  }
  return { kind: "failed", message: "Something went wrong. Try again.", retry_at: null };
}

/** Calls `command`. Rejects only with a `TaskError`. */
async function call<T>(command: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error: unknown) {
    throw toTaskError(error);
  }
}

export const listKeyAccounts = () => call<KeyAccounts>("list_linear_key_accounts", {});
export const addKey = (apiKey: string) => call<KeyAccount>("add_linear_api_key", { apiKey, label: null });
export const replaceKey = (accountId: string, apiKey: string) =>
  call<KeyAccount>("replace_linear_api_key", { accountId, apiKey });
export const removeKey = (accountId: string) => call<RemovedKeyAccount>("remove_linear_api_key", { accountId });
export const listLinearProjects = (accountId: string, search: string) =>
  call<LinearProjects>("list_linear_projects", { accountId, search: search.trim() === "" ? null : search });
export const readTracker = (project: string) => call<TaskTracker | null>("read_project_task_tracker", { project });
export const writeTracker = (project: string, tracker: TaskTracker | null) =>
  call<void>("save_project_task_tracker", { project, tracker });
export const listTasks = (project: string) => call<TaskList>("list_project_tasks", { project });
export const readTask = (project: string, taskId: string) => call<TaskDetail>("read_project_task", { project, taskId });
/** Compare `tasks`, read with `account`, with the project's sessions. Reads git, so it can take a while. */
export const compareTasks = (project: string, account: string, tasks: readonly TaskFacts[]) =>
  call<TaskSessions>("project_task_sessions", { project, account, tasks });

/** Link a session to a task in place of any other, or unlink it with null. Rejects with the engine's sentence. */
export const setSessionTask = (sessionId: string, taskLink: TaskLink | null) =>
  invoke<void>("agent_session_set_task", { sessionId, taskLink });

// ── Changing a status ────────────────────────────────────────────────────────

const badReply = (): TaskError => ({ kind: "bad_reply", message: "Automatic could not read the team's statuses.", retry_at: null });

/** The statuses of each team in the project's tracker project. Reads the tracker. */
export async function readProjectStatuses(project: string): Promise<ProjectStatuses> {
  const found = await call<ProjectStatuses | undefined>("project_task_statuses", { project });
  if (!Array.isArray(found?.teams)) throw badReply();
  return found;
}

/** Null without a tracker. Rejects with `unreadable_settings` when this version cannot use what is saved. */
export const readStatusSettings = (project: string) => call<StatusUpdates | null>("read_task_status_settings", { project });
export const saveStatusSettings = (project: string, settings: StatusUpdates) =>
  call<StatusUpdates>("save_task_status_settings", { project, settings });
/** `shownStatusId` is the status on screen: when the task has another by now, nothing changes. */
export const setTaskStatus = (project: string, taskId: string, statusId: string, shownStatusId: string) =>
  call<PickedStatus>("set_task_status", { project, taskId, statusId, shownStatusId });
/** What the box beside a button needs, or null when the button changes no status. Reads the tracker and git. */
export const readMoveOffer = async (project: string, sessionId: string | null, taskLink: TaskLink, trigger: TaskMoveTrigger) =>
  (await call<MoveOffer | null | undefined>("task_move_offer", { project, sessionId, taskLink, trigger })) ?? null;

/** The changes of the status of a session's task, in the order they began. Reads the transcript only. */
export async function readSessionMoves(sessionId: string): Promise<ShownMove[]> {
  const found = await invoke<ShownMove[] | undefined>("session_task_moves", { sessionId });
  if (!Array.isArray(found)) throw new Error("The session's task changes are not a list.");
  return found;
}

/** These three reject with the code of a reason. What came of one is a later step of the change. */
export const answerMove = (sessionId: string, moveId: string, accept: boolean) =>
  invoke<void>("answer_task_move_offer", { sessionId, moveId, accept });
export const retryMove = (sessionId: string, moveId: string) => invoke<void>("retry_task_move", { sessionId, moveId });
export const undoMove = (sessionId: string, moveId: string) => invoke<void>("undo_task_move", { sessionId, moveId });
