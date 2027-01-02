import { useState, type MouseEvent } from "react";
import { ArrowDown, ArrowUp } from "lucide-react";
import { cycleLabel, nextSort, PRIORITY_LABEL, sortTasks, type TaskColumn, type TaskGroup, type TaskSort } from "./logic";
import type { SessionSummary } from "../../lib/agentSessions";
import { PriorityIcon, ROW_OFF, ROW_ON, SECTION_LABEL } from "./parts";
import { LinkToTask, LooseState, LooseTitle, RowWork, useLooseSessions, type TaskWork } from "./SessionRows";
import { StatusPicker } from "./StatusPicker";
import type { TaskList } from "./types";

/** A column with no `by` cannot be sorted. */
const COLUMNS: { by: TaskColumn | null; label: string; width: string }[] = [
  { by: "key", label: "Key", width: "w-[92px] pl-3" },
  { by: "title", label: "Task", width: "" },
  { by: "status", label: "Status", width: "w-[140px]" },
  { by: null, label: "Session", width: "w-[250px]" },
  { by: "priority", label: "Priority", width: "w-[104px]" },
  { by: "assignee", label: "Assignee", width: "w-[120px]" },
  { by: "cycle", label: "Cycle", width: "w-[100px]" },
];

/** A press on a control inside a row must not open the task too. */
function keepFromRow(e: MouseEvent) {
  if (e.target instanceof Element && e.target.closest("button, [role=listbox]") !== null) e.stopPropagation();
}

/** The Table layout: every task as a row, in groups. A press on a heading sorts inside each group. */
export function TaskTable({
  projectKey,
  groups,
  opened,
  onOpen,
  work,
  loose,
  list,
}: {
  projectKey: string;
  groups: readonly TaskGroup[];
  opened: string | null;
  onOpen: (id: string) => void;
  /** The project's sessions, or null while they are not known. */
  work: TaskWork | null;
  /** The sessions with no task. */
  loose: readonly SessionSummary[];
  list: TaskList;
}) {
  const [sort, setSort] = useState<TaskSort | null>(null);
  return (
    <table className="w-full min-w-[960px] table-fixed border-collapse text-[12px] text-text-base">
      <thead className="sticky top-0 z-10 bg-bg-base text-left text-[11px] text-text-muted shadow-[0_1px_0_var(--color-border-strong)] ui2:shadow-[0_1px_0_var(--color-line)]">
        <tr>
          {COLUMNS.map(({ by, label, width }) => (
            <th
              key={label}
              scope="col"
              aria-sort={sort !== null && sort.by === by ? (sort.down ? "descending" : "ascending") : undefined}
              className={`px-2 py-1.5 font-medium ${width}`}
            >
              {by === null ? (
                label
              ) : (
                <button type="button" className="flex items-center gap-1 hover:text-text-base" onClick={() => setSort(nextSort(sort, by))}>
                  {label}
                  {sort?.by === by && (sort.down ? <ArrowDown size={11} aria-hidden="true" /> : <ArrowUp size={11} aria-hidden="true" />)}
                </button>
              )}
            </th>
          ))}
        </tr>
      </thead>
      {groups.map(({ kind, title, tasks }) => (
        <tbody key={kind}>
          <tr>
            <th colSpan={COLUMNS.length} scope="colgroup" className={`${SECTION_LABEL} px-3 pt-4 pb-1 text-left`}>
              {title}
              <span className="ml-1.5 font-normal">{tasks.length}</span>
            </th>
          </tr>
          {sortTasks(tasks, sort).map((task) => (
            <tr
              key={task.id}
              onClick={() => onOpen(task.id)}
              className={`h-8 cursor-pointer border-b border-border-strong/20 ui2:border-line ${task.id === opened ? ROW_ON : ROW_OFF}`}
            >
              <td className="truncate pl-3 pr-2 text-[11px] text-text-muted tabular-nums">{task.key}</td>
              <td className="px-2">
                {/* The row opens the task. The button gives the keyboard a way in. */}
                <button type="button" data-task={task.id} className="block w-full truncate text-left" title={task.title}>
                  {task.title}
                </button>
              </td>
              <td className="px-2" onClick={keepFromRow}>
                <StatusPicker projectKey={projectKey} task={task} />
              </td>
              <td className="px-2" onClick={keepFromRow}>
                {work !== null && <RowWork task={task} work={work} />}
              </td>
              <td className="px-2">
                <span className="flex items-center gap-1.5">
                  <PriorityIcon priority={task.priority} />
                  {PRIORITY_LABEL[task.priority]}
                </span>
              </td>
              <td className="truncate px-2">{task.assignee?.name}</td>
              <td className="truncate px-2 text-text-muted">{cycleLabel(task)}</td>
            </tr>
          ))}
        </tbody>
      ))}
      {work !== null && loose.length > 0 && <LooseBody loose={loose} work={work} list={list} />}
    </table>
  );
}

/** The sessions with no task, as the table's last group. */
function LooseBody({ loose, work, list }: { loose: readonly SessionSummary[]; work: TaskWork; list: TaskList }) {
  const { shown, more } = useLooseSessions(loose);
  return (
    <tbody>
      <tr>
        <th colSpan={COLUMNS.length} scope="colgroup" className={`${SECTION_LABEL} px-3 pt-4 pb-1 text-left`}>
          Sessions with no task
          <span className="ml-1.5 font-normal">{loose.length}</span>
        </th>
      </tr>
      {shown.map((session) => (
        <tr key={session.id} className={`h-8 border-b border-border-strong/20 ui2:border-line align-top ${ROW_OFF}`}>
          <td />
          <td colSpan={2} className="px-2 py-1">
            <LooseTitle session={session} work={work} dot={false} />
          </td>
          <td className="px-2 py-1.5">
            <LooseState session={session} work={work} />
          </td>
          <td colSpan={3} className="px-2 py-1">
            <LinkToTask session={session} work={work} list={list} />
          </td>
        </tr>
      ))}
      {more !== null && (
        <tr>
          <td />
          <td colSpan={COLUMNS.length - 1} className="px-2 py-2">{more}</td>
        </tr>
      )}
    </tbody>
  );
}
