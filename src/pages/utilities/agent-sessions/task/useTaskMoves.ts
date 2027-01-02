import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT, type MergePress, type SessionEventPayload, type TaskLink } from "../../../../lib/agentSessions";
import { mergedRefresh } from "../../../../lib/mergedRefresh";
import { readSessionMoves } from "../../../../plugins/tasks/api";
import { projectTasks, readLinkedTask } from "../../../../plugins/tasks/tasksStore";
import type { ShownMove } from "../../../../plugins/tasks/types";
import { useMoveOffer, type MoveBox } from "../../../../plugins/tasks/useMoveOffer";

/** What an open session knows of the changes of its task's status. */
export interface TaskMoves {
  sessionId: string;
  link: TaskLink;
  /** The box beside Merge, or null while there is nothing to merge with one. */
  box: MoveBox | null;
  /** The changes of this task in this session, oldest first. */
  moves: readonly ShownMove[];
  /** Read `moves` again. */
  reload: () => Promise<void>;
}

const TaskMovesContext = createContext<TaskMoves | null>(null);
export const TaskMovesProvider = TaskMovesContext.Provider;

/** The open session's task changes. Null without a linked task, or while the Tasks plugin is off. */
export function useOptionalTaskMoves(): TaskMoves | null {
  return useContext(TaskMovesContext);
}

/** What goes with a message that asks the agent to merge. Undefined for a session without a task. */
export function mergePressOf(moves: TaskMoves | null): MergePress | undefined {
  if (moves === null) return undefined;
  const moveTask = moves.box?.moveTask;
  return moveTask === undefined ? {} : { moveTask };
}

const NO_MOVES: readonly ShownMove[] = [];

/**
 * Reads the changes of the session's task, and the box beside Merge while
 * `mergeable`. With `enabled` false, which is the Tasks plugin being off, it
 * reads nothing and returns null. `version` changes with the session's work.
 */
export function useTaskMoves({ sessionId, projectKey, link, enabled, mergeable, version }: {
  sessionId: string;
  projectKey: string;
  link: TaskLink | null;
  enabled: boolean;
  mergeable: boolean;
  version: string;
}): TaskMoves | null {
  // The session list is read again often, with equal links that are new objects.
  const linkKey = enabled && link !== null ? JSON.stringify(link) : null;
  const stable = useMemo(() => (linkKey === null ? null : (JSON.parse(linkKey) as TaskLink)), [linkKey]);
  const on = stable !== null;
  const taskId = stable?.taskId ?? null;
  const [all, setAll] = useState<readonly ShownMove[] | null>(null);
  const wanted = useRef(false);

  const reload = useMemo(
    () =>
      mergedRefresh(async () => {
        if (!wanted.current) return;
        try {
          const found = await readSessionMoves(sessionId);
          if (wanted.current) setAll(found);
        } catch (error: unknown) {
          console.warn("[tasks] could not read the session's task changes", error);
        }
      }),
    [sessionId],
  );
  useEffect(() => {
    if (!on) return;
    wanted.current = true;
    let unlisten: UnlistenFn | null = null;
    let subscribed = true;
    void reload();
    listen<SessionEventPayload>(AGENT_SESSION_EVENT, ({ payload }) => {
      const { type } = payload.event;
      // A press that waits can stop counting when a turn ends.
      if (payload.sessionId === sessionId && (type === "taskStatusUpdated" || type === "turnEnded")) void reload();
    }).then(
      (stop) => {
        if (!subscribed) return stop();
        unlisten = stop;
        // A change before this point sent no event here.
        void reload();
      },
      (error: unknown) => console.warn("[tasks] could not listen for task changes", error),
    );
    return () => {
      subscribed = false;
      wanted.current = false;
      unlisten?.();
      setAll(null);
    };
  }, [on, sessionId, reload]);

  const moves = useMemo(() => all?.filter((move) => move.link.taskId === taskId) ?? NO_MOVES, [all, taskId]);
  useReadAfterChange(projectKey, taskId, all === null ? null : moves);
  const box = useMoveOffer({ project: projectKey, sessionId, link: stable, trigger: "merge", enabled: on && mergeable, version: `${version} ${lastChange(moves)}` });
  return useMemo(() => (stable === null ? null : { sessionId, link: stable, box: mergeable ? box : null, moves, reload }), [sessionId, stable, box, mergeable, moves, reload]);
}

/** The last change that reached the tracker, or null. */
function newestChange(moves: readonly ShownMove[]): ShownMove | null {
  return moves.filter(({ step }) => step === "done" || step === "undone").reduce<ShownMove | null>((newest, move) => (newest === null || move.atMs >= newest.atMs ? move : newest), null);
}

/** {@link newestChange} as one text. Empty without one. */
function lastChange(moves: readonly ShownMove[]): string {
  const last = newestChange(moves);
  return last === null ? "" : `${last.id} ${last.step}`;
}

/** Reads the task again once a change of the session reached the tracker. What was there when the session opened is news only when the task was read before it. `moves` is null until they were read. */
function useReadAfterChange(projectKey: string, taskId: string | null, moves: readonly ShownMove[] | null): void {
  const change = moves === null ? null : lastChange(moves);
  const changedAt = moves === null ? null : (newestChange(moves)?.atMs ?? null);
  const seen = useRef<{ taskId: string | null; change: string } | null>(null);
  const read = useCallback((id: string) => void readLinkedTask(projectKey, id, { asked: false, changed: true }), [projectKey]);
  useEffect(() => {
    const before = seen.current;
    seen.current = change === null ? null : { taskId, change };
    if (taskId === null || !change) return;
    if (before !== null && before.taskId === taskId) {
      if (before.change !== change) read(taskId);
      return;
    }
    const readAt = projectTasks(projectKey).linked[taskId]?.detail?.fetched_at;
    if (readAt !== undefined && changedAt !== null && changedAt > Date.parse(readAt)) read(taskId);
  }, [projectKey, taskId, change, changedAt, read]);
}
