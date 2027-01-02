//! A project's tasks, read live from the tracker that holds them, and the
//! one change Automatic makes to them: their status.
//!
//! - `types` is the one shape every tracker's tasks are turned into.
//! - `settings` is which tracker a project uses, on this machine only.
//! - `linear` reads Linear.
//! - `link` is the task a session works on.
//! - `out_of_step` says where tasks and their sessions disagree.
//! - `status_rules` says which status an event moves a task to, and when not.
//! - `status_change` makes that change: read, decide, write, and check.
//! - `agent_text` is a task as an agent reads it, marked as data.
//!
//! The tracker stays the source of truth: nothing here stores a task. Only
//! `status_change` writes to the tracker. A read that fails is always an error, never
//! an empty list. This module has no dependency on the app shell, so another
//! crate can carry it.

mod agent_text;
pub mod linear;
mod link;
mod out_of_step;
mod settings;
mod status_change;
mod status_rules;
mod types;

pub use agent_text::task_for_agent;
pub use link::TaskLink;
pub use out_of_step::{
    holds_back, out_of_step, LinkedSession, OutOfStep, OutOfStepReason, SessionWork, TaskFacts, WorkState,
};
pub use settings::{
    projects_using_account, read_status_updates, read_task_tracker, save_status_updates,
    save_task_tracker, EventTarget, LinearProject, StatusUpdateMode, StatusUpdates,
    StoredTaskTracker, TaskTracker,
};
pub use status_change::{change_status, StatusChange, StatusLocks, Stopped};
pub use status_rules::{check_event_move, check_picked, target_of, targets_of, MoveReason, MoveTrigger};
pub use types::{
    ProjectStatuses, ProjectTeam, TaskStanding, TeamStatus, TeamStatuses, TeamTargets,
    Task, TaskAssignee, TaskComment, TaskCycle, TaskDetail, TaskError, TaskErrorKind, TaskList,
    TaskPriority, TaskStatus, TaskStatusKind,
};

use linear::LinearClient;

/// The tasks of the project with identifier `ident`, from its tracker.
pub async fn list_project_tasks(client: &LinearClient, ident: &str) -> Result<TaskList, TaskError> {
    let TaskTracker::Linear { account, project } = chosen_tracker(ident)?;
    client.list_tasks(&account, &project.id).await
}

/// One task, with its description and comments, read with the account the
/// project with identifier `ident` uses.
pub async fn read_project_task(
    client: &LinearClient,
    ident: &str,
    task_id: &str,
) -> Result<TaskDetail, TaskError> {
    let TaskTracker::Linear { account, .. } = chosen_tracker(ident)?;
    client.read_task(&account, task_id).await
}

/// The statuses of every team with tasks in the tracker's project of `ident`,
/// with where the project's settings move them. Settings for status changes
/// that cannot be read do not hide the statuses: they are needed to choose again.
pub async fn project_statuses(client: &LinearClient, ident: &str) -> Result<ProjectStatuses, TaskError> {
    let TaskTracker::Linear { account, project } = chosen_tracker(ident)?;
    let (teams, more) = client.project_statuses(&account, &project.id).await?;
    let updates = match read_status_updates(ident) {
        Ok(found) => found.map(|(_, updates)| updates),
        Err(error) if error.kind == TaskErrorKind::UnreadableSettings => None,
        Err(error) => return Err(error),
    };
    let with_targets = |team| ProjectTeam { targets: targets_of(&team, updates.as_ref()), team };
    Ok(ProjectStatuses { teams: teams.into_iter().map(with_targets).collect(), more })
}

pub fn chosen_tracker(ident: &str) -> Result<TaskTracker, TaskError> {
    read_task_tracker(ident)?.ok_or_else(not_set_up)
}

fn not_set_up() -> TaskError {
    TaskError::new(TaskErrorKind::NotSetUp, "This project has no task tracker yet.")
}

#[cfg(test)]
mod tests;
