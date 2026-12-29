//! Which tracker holds a project's tasks.
//!
//! Stored only in this machine's registry pointer, as
//! `Project::local_task_tracker`, so a repository can neither choose an
//! account nor see which one is used.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::{TaskError, TaskErrorKind};
use crate::core::integrations::read_key_account;
use crate::core::{projects_with_task_tracker, store_task_tracker, stored_task_tracker};

/// Where a project's tasks are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tracker", rename_all = "snake_case")]
pub enum TaskTracker {
    Linear {
        /// The id of an API key account.
        account: String,
        project: LinearProject,
    },
}

/// A Linear project. The name is the one it had when the user chose it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearProject {
    pub id: String,
    pub name: String,
}

/// The settings as the registry pointer holds them. A later version may write
/// fields or a tracker this one does not know. The text is kept whole, so it
/// neither stops the project from loading nor gets lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StoredTaskTracker(Value);

impl StoredTaskTracker {
    /// The value of a pointer field. `None` when there is nothing in it.
    pub(crate) fn of_value(value: Option<&Value>) -> Option<Self> {
        value.filter(|value| !value.is_null()).cloned().map(Self)
    }

    pub(crate) fn to_value(&self) -> Value {
        self.0.clone()
    }

    fn read(&self) -> Result<TaskTracker, TaskError> {
        // The cause is left out: it would quote the settings.
        TaskTracker::deserialize(&self.0).map_err(|_| {
            TaskError::new(
                TaskErrorKind::UnreadableSettings,
                "This version of Automatic cannot use this project's task settings. Choose the tracker again, or update Automatic.",
            )
        })
    }

    /// `tracker`, with every field of `stored` that it does not set.
    pub(crate) fn replacing(
        stored: Option<&Self>,
        tracker: &TaskTracker,
    ) -> Result<Self, serde_json::Error> {
        let mut chosen = serde_json::to_value(tracker)?;
        if let (Some(chosen), Some(stored)) =
            (chosen.as_object_mut(), stored.and_then(|stored| stored.0.as_object()))
        {
            for (field, value) in stored {
                chosen.entry(field.clone()).or_insert_with(|| value.clone());
            }
        }
        Ok(Self(chosen))
    }

    fn uses_account(&self, account: &str) -> bool {
        self.0.get("account").and_then(Value::as_str) == Some(account)
    }
}

/// The tracker of the project with identifier `ident`, or `None` when it has
/// none. Read from the registry pointer only.
pub fn read_task_tracker(ident: &str) -> Result<Option<TaskTracker>, TaskError> {
    stored_task_tracker(ident)
        .map_err(TaskError::failed)?
        .map(|stored| stored.read())
        .transpose()
}

/// Choose the tracker of the project with identifier `ident`. `None` clears
/// the choice and everything stored with it. Writes only the registry
/// pointer, so it works while the project is read-only.
pub fn save_task_tracker(ident: &str, tracker: Option<&TaskTracker>) -> Result<(), TaskError> {
    if let Some(TaskTracker::Linear { account, project }) = tracker {
        read_key_account(account)?;
        if project.id.trim().is_empty() || project.name.trim().is_empty() {
            return Err(TaskError::failed("Choose a Linear project."));
        }
    }
    store_task_tracker(ident, tracker).map_err(TaskError::failed)
}

/// The names of the projects whose tasks are read with `account`, sorted.
pub fn projects_using_account(account: &str) -> Result<Vec<String>, TaskError> {
    let mut names: Vec<String> = projects_with_task_tracker()
        .map_err(TaskError::failed)?
        .into_iter()
        .filter(|(_, stored)| stored.uses_account(account))
        .map(|(name, _)| name)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    Ok(names)
}
