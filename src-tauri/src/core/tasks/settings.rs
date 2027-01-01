//! Which tracker holds a project's tasks.
//!
//! Stored only in this machine's registry pointer, as
//! `Project::local_task_tracker`, so a repository can neither choose an
//! account nor see which one is used.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::types::{TaskError, TaskErrorKind};
use crate::core::integrations::read_key_account;
use crate::core::{
    edit_stored_task_tracker, projects_with_task_tracker, store_task_tracker, stored_task_tracker,
};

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

/// What Automatic does with a task's status when something happens to one of
/// its sessions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusUpdateMode {
    /// Show a tick box, and change the status only when it is ticked.
    #[default]
    Offer,
    Always,
    Never,
}

/// The status an event moves a task to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum EventTarget {
    /// The one [`super::target_of`] picks from the team's statuses.
    #[default]
    Default,
    NoChange,
    /// A status for each team, by the two ids. A team that is not here gets
    /// no change.
    Statuses { by_team: BTreeMap<String, String> },
}

/// When a project's tasks change status by themselves. Missing fields have
/// their defaults, so a project that never chose gets Offer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusUpdates {
    pub mode: StatusUpdateMode,
    pub on_start: EventTarget,
    pub on_pull_request: EventTarget,
    pub on_merge: EventTarget,
    /// When the user last changed any of these. What happened before then is
    /// left alone. Set by [`save_status_updates`], whatever a screen sends.
    pub since: Option<DateTime<Utc>>,
}

/// The field of the stored settings that holds [`StatusUpdates`].
const STATUS_UPDATES: &str = "status_updates";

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
        TaskTracker::deserialize(&self.0).map_err(|_| unreadable())
    }

    fn status_updates(&self) -> Result<StatusUpdates, TaskError> {
        match self.0.get(STATUS_UPDATES) {
            None | Some(Value::Null) => Ok(StatusUpdates::default()),
            Some(stored) => StatusUpdates::deserialize(stored).map_err(|_| unreadable()),
        }
    }

    /// These settings with `chosen` for the status updates, changed at `now`.
    /// What `chosen` does not change stays as it was written, with any field
    /// this version does not know.
    fn with_status_updates(&self, chosen: &StatusUpdates, now: DateTime<Utc>) -> Result<Self, TaskError> {
        // Unreadable ones were written by a later version or by hand. The
        // user chose again, so each field is replaced.
        let before = self.status_updates().ok();
        let same = |field: fn(&StatusUpdates) -> &EventTarget| before.as_ref().is_some_and(|before| field(before) == field(chosen));
        let mut fields = match self.0.get(STATUS_UPDATES) {
            Some(Value::Object(fields)) => fields.clone(),
            _ => Map::new(),
        };
        let encode = |e: serde_json::Error| TaskError::failed(e.to_string());
        let mut changed = false;
        if before.as_ref().is_none_or(|before| before.mode != chosen.mode) {
            fields.insert("mode".into(), serde_json::to_value(chosen.mode).map_err(encode)?);
            changed = true;
        }
        let targets: [(&str, fn(&StatusUpdates) -> &EventTarget); 3] = [
            ("on_start", |updates| &updates.on_start),
            ("on_pull_request", |updates| &updates.on_pull_request),
            ("on_merge", |updates| &updates.on_merge),
        ];
        for (name, field) in targets {
            if !same(field) {
                fields.insert(name.into(), serde_json::to_value(field(chosen)).map_err(encode)?);
                changed = true;
            }
        }
        let mut next = self.0.clone();
        if changed {
            fields.insert("since".into(), serde_json::to_value(now).map_err(encode)?);
            next[STATUS_UPDATES] = Value::Object(fields);
        }
        Ok(Self(next))
    }

    /// `tracker`, with every field of `stored` that it does not set. The
    /// status updates name statuses of one workspace, so they go when the
    /// account is another one.
    pub(crate) fn replacing(
        stored: Option<&Self>,
        tracker: &TaskTracker,
    ) -> Result<Self, serde_json::Error> {
        let mut chosen = serde_json::to_value(tracker)?;
        if let (Some(chosen), Some(stored)) =
            (chosen.as_object_mut(), stored.and_then(|stored| stored.0.as_object()))
        {
            let same_account = chosen.get("account") == stored.get("account");
            for (field, value) in stored {
                if field == STATUS_UPDATES && !same_account {
                    continue;
                }
                chosen.entry(field.clone()).or_insert_with(|| value.clone());
            }
        }
        Ok(Self(chosen))
    }

    fn uses_account(&self, account: &str) -> bool {
        self.0.get("account").and_then(Value::as_str) == Some(account)
    }
}

fn unreadable() -> TaskError {
    TaskError::new(
        TaskErrorKind::UnreadableSettings,
        "This version of Automatic cannot use this project's task settings. Choose the tracker again, or update Automatic.",
    )
}

/// The tracker of the project with identifier `ident`, or `None` when it has
/// none. Read from the registry pointer only.
pub fn read_task_tracker(ident: &str) -> Result<Option<TaskTracker>, TaskError> {
    stored_task_tracker(ident)
        .map_err(TaskError::failed)?
        .map(|stored| stored.read())
        .transpose()
}

/// The tracker of the project with identifier `ident` and when its tasks
/// change status, from one read of the registry pointer. `None` without a
/// tracker. Settings this version cannot use are an error, never a default.
pub fn read_status_updates(ident: &str) -> Result<Option<(TaskTracker, StatusUpdates)>, TaskError> {
    stored_task_tracker(ident)
        .map_err(TaskError::failed)?
        .map(|stored| Ok((stored.read()?, stored.status_updates()?)))
        .transpose()
}

/// Choose when the tasks of the project with identifier `ident` change
/// status. Needs a tracker. Writes only the registry pointer. Returns the
/// settings as saved.
pub fn save_status_updates(ident: &str, chosen: &StatusUpdates) -> Result<StatusUpdates, TaskError> {
    let now = Utc::now();
    edit_stored_task_tracker(ident, |stored| {
        let stored = stored.ok_or_else(super::not_set_up)?;
        stored.read()?;
        stored.with_status_updates(chosen, now)
    })?
    .status_updates()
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
