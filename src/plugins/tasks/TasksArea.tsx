import { useEffect, useState } from "react";
import { BUTTON } from "./parts";
import { TaskSetup } from "./TaskSetup";
import { TasksView } from "./TasksView";
import { loadTracker, useProjectTasks } from "./tasksStore";

/** A project's Tasks area: its tasks, or the setup screen while no tracker is chosen. */
export default function TasksArea({
  projectKey,
  projectName,
  onOpenIntegrations,
}: {
  projectKey: string;
  projectName: string;
  /** Shows where Linear API keys are managed. */
  onOpenIntegrations: () => void;
}) {
  const { tracker } = useProjectTasks(projectKey);
  const [editing, setEditing] = useState(false);
  useEffect(() => void loadTracker(projectKey), [projectKey]);

  if (tracker.status === "loading") {
    return <p className="p-6 text-[13px] text-text-muted">Loading tasks…</p>;
  }
  if (tracker.status === "failed" && tracker.error.kind !== "unreadable_settings") {
    return (
      <div role="alert" className="space-y-3 p-6 text-[13px] text-text-base">
        <p>{tracker.error.message}</p>
        <button type="button" className={BUTTON} onClick={() => void loadTracker(projectKey)}>
          Try again
        </button>
      </div>
    );
  }
  const chosen = tracker.status === "chosen" ? tracker.tracker : null;
  if (chosen === null || editing) {
    return (
      <TaskSetup
        projectKey={projectKey}
        projectName={projectName}
        tracker={chosen}
        problem={tracker.status === "failed" ? tracker.error : null}
        onDone={editing ? () => setEditing(false) : undefined}
        onOpenIntegrations={onOpenIntegrations}
      />
    );
  }
  return (
    <TasksView
      // Another tracker starts with nothing selected.
      key={`${chosen.account} ${chosen.project.id}`}
      projectKey={projectKey}
      tracker={chosen}
      onOpenSettings={() => setEditing(true)}
      onOpenIntegrations={onOpenIntegrations}
    />
  );
}
