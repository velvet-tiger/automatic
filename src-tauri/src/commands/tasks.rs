//! Commands for a project's tasks: API keys, the project's tracker, and
//! reading. The work is in `core::tasks`.
//!
//! No command returns a key, and nothing here logs an argument.

use crate::agent_sessions::task_links::user_read_tasks;
use crate::core;
use crate::core::integrations::{KeyAccount, KeyAccounts};
use crate::core::tasks::linear::{self, LinearClient, LinearProjects, RemovedKeyAccount};
use crate::core::tasks::{self, TaskDetail, TaskError, TaskList, TaskTracker};

use super::integrations::IntegrationsChanged;

/// The Linear accounts that have an API key, and the damaged ones, which can
/// only be removed. The keys are not included.
#[tauri::command(async)]
pub fn list_linear_key_accounts() -> Result<KeyAccounts, TaskError> {
    linear::list_key_accounts()
}

/// Check a Linear API key and save it as a new account. A key Linear refuses
/// is not saved.
#[tauri::command]
pub async fn add_linear_api_key(
    api_key: String,
    label: Option<String>,
) -> Result<KeyAccount, TaskError> {
    let _changed = IntegrationsChanged::on_finish();
    linear::add_api_key(&LinearClient::new()?, &api_key, label.as_deref()).await
}

/// Give an account another key for the same workspace. The old key stays when
/// this fails.
#[tauri::command]
pub async fn replace_linear_api_key(
    account_id: String,
    api_key: String,
) -> Result<KeyAccount, TaskError> {
    let _changed = IntegrationsChanged::on_finish();
    linear::replace_api_key(&LinearClient::new()?, &account_id, &api_key).await
}

/// Delete an account and its key. Returns the names of the projects that use
/// it, which keep their settings and need another account.
#[tauri::command]
pub async fn remove_linear_api_key(account_id: String) -> Result<RemovedKeyAccount, TaskError> {
    let _changed = IntegrationsChanged::on_finish();
    core::run_blocking(move || linear::remove_api_key(&account_id))
        .await
        .map_err(TaskError::failed)?
}

/// The Linear projects an account can see, with `search` in their name when
/// given.
#[tauri::command]
pub async fn list_linear_projects(
    account_id: String,
    search: Option<String>,
) -> Result<LinearProjects, TaskError> {
    LinearClient::new()?.list_projects(&account_id, search.as_deref()).await
}

/// Where a project's tasks come from on this machine, or `None`.
#[tauri::command(async)]
pub fn read_project_task_tracker(project: &str) -> Result<Option<TaskTracker>, TaskError> {
    tasks::read_task_tracker(&ident(project)?)
}

/// Choose where a project's tasks come from. `None` clears it. Edits only the
/// registry pointer, never the project folder.
#[tauri::command(async)]
pub fn save_project_task_tracker(
    project: &str,
    tracker: Option<TaskTracker>,
) -> Result<(), TaskError> {
    tasks::save_task_tracker(&ident(project)?, tracker.as_ref())
}

/// A project's tasks. An error never means that there are none.
#[tauri::command]
pub async fn list_project_tasks(project: String) -> Result<TaskList, TaskError> {
    let ident = ident(&project)?;
    let list = tasks::list_project_tasks(&LinearClient::new()?, &ident).await?;
    user_read_tasks(&ident);
    Ok(list)
}

/// One task with its description and comments.
#[tauri::command]
pub async fn read_project_task(project: String, task_id: String) -> Result<TaskDetail, TaskError> {
    let ident = ident(&project)?;
    let detail = tasks::read_project_task(&LinearClient::new()?, &ident, &task_id).await?;
    user_read_tasks(&ident);
    Ok(detail)
}

pub(super) fn ident(project: &str) -> Result<String, TaskError> {
    core::canonical_project_ident(project).map_err(TaskError::failed)
}
