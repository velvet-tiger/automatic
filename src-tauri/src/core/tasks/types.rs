//! The task shape every tracker is turned into, and why a read failed.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::core::integrations::ApiKeyError;

/// Where a status sits in the flow of work. Rules use this and never the
/// status's name, because teams rename statuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatusKind {
    Backlog,
    ToDo,
    Started,
    Done,
    Canceled,
}

/// A status as the team named it, with the kind rules use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskStatus {
    pub id: String,
    pub name: String,
    pub color: String,
    pub kind: TaskStatusKind,
    /// `false` when the tracker sent a type this version does not know. `kind`
    /// is then a guess that keeps the task in view, so nothing may write to
    /// the tracker because of it.
    pub recognized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    None,
    Urgent,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskAssignee {
    pub id: String,
    pub name: String,
    /// Whether this is the user whose account read the task.
    pub is_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskCycle {
    pub id: String,
    /// Most cycles have no name, only a number.
    pub name: Option<String>,
    pub number: u32,
    pub is_current: bool,
}

/// A task as the lists show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Task {
    pub id: String,
    /// The key people use, such as `SHOP-142`.
    pub key: String,
    pub title: String,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub assignee: Option<TaskAssignee>,
    pub cycle: Option<TaskCycle>,
    pub labels: Vec<String>,
    pub url: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskComment {
    pub id: String,
    /// `None` when the tracker does not say who wrote it.
    pub author: Option<String>,
    /// Markdown that anyone in the tracker may have written.
    pub body: String,
    pub created_at: DateTime<Utc>,
    /// The comment this one replies to.
    pub parent_id: Option<String>,
}

/// One task with everything its detail view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskDetail {
    pub task: Task,
    /// Markdown that anyone in the tracker may have written.
    pub description: String,
    /// The newest comments, oldest first.
    pub comments: Vec<TaskComment>,
    /// Whether the task has older comments than `comments` holds.
    pub more_comments: bool,
    pub fetched_at: DateTime<Utc>,
}

/// A project's tasks, most recently updated first: the open ones, then the
/// done and canceled ones. Each part is capped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskList {
    pub tasks: Vec<Task>,
    /// Whether the tracker has more open tasks than `tasks` holds.
    pub more_open: bool,
    /// The same for done and canceled tasks.
    pub more_closed: bool,
    /// When the tracker answered, so a screen that keeps this list after a
    /// failed read can show its age.
    pub fetched_at: DateTime<Utc>,
}

/// Why something failed, so a screen can offer the right next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskErrorKind {
    /// The text cannot be an API key.
    InvalidKey,
    /// The tracker did not accept the key. Ask for a new one.
    KeyRefused,
    /// The same user and workspace already have an account.
    AlreadyAdded,
    /// A replacement key is for another workspace.
    DifferentWorkspace,
    /// The account was removed. Ask for another one.
    AccountMissing,
    /// The account's record cannot be read. Offer to remove the account.
    AccountDamaged,
    /// The system secret store could not be used.
    SecretStore,
    /// The project has no tracker.
    NotSetUp,
    /// The project's tracker settings are not ones this version can use.
    UnreadableSettings,
    /// The tracker's project is gone, or the key cannot see it.
    SourceMissing,
    /// The task is gone, or the key cannot see it.
    NotFound,
    /// The key works but may not read this.
    NoAccess,
    /// Too many requests. Nothing is sent until `retry_at`.
    RateLimited,
    Unreachable,
    TimedOut,
    /// The tracker's answer could not be read.
    BadReply,
    Failed,
}

/// Why a call failed. `message` is a sentence for the user. It never quotes
/// the tracker's reply, which could repeat what was sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskError {
    pub kind: TaskErrorKind,
    pub message: String,
    /// When to try again after a rate limit.
    pub retry_at: Option<DateTime<Utc>>,
}

impl TaskError {
    pub(crate) fn new(kind: TaskErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into(), retry_at: None }
    }

    /// Something on this machine failed, such as a file that cannot be read.
    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self::new(TaskErrorKind::Failed, message)
    }
}

impl From<ApiKeyError> for TaskError {
    fn from(error: ApiKeyError) -> Self {
        let kind = match &error {
            ApiKeyError::Invalid => TaskErrorKind::InvalidKey,
            ApiKeyError::AlreadyAdded { .. } => TaskErrorKind::AlreadyAdded,
            ApiKeyError::DifferentWorkspace { .. } => TaskErrorKind::DifferentWorkspace,
            ApiKeyError::AccountMissing => TaskErrorKind::AccountMissing,
            ApiKeyError::Damaged => TaskErrorKind::AccountDamaged,
            // The account is there and only needs a key again.
            ApiKeyError::KeyMissing => TaskErrorKind::KeyRefused,
            ApiKeyError::SecretStore(_) => TaskErrorKind::SecretStore,
            ApiKeyError::Label(_) | ApiKeyError::Record(_) => TaskErrorKind::Failed,
        };
        Self::new(kind, error.to_string())
    }
}
