import { useState } from "react";
import { Search } from "lucide-react";
import { tasksToLink } from "./logic";
import { BOX, StatusIcon } from "./parts";
import type { Task, TaskList } from "./types";

/** The project's open tasks, to link a session to one. `exclude` is the task it is linked to now. */
export function TaskPicker({
  list,
  exclude = null,
  busy,
  onPick,
}: {
  list: TaskList;
  exclude?: string | null;
  busy: boolean;
  onPick: (task: Task) => void;
}) {
  const [search, setSearch] = useState("");
  const open = tasksToLink(list.tasks, "").filter((task) => task.id !== exclude);
  const found = tasksToLink(open, search);
  return (
    <div className={`${BOX} mt-1 p-1 text-[12px]`}>
      <label className="flex items-center gap-1.5 px-2 py-1 text-text-muted">
        <Search size={12} className="shrink-0" aria-hidden="true" />
        <input
          type="search"
          aria-label="Find a task to link"
          placeholder="Find a task"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          className="w-full min-w-0 bg-transparent text-text-base outline-hidden placeholder:text-text-muted"
        />
      </label>
      {found.length === 0 && (
        <p className="px-2 py-1 text-[11px] text-text-muted">{open.length === 0 ? "No open tasks to link to." : "No task matches."}</p>
      )}
      {found.length > 0 && (
        <ul aria-label="Open tasks" className="max-h-52 overflow-y-auto custom-scrollbar">
          {found.map((task) => (
            <li key={task.id}>
              <button
                type="button"
                disabled={busy}
                title={task.title}
                aria-label={`Link to ${task.key} ${task.title}`}
                onClick={() => onPick(task)}
                className="flex w-full items-center gap-2 rounded-[5px] px-2 py-1 text-left text-text-base hover:bg-surface-hover ui2:hover:bg-hovered disabled:opacity-40"
              >
                <StatusIcon status={task.status} />
                <span className="shrink-0 text-[11px] text-text-muted tabular-nums">{task.key}</span>
                <span className="min-w-0 truncate">{task.title}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {list.more_open && <p className="px-2 py-1 text-[11px] text-text-muted">Linear has more open tasks than are listed here.</p>}
    </div>
  );
}
