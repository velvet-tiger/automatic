/**
 * Changing a task's status by hand, and taking that back. In memory only: the
 * tracker holds the status.
 *
 * One change of a task runs at a time. Nothing here repeats a change by
 * itself: the engine reads first and refuses when the status is not the one
 * that was on screen.
 */

import { useSyncExternalStore } from "react";
import { setTaskStatus, toTaskError } from "./api";
import { changedMeanwhileWords, failedWords, movedWords, reasonWords, unconfirmedWords } from "./moveWords";
import { beginChange, compareSessions, confirmChange, dropChange, isChanging, noteFailure, noteKeyWorks, projectTasks, rateLimit, readAfterDoubt } from "./tasksStore";
import type { PickedStatus, Task, TaskStatus } from "./types";

/** A change the tracker confirmed. */
export interface HandChange {
  /** The project it was made in. */
  project: string;
  task: Task;
  from: TaskStatus;
  to: TaskStatus;
  /** The `source` of the project's tasks it was made with. */
  source: number;
}

/** What the last change of a task came to. `undo` is the change its button takes back. */
export interface StatusMessage {
  /** The task it is about. */
  taskId: string;
  text: string;
  failed: boolean;
  undo: HandChange | null;
}

interface State {
  /** One for each task at most, oldest first. */
  messages: readonly StatusMessage[];
  /** The last change by hand of each task, by task id. It outlives the message, so Undo does too. */
  last: ReadonlyMap<string, HandChange>;
}

let state: State = { messages: [], last: new Map() };
/** Goes up when everything is forgotten, so an answer that comes later changes nothing. */
let run = 0;
const subscribers = new Set<() => void>();

function set(patch: Partial<State>): void {
  state = { ...state, ...patch };
  for (const callback of subscribers) callback();
}

function remember(id: string, change: HandChange | null): void {
  const last = new Map(state.last);
  if (change === null) last.delete(id);
  else last.set(id, change);
  set({ last });
}

/** Say what came of the change of `task`. A failure of another task stays until the user closes it, so good news never hides it. */
function say({ id }: Task, text: string, failed = false, undo: HandChange | null = null): void {
  set({ messages: [...state.messages.filter((message) => message.failed && message.taskId !== id), { taskId: id, text, failed, undo }] });
}

/** Whether the project still reads its tasks as the account and user `change` was made with. */
export const isSameSource = (change: HandChange) => projectTasks(change.project).source === change.source;

/** Ends a reason from the engine, which is a sentence, inside one of ours. */
const withoutStop = (text: string) => text.trim().replace(/\.$/, "");

/** Send one change. Null when it failed, and `onError` has said why. */
async function send(project: string, task: Task, to: TaskStatus, shown: TaskStatus, onError: (why: string) => void): Promise<PickedStatus | null> {
  const limit = rateLimit(project);
  if (limit !== null) {
    onError(withoutStop(limit.message));
    return null;
  }
  const own = run;
  beginChange({ ...task, status: shown }, to);
  try {
    const picked = await setTaskStatus(project, task.id, to.id, shown.id);
    if (own !== run) return null;
    if (picked.outcome === "unconfirmed") {
      // Nobody knows which of the two it has, so the tracker is asked again.
      dropChange(task.id);
      void readAfterDoubt(project, task.id);
    } else {
      confirmChange(task.id, picked.outcome === "changed" ? picked.to : picked.now);
    }
    noteKeyWorks(project);
    if (projectTasks(project).comparison.result !== null) void compareSessions(project);
    return picked;
  } catch (raised: unknown) {
    if (own !== run) return null;
    const error = toTaskError(raised);
    dropChange(task.id);
    noteFailure(project, error);
    onError(withoutStop(error.message));
    return null;
  }
}

/**
 * Move `task` to `to`, from the status it has on screen. Does nothing while
 * another change of it runs. Never rejects: what came of it is the message.
 */
export async function changeStatus(project: string, task: Task, to: TaskStatus): Promise<void> {
  if (isChanging(task.id) || task.status.id === to.id) return;
  closeStatusMessage(task.id);
  const { source } = projectTasks(project);
  const picked = await send(project, task, to, task.status, (why) => say(task, failedWords("hand", task.key, why), true));
  if (picked === null) return;
  switch (picked.outcome) {
    case "changed": {
      const change = { project, task, from: picked.from, to: picked.to, source };
      remember(task.id, change);
      return say(task, movedWords(task.key, picked.from.name, picked.to.name), false, change);
    }
    case "unconfirmed":
      remember(task.id, null);
      return say(task, unconfirmedWords("hand", task.key, picked.to.name), true);
    case "unchanged":
      if (picked.reason === "alreadyThere") return say(task, `${task.key} is already ${picked.now.name} in Linear.`);
      if (picked.reason === "statusChanged") return say(task, changedMeanwhileWords(task.key, picked.now.name), true);
      return say(task, failedWords("hand", task.key, reasonWords(picked.reason)), true);
  }
}

/** Put back the status `change` replaced, while the task still has the one it set. A failure keeps the change, so the user can try again. */
export async function undoChange(change: HandChange): Promise<void> {
  const { project, task, from, to } = change;
  if (isChanging(task.id)) return;
  if (!isSameSource(change)) {
    remember(task.id, null);
    return say(task, `The Linear account or project changed since then, so the change of ${task.key} cannot be undone here.`, true);
  }
  closeStatusMessage(task.id);
  const picked = await send(project, task, from, to, (why) => say(task, `Could not undo: ${why}.`, true, change));
  if (picked === null) return;
  if (picked.outcome === "unconfirmed") return say(task, `Automatic could not confirm that ${task.key} moved back to ${from.name}.`, true, change);
  if (picked.outcome === "unchanged" && picked.reason !== "alreadyThere" && picked.reason !== "statusChanged") {
    return say(task, `Could not undo: ${reasonWords(picked.reason)}.`, true, change);
  }
  remember(task.id, null);
  if (picked.outcome === "unchanged" && picked.reason === "statusChanged") {
    return say(task, `${task.key} is now ${picked.now.name} in Linear, so the change cannot be undone.`, true);
  }
  say(task, `${task.key} is back in ${from.name}.`);
}

/** Say that `task` got another status while the user moved it. Nothing is sent. */
export function sayChangedMeanwhile(task: Task): void {
  say(task, changedMeanwhileWords(task.key, task.status.name), true);
}

/** Close the message about the task `id`. The change can still be undone from the task itself. */
export function closeStatusMessage(id: string): void {
  set({ messages: state.messages.filter((message) => message.taskId !== id) });
}

/** Forget every change, as when the plugin is turned off. An answer still to come is ignored. */
export function forgetStatusChanges(): void {
  run += 1;
  set({ messages: [], last: new Map() });
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

export function useStatusMessages(): readonly StatusMessage[] {
  return useSyncExternalStore(subscribe, () => state.messages);
}

/** The last change by hand of the task `id`, or null. */
export function useLastStatusChange(id: string): HandChange | null {
  return useSyncExternalStore(subscribe, () => state.last.get(id) ?? null);
}
