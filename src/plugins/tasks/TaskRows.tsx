import type { SessionSummary } from "../../lib/agentSessions";
import type { TaskGroup } from "./logic";
import { PriorityIcon, ROW_OFF, ROW_ON, SECTION_LABEL, StatusIcon } from "./parts";
import { hasWork, LinkToTask, LooseTitle, RowWork, useLooseSessions, type TaskWork } from "./SessionRows";
import type { TaskList } from "./types";

/** The List layout's column of tasks, in groups. A task has a second line only when its sessions give it something to say. */
export function TaskRows({
  groups,
  selected,
  onSelect,
  work,
}: {
  groups: readonly TaskGroup[];
  selected: string | null;
  onSelect: (id: string) => void;
  /** The project's sessions, or null while they are not known. */
  work: TaskWork | null;
}) {
  return (
    <>
      {groups.map(({ kind, title, tasks }) => (
        <section key={kind} aria-label={title} className="pt-3">
          <h2 className={`${SECTION_LABEL} px-3 pb-1 flex gap-1.5`}>
            {title}
            <span className="font-normal">{tasks.length}</span>
          </h2>
          {tasks.map((task) => (
            <div key={task.id} className={`px-3 py-1 ${task.id === selected ? ROW_ON : ROW_OFF}`}>
              <button
                type="button"
                aria-pressed={task.id === selected}
                title={task.title}
                onClick={() => onSelect(task.id)}
                className="w-full flex items-center gap-2 text-left text-[12px] leading-5 text-text-base"
              >
                <StatusIcon status={task.status} label={task.status.name} />
                <span className="shrink-0 text-[11px] text-text-muted tabular-nums">{task.key}</span>
                <span className="min-w-0 flex-1 truncate">{task.title}</span>
                {task.assignee !== null && !task.assignee.is_me && (
                  <span className="max-w-24 shrink-0 truncate text-[11px] text-text-muted">{task.assignee.name}</span>
                )}
                <PriorityIcon priority={task.priority} named />
              </button>
              {work !== null && hasWork(task, work) && (
                <div className="pl-[21px]">
                  <RowWork task={task} work={work} />
                </div>
              )}
            </div>
          ))}
        </section>
      ))}
    </>
  );
}

/** The List layout's sessions with no task, each with a way to link it. */
export function LooseRows({ loose, work, list }: { loose: readonly SessionSummary[]; work: TaskWork; list: TaskList }) {
  const { shown, more } = useLooseSessions(loose);
  if (loose.length === 0) return null;
  return (
    <section aria-label="Sessions with no task" className="pt-3">
      <h2 className={`${SECTION_LABEL} px-3 pb-1 flex gap-1.5`}>
        Sessions with no task
        <span className="font-normal">{loose.length}</span>
      </h2>
      {shown.map((session) => (
        <div key={session.id} className={`px-3 py-1 ${ROW_OFF}`}>
          <LooseTitle session={session} work={work} dot />
          <div className="pl-[21px]">
            <LinkToTask session={session} work={work} list={list} />
          </div>
        </div>
      ))}
      {more !== null && <div className="px-3 pt-1 pl-[33px]">{more}</div>}
    </section>
  );
}
