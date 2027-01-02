import { Undo2 } from "lucide-react";
import { FooterSelect } from "../../components/FooterSelect";
import { teamOf } from "./logic";
import { SMALL_BUTTON, StatusIcon } from "./parts";
import { changeStatus, isSameSource, undoChange, useLastStatusChange } from "./statusChanges";
import { isChanging, useProjectTasks } from "./tasksStore";
import type { Task } from "./types";

/**
 * A task's status, with a list of its own team's statuses to move it to. When
 * the list cannot be used it shows the status alone. `explain` then says why
 * under it. Without `explain` the reason is the tooltip.
 */
export function StatusPicker({ projectKey, task, explain = false }: { projectKey: string; task: Task; explain?: boolean }) {
  const { statuses } = useProjectTasks(projectKey);
  const found = teamOf(task, statuses);
  const icon = <StatusIcon status={task.status} />;
  if (found.team === null) {
    return (
      <span className="min-w-0">
        <span className="flex min-w-0 items-center gap-1.5" title={explain ? undefined : found.why}>
          {icon}
          <span className="truncate">{task.status.name}</span>
        </span>
        {explain && <span className="block text-[11px] text-text-muted">{found.why}</span>}
      </span>
    );
  }
  const { team } = found;
  return (
    <FooterSelect
      label={`Status of ${task.key}`}
      icon={icon}
      value={task.status.id}
      display={task.status.name}
      options={team.statuses.map(({ id, name, selectable }) => ({ value: id, label: name, disabled: !selectable && id !== task.status.id }))}
      disabled={isChanging(task.id)}
      // A cell or a pane would cut the list off.
      overPage
      className="-ml-1.5"
      onChange={(id) => {
        const to = team.statuses.find((status) => status.id === id);
        if (to !== undefined) void changeStatus(projectKey, task, to);
      }}
    />
  );
}

/** The user's last change of this task's status, with Undo. It stays after the message about it closed, and says so when Undo is no longer possible. */
export function LastStatusChange({ task }: { task: Task }) {
  const change = useLastStatusChange(task.id);
  useProjectTasks(change?.project ?? "");
  if (change === null || isChanging(task.id)) return null;
  const { from, to } = change;
  const still = task.status.id === to.id;
  const sameSource = isSameSource(change);
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-text-muted">
      <span className="min-w-0 break-words">
        You moved it from {from.name} to {to.name}.{!still && ` It is now ${task.status.name}, so this can no longer be undone.`}
        {still && !sameSource && " The Linear account or project changed since then, so this can no longer be undone."}
      </span>
      {still && sameSource && (
        <button type="button" className={SMALL_BUTTON} aria-label={`Undo the change of ${task.key}`} onClick={() => void undoChange(change)}>
          <Undo2 size={11} aria-hidden="true" />
          Undo
        </button>
      )}
    </div>
  );
}

/** Where the engine says a merged task goes, or null when that is not known or it is there. */
export function useMergedTarget(projectKey: string, task: Task) {
  const { statuses } = useProjectTasks(projectKey);
  const { team } = teamOf(task, statuses);
  const to = team?.statuses.find((status) => status.id === team.targets.merged && status.selectable) ?? null;
  return to?.id === task.status.id ? null : to;
}
