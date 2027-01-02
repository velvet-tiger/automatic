//! Changing a task's status: read, decide, write, and check.
//!
//! The tracker has no way to change a task only while it is as it was read,
//! and no way to send the same change twice safely. So every write follows a
//! read made right before it, goes out once, and is checked with another
//! read when its answer is lost. Nothing here sends a change again.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};

use tokio::sync::OwnedMutexGuard;

use super::linear::{LinearClient, Reached};
use super::status_rules::MoveReason;
use super::types::{TaskError, TaskStanding, TaskStatus};

/// Makes the changes of one task go one at a time in this copy of the app.
#[derive(Debug, Default)]
pub struct StatusLocks(Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl StatusLocks {
    /// Wait for the turn of task `task_id`. It ends when the result is
    /// dropped. Two keys can read one task, so the account does not matter.
    pub async fn hold(&self, task_id: &str) -> OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            locks.retain(|_, lock| Arc::strong_count(lock) > 1);
            Arc::clone(locks.entry(task_id.to_string()).or_default())
        };
        lock.lock_owned().await
    }
}

impl StatusLocks {
    /// Whether a change of this task runs or waits now.
    pub fn is_held(&self, task_id: &str) -> bool {
        let locks = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        locks.get(task_id).is_some_and(|lock| Arc::strong_count(lock) > 1)
    }
}

/// Why no change was tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    pub reason: MoveReason,
    /// The status the task would have got, when that was decided.
    pub to: Option<TaskStatus>,
}

impl From<MoveReason> for Stopped {
    fn from(reason: MoveReason) -> Self {
        Self { reason, to: None }
    }
}

/// What became of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusChange {
    /// The task was at `from` and is now at `to`.
    Done { from: TaskStatus, to: TaskStatus },
    /// Nothing was sent.
    Stopped { stopped: Stopped, now: TaskStatus },
    /// The task could not be read, so nothing was sent.
    Unread(TaskError),
    /// The change was refused or could not be sent.
    Failed { error: TaskError, from: TaskStatus, to: TaskStatus },
    /// The change may or may not have been made.
    Unconfirmed { from: TaskStatus, to: TaskStatus },
}

/// Read task `task_id`, ask `decide` for its new status, and set it. Hold the
/// task's lock ([`StatusLocks`]) around this. `before_write` runs between the
/// decision and the write, and stops the write by failing.
pub async fn change_status<F>(
    client: &LinearClient,
    account: &str,
    task_id: &str,
    decide: impl FnOnce(&TaskStanding) -> Result<TaskStatus, Stopped>,
    before_write: impl FnOnce(TaskStatus, TaskStatus) -> F,
) -> StatusChange
where
    F: Future<Output = Result<(), MoveReason>>,
{
    let standing = match client.task_standing(account, task_id).await {
        Ok(standing) => standing,
        Err(error) => return StatusChange::Unread(error),
    };
    let from = standing.status.clone();
    let to = match decide(&standing) {
        Ok(to) => to,
        Err(stopped) => return StatusChange::Stopped { stopped, now: from },
    };
    if let Err(reason) = before_write(from.clone(), to.clone()).await {
        return StatusChange::Stopped { stopped: Stopped { reason, to: Some(to) }, now: from };
    }
    let failed = match client.set_status(account, &standing, &to.id).await {
        Ok(()) => return StatusChange::Done { from, to },
        Err(failed) => failed,
    };
    if failed.reached == Reached::No {
        return StatusChange::Failed { error: failed.error, from, to };
    }
    // The answer does not say whether the change was made. The task does.
    match client.task_standing(account, task_id).await {
        Ok(now) if now.status.id == to.id => StatusChange::Done { from, to },
        Ok(_) if failed.reached == Reached::Answered => StatusChange::Failed { error: failed.error, from, to },
        _ => StatusChange::Unconfirmed { from, to },
    }
}
