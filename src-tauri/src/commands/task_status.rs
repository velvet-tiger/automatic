//! Commands that change the status of tracker tasks, and the hooks that do
//! it when a session starts, its pull request opens or its work merges. The
//! work is in [`crate::agent_sessions::task_moves`].
//!
//! No agent can reach any of this: there is no MCP tool for it.

use tauri::{AppHandle, Manager, State};

use super::agent_sessions::record_in_session;
use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::task_move_log::{MoveTask, TaskMove};
use crate::agent_sessions::task_moves::{merged_commit, MoveLog, MoveOffer, Moves, PickedStatus, ShownMove, TaskMoves};
use crate::core::github::PullSummary;
use crate::core::tasks::linear::LinearClient;
use crate::core::tasks::{self, MoveReason, MoveTrigger, ProjectStatuses, StatusUpdates, TaskError, TaskLink};

use super::tasks::ident;

/// Saves steps in the transcript of a session, running or not.
struct AppLog(AppHandle);

impl MoveLog for AppLog {
    async fn record(&self, session_id: &str, entry: TaskMove) {
        record_in_session(&self.0, session_id, SessionEvent::TaskStatusUpdated(Box::new(entry))).await;
    }
}

// ── Hooks ────────────────────────────────────────────────────────────────

/// Run `work` with what changes statuses, in a task of its own, so neither a
/// start nor a merge waits for the tracker or fails with it.
macro_rules! in_background {
    ($app:expr, |$moves:ident| $work:expr) => {{
        let app = $app.clone();
        tauri::async_runtime::spawn(async move {
            let client = match LinearClient::new() {
                Ok(client) => client,
                Err(e) => return eprintln!("[automatic] could not set up task changes: {}", e.message),
            };
            let (state, log) = (app.state::<TaskMoves>(), AppLog(app.clone()));
            let $moves = Moves { state: &state, client: &client, log: &log };
            $work
        });
    }};
}

/// The user started `session_id` for a task, with the box `tick`.
pub(super) fn session_started(app: &AppHandle, session_id: &str, tick: Option<MoveTask>) {
    let id = session_id.to_string();
    in_background!(app, |moves| moves.session_started(&id, tick).await);
}

/// One of Automatic's own merges finished all of `session_id`'s work and
/// recorded `events`. Does nothing when they name no new merge.
pub(super) fn work_merged(app: &AppHandle, session_id: &str, events: &[SessionEvent], tick: Option<MoveTask>) {
    let Some(commit) = merged_commit(events) else { return };
    let id = session_id.to_string();
    in_background!(app, |moves| moves.work_merged(&id, tick, commit, None).await);
}

/// [`work_merged`] for a session that is archived right after this, which
/// can remove its worktree. Waits for a look at that first.
pub(super) async fn work_merged_before_archive(app: &AppHandle, session_id: &str, events: &[SessionEvent], tick: Option<MoveTask>) {
    let Some(commit) = merged_commit(events) else { return };
    let id = session_id.to_string();
    let Ok(client) = LinearClient::new() else { return };
    let (state, log) = (app.state::<TaskMoves>(), AppLog(app.clone()));
    let own = Moves { state: &state, client: &client, log: &log }.own_work_left(&id, tick.as_ref()).await;
    in_background!(app, |moves| moves.work_merged(&id, tick, commit, Some(own)).await);
}

/// An orchestrator is about to merge the branch of `session_id`.
pub(super) async fn others_merge(app: &AppHandle, session_id: &str) {
    let Ok(client) = LinearClient::new() else { return };
    let (state, log) = (app.state::<TaskMoves>(), AppLog(app.clone()));
    Moves { state: &state, client: &client, log: &log }.others_merge(session_id).await;
}

/// Look whether the work of `session_id` that the user pressed Merge for is
/// merged. Called after each turn and with each Next Step check.
pub(super) fn check_press(app: &AppHandle, session_id: &str) {
    if app.state::<TaskMoves>().has_no_press(session_id) {
        return;
    }
    let id = session_id.to_string();
    in_background!(app, |moves| moves.check_press(&id).await);
}

/// [`check_press`] for every session, once after the app started.
pub(super) fn check_all_presses(app: &AppHandle) {
    in_background!(app, |moves| moves.check_all_presses().await);
}

/// GitHub's list of open pull requests was just read.
pub(super) fn pulls_listed(app: &AppHandle, pulls: &[PullSummary]) {
    if pulls.is_empty() {
        return;
    }
    let pulls = pulls.to_vec();
    in_background!(app, |moves| moves.pulls_listed(&pulls).await);
}

/// The bar's Merge button, sent along with its message to the agent.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePress {
    /// The box beside the button, when it was ticked.
    #[serde(default)]
    pub move_task: Option<MoveTask>,
}

/// Keep `press` of session `session_id` before its message goes out. Returns
/// its id for [`press_failed`], when there is a change to make later.
pub(super) async fn merge_pressed(app: &AppHandle, session_id: &str, press: MergePress) -> Option<String> {
    let client = LinearClient::new().ok()?;
    let (state, log) = (app.state::<TaskMoves>(), AppLog(app.clone()));
    Moves { state: &state, client: &client, log: &log }.merge_pressed(session_id, press.move_task).await
}

