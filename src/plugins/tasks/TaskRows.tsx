import type { TaskGroup } from "./logic";
import { PriorityIcon, ROW_OFF, ROW_ON, SECTION_LABEL, StatusIcon } from "./parts";

/** The List layout's column of tasks, one line each, in groups. */
export function TaskRows({
  groups,
  selected,
  onSelect,
}: {
  groups: readonly TaskGroup[];
  selected: string | null;
  onSelect: (id: string) => void;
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
            <button
              key={task.id}
              type="button"
              aria-pressed={task.id === selected}
              title={task.title}
              onClick={() => onSelect(task.id)}
              className={`w-full px-3 py-1 flex items-center gap-2 text-left text-[12px] leading-5 text-text-base ${
                task.id === selected ? ROW_ON : ROW_OFF
              }`}
            >
              <StatusIcon status={task.status} label={task.status.name} />
              <span className="shrink-0 text-[11px] text-text-muted tabular-nums">{task.key}</span>
              <span className="min-w-0 flex-1 truncate">{task.title}</span>
              {task.assignee !== null && !task.assignee.is_me && (
                <span className="max-w-24 shrink-0 truncate text-[11px] text-text-muted">{task.assignee.name}</span>
              )}
              <PriorityIcon priority={task.priority} named />
            </button>
          ))}
        </section>
      ))}
    </>
  );
}
