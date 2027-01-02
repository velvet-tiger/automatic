import { ListChecks, X } from "lucide-react";
import type { TaskLink } from "../../lib/agentSessions";
import { BOX, ICON_BUTTON, StatusIcon } from "./parts";
import { MoveBoxRow } from "./MoveBoxRow";
import { useProjectTasks } from "./tasksStore";
import type { MoveBox } from "./useMoveOffer";

/**
 * The task a new session starts from, above its message box. The title comes
 * from what the Tasks area read, and is never part of the message.
 */
export function DraftTask({ projectKey, link, disabled, box, onRemove }: {
  projectKey: string;
  link: TaskLink;
  disabled: boolean;
  /** The box that moves the task when the session starts. */
  box: MoveBox;
  onRemove: () => void;
}) {
  const { list, open } = useProjectTasks(projectKey);
  const shown = open?.detail?.task;
  const task = list?.tasks.find((t) => t.id === link.taskId) ?? (shown?.id === link.taskId ? shown : undefined);
  return (
    <div role="group" aria-label="Task for this session" className={`${BOX} mb-2 px-3 py-1.5 text-left text-[12px]`}>
      <div className="flex items-center gap-2">
      {task ? <StatusIcon status={task.status} label={task.status.name} /> : <ListChecks size={13} className="shrink-0 text-text-muted" aria-hidden="true" />}
      <span className="shrink-0 text-text-muted">{link.key}</span>
      <span className="min-w-0 flex-1 truncate text-text-base" title={task?.title}>{task?.title}</span>
      <button type="button" className={ICON_BUTTON} aria-label="Start without this task" title="Start without this task" disabled={disabled} onClick={onRemove}>
        <X size={13} />
      </button>
      </div>
      <MoveBoxRow box={box} trigger="start" taskKey={link.key} disabled={disabled} className="pb-1 pl-[21px]" />
    </div>
  );
}
