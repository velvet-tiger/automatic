//! Commands that link sessions to tracker tasks and compare the two. The
//! work is in `agent_sessions::task_links` and `core::tasks`.

use std::time::Duration;

use tauri::{AppHandle, State};

use super::agent_sessions::{announce_sessions_changed, blocking, change_saved_record, load_saved_record};
use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::session_work::session_work;
use crate::agent_sessions::task_links::{self, check_can_link, check_link, ProjectTaskSessions};
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::core::tasks::{SessionWork, TaskError, TaskFacts, TaskLink, WorkState};

/// How long a running session gets to record a link. The same as renaming.
const RECORD_LIMIT: Duration = Duration::from_secs(5);

const STARTING: &str = "The session is starting. Try again in a moment.";

/// Link a session to a tracker task, in place of any other, or remove its
/// link (`None`). A link needs the Tasks plugin on, and the tracker and
/// account the session's project uses now. Removing one always works.
#[tauri::command]
pub async fn agent_session_set_task(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    task_link: Option<TaskLink>,
) -> Result<(), String> {
    set_task(&sessions, &session_id, task_link).await?;
    announce_sessions_changed(&app);
    Ok(())
}

/// [`agent_session_set_task`], without telling the windows.
async fn set_task(sessions: &SessionRegistry, session_id: &str, task_link: Option<TaskLink>) -> Result<(), String> {
    if let Some(link) = task_link.clone() {
        let record = load_saved_record(session_id).await?;
        check_can_link(&record)?;
        blocking(move || check_link(&record.project, &link)).await?;
    }
    let event = SessionEvent::TaskLinkChanged { link: task_link.clone() };
    if sessions.record_event(session_id, event, RECORD_LIMIT).await? {
        return Ok(());
    }
    let mark = sessions.try_mark_starting(session_id).ok_or(STARTING)?;
    change_saved_record(session_id, move |record| record.linked_to(task_link, &chrono::Utc::now().to_rfc3339())).await?;
    drop(mark);
    // A session that started meanwhile can hold an older copy of its record,
    // and would save it over this.
    match sessions.is_in_use(session_id) {
        true => Err(STARTING.into()),
        false => Ok(()),
    }
}

/// How a project's tasks and its sessions compare. `tasks` is what the
/// screen shows, read with `account`. Reads git for each session a rule
/// needs, so it can take a while.
#[tauri::command]
pub async fn project_task_sessions(
    project: String,
    account: String,
    tasks: Vec<TaskFacts>,
) -> Result<ProjectTaskSessions, TaskError> {
    let compared = blocking(move || Ok(compare(&project, &account, &tasks))).await;
    compared.map_err(TaskError::failed)?
}

fn compare(project: &str, account: &str, tasks: &[TaskFacts]) -> Result<ProjectTaskSessions, TaskError> {
    let ident = super::tasks::ident(project)?;
    let store = TranscriptStore::default_location().map_err(TaskError::failed)?;
    let records = store.list_records().map_err(TaskError::failed)?;
    let project = crate::agent_sessions::rail::read_project(&ident).map_err(TaskError::failed)?;
    task_links::project_task_sessions(&ident, account, tasks, &records, |record| work_of(&store, record, &project))
}

fn work_of(store: &TranscriptStore, record: &SessionRecord, project: &crate::core::Project) -> SessionWork {
    // Work in a project that was moved or is not on this machine.
    if project.directory.is_empty() {
        return SessionWork::of(WorkState::Unknown);
    }
    session_work(record, project, || Ok(store.read_events(&record.id)?.into_iter().map(|saved| saved.event).collect()))
}

#[cfg(test)]
#[path = "session_tasks_tests.rs"]
mod tests;