/// The message of press `id` was refused, so the agent merges nothing.
pub(super) async fn press_failed(app: &AppHandle, session_id: &str, id: &str) {
    let Ok(client) = LinearClient::new() else { return };
    let (state, log) = (app.state::<TaskMoves>(), AppLog(app.clone()));
    Moves { state: &state, client: &client, log: &log }.press_failed(session_id, id).await;
}

// ── Settings ─────────────────────────────────────────────────────────────

/// The statuses of each team in the project's Linear project, in the order
/// of the work.
#[tauri::command]
pub async fn project_task_statuses(project: String) -> Result<ProjectStatuses, TaskError> {
    tasks::project_statuses(&LinearClient::new()?, &ident(&project)?).await
}

/// When the project's tasks change status, or `None` without a tracker.
#[tauri::command(async)]
pub fn read_task_status_settings(project: &str) -> Result<Option<StatusUpdates>, TaskError> {
    Ok(tasks::read_status_updates(&ident(project)?)?.map(|(_, updates)| updates))
}

/// Choose when the project's tasks change status. `since` is set here and
/// not taken from `settings`. Edits only the registry pointer. Returns the
/// settings as saved.
#[tauri::command(async)]
pub fn save_task_status_settings(project: &str, settings: StatusUpdates) -> Result<StatusUpdates, TaskError> {
    tasks::save_status_updates(&ident(project)?, &settings)
}

// ── By hand ──────────────────────────────────────────────────────────────

/// Set a task's status by hand. `shown_status_id` is the one the screen
/// showed: when the task has another by now, nothing is changed and the
/// answer says which. To undo, swap the two ids.
#[tauri::command]
pub async fn set_task_status(
    app: AppHandle,
    state: State<'_, TaskMoves>,
    project: String,
    task_id: String,
    status_id: String,
    shown_status_id: String,
) -> Result<PickedStatus, TaskError> {
    let (client, log) = (LinearClient::new()?, AppLog(app));
    Moves { state: &state, client: &client, log: &log }.pick(&ident(&project)?, &task_id, &status_id, &shown_status_id).await
}

// ── A session's task ─────────────────────────────────────────────────────

/// What the tick box beside a button needs. `session_id` is the session the
/// button is about, `None` for one that is about to start. `None` when the
/// button changes no status.
#[tauri::command]
pub async fn task_move_offer(
    app: AppHandle,
    state: State<'_, TaskMoves>,
    project: String,
    session_id: Option<String>,
    task_link: TaskLink,
    trigger: MoveTrigger,
) -> Result<Option<MoveOffer>, TaskError> {
    let (client, log) = (LinearClient::new()?, AppLog(app));
    let moves = Moves { state: &state, client: &client, log: &log };
    moves.offer(&ident(&project)?, session_id.as_deref(), &task_link, trigger).await
}

/// Every change of the status of a session's task, oldest first.
#[tauri::command]
pub async fn session_task_moves(app: AppHandle, state: State<'_, TaskMoves>, session_id: String) -> Result<Vec<ShownMove>, String> {
    let (client, log) = (LinearClient::new().map_err(|e| e.message)?, AppLog(app));
    Moves { state: &state, client: &client, log: &log }.shown(&session_id).await
}

/// What the user does with change `id` of a session.
enum OnMove {
    Answer(bool),
    Retry,
    Undo,
}

async fn act(app: AppHandle, session_id: &str, id: &str, what: OnMove) -> Result<(), MoveReason> {
    let client = LinearClient::new().map_err(|e| MoveReason::from(e.kind))?;
    let (state, log) = (app.state::<TaskMoves>(), AppLog(app.clone()));
    let moves = Moves { state: &state, client: &client, log: &log };
    match what {
        OnMove::Answer(accept) => moves.answer(session_id, id, accept).await,
        OnMove::Retry => moves.retry(session_id, id).await,
        OnMove::Undo => moves.undo(session_id, id).await,
    }
}

/// Answer the question a session asks when its pull request opened. What
/// came of it is the next `taskStatusUpdated` event.
#[tauri::command]
pub async fn answer_task_move_offer(app: AppHandle, session_id: String, move_id: String, accept: bool) -> Result<(), MoveReason> {
    act(app, &session_id, &move_id, OnMove::Answer(accept)).await
}

/// Try a change again that failed, or whose result is not known.
#[tauri::command]
pub async fn retry_task_move(app: AppHandle, session_id: String, move_id: String) -> Result<(), MoveReason> {
    act(app, &session_id, &move_id, OnMove::Retry).await
}

/// Give the task back the status it had before a change, if it still has the
/// one Automatic set.
#[tauri::command]
pub async fn undo_task_move(app: AppHandle, session_id: String, move_id: String) -> Result<(), MoveReason> {
    act(app, &session_id, &move_id, OnMove::Undo).await
}
