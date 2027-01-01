import { useEffect } from "react";

/** A task to show, by its id, in the Tasks area of the project with the local_key `project`. */
export interface TaskRef {
  project: string;
  taskId: string;
}

/**
 * Asks to show one task in its project's Tasks area, from a screen that does
 * not hold that area, such as a session's Task panel. App listens and opens
 * the area. The area takes the request when it mounts, or at once when it
 * already shows. A newer request replaces an older one.
 */
let pending: TaskRef | null = null;
const listeners = new Set<(task: TaskRef) => void>();

export function requestShowTask(task: TaskRef): void {
  pending = task;
  for (const listener of [...listeners]) listener(task);
}

/** Call `listener` for each later request. Returns the unsubscribe function. */
export function onShowTaskRequested(listener: (task: TaskRef) => void): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** Calls `show` with the task asked for in `project`, once for each request. */
export function useTaskRequestedToShow(project: string, show: (taskId: string) => void): void {
  useEffect(() => {
    const take = () => {
      if (pending?.project !== project) return;
      const { taskId } = pending;
      pending = null;
      show(taskId);
    };
    take();
    return onShowTaskRequested(take);
  }, [project, show]);
}
