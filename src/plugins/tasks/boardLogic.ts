/** Where each task sits on the Board, and where it can be dropped. Nothing here reads or stores anything. */

import { KIND_TITLES, teamOf } from "./logic";
import type { KnownStatuses } from "./tasksStore";
import type { Task, TaskStatusKind, TeamStatus } from "./types";

export interface BoardColumn {
  /** Unique on the Board: two rows can have columns for the same kind. */
  id: string;
  title: string;
  kind: TaskStatusKind;
  /** The status a card dropped here moves to, or null when nothing can be dropped here. */
  status: TeamStatus | null;
  tasks: Task[];
}

/** One team's columns. Cards move inside their own row only. */
export interface BoardRow {
  id: string;
  /** Null while the Board has one row, which needs no name. */
  title: string | null;
  /** Why no card of this row can be moved, or null. */
  why: string | null;
  columns: BoardColumn[];
}

const KINDS: readonly TaskStatusKind[] = ["backlog", "to_do", "started", "done", "canceled"];
const OTHER_ROW = "other";

/** Empty ones of these take room and say nothing. */
const isShown = ({ kind, tasks }: BoardColumn) => tasks.length > 0 || (kind !== "backlog" && kind !== "canceled");

/**
 * `tasks` as rows of columns: one row for each team, with its statuses in
 * their own order. Tasks whose team is not known come last, by the kind of
 * their status, and cannot be moved. With several teams, one without a task
 * here gets no row.
 */
export function boardRows(tasks: readonly Task[], statuses: KnownStatuses): BoardRow[] {
  const teams = statuses.result?.teams ?? [];
  const rows: BoardRow[] = teams.map((team) => ({
    id: team.id,
    title: team.name,
    why: null,
    columns: team.statuses.map((status) => ({
      id: `${team.id} ${status.id}`,
      title: status.name,
      kind: status.kind,
      status: status.selectable ? status : null,
      tasks: tasks.filter((task) => task.status.id === status.id),
    })),
  }));
  const others = tasks.filter((task) => teamOf(task, statuses).team === null);
  const used = rows.filter((row) => teams.length === 1 || row.columns.some((column) => column.tasks.length > 0));
  if (others.length > 0 || used.length === 0) {
    const first = others[0];
    used.push({
      id: OTHER_ROW,
      title: "Other tasks",
      why: first === undefined ? null : teamOf(first, statuses).why,
      columns: KINDS.map((kind) => ({
        id: `${OTHER_ROW} ${kind}`,
        title: KIND_TITLES[kind],
        kind,
        status: null,
        tasks: others.filter((task) => task.status.kind === kind),
      })),
    });
  }
  return used.map((row) => ({ ...row, title: used.length === 1 ? null : row.title, columns: row.columns.filter(isShown) }));
}

/** The status a card of `task` dropped on the column `columnId` moves to. Null when it must stay where it is. */
export function dropTarget(rows: readonly BoardRow[], task: Task, columnId: string | null): TeamStatus | null {
  const row = rows.find((found) => found.columns.some((column) => column.tasks.some((shown) => shown.id === task.id)));
  const status = row?.columns.find((column) => column.id === columnId)?.status ?? null;
  return status === null || status.id === task.status.id ? null : status;
}
