//! Commands for a project's session merge queue, and its background
//! runners. The queue is [`crate::agent_sessions::session_merge_queue`],
//! and each merge goes through [`super::git`]'s one write per project.
//!
//! The page names a project and a session only. The branch, the folders and
//! their trust are read afresh for every step.

use std::sync::{Arc, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::agent_sessions::{blocking, load_saved_record, record_in_session, send_automatic_text};
use super::git::{project_checkout, run_write_unless_busy, with_undo};
use crate::agent_sessions::activity::SessionActivity;
use crate::agent_sessions::events::{PromptOrigin, SessionEvent, SessionGitAction};
use crate::agent_sessions::queued_merge::{branch_to_queue, merge_queued, MergeWait, QueueStep, QueuedBranch};
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::session_git::failed_event;
use crate::agent_sessions::session_merge_queue::{
    conflict_message, run_queue, QueueItem, QueueRunners, QueueWork, SessionMergeQueue, Standing, RETRY_AFTER,
};
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::agent_sessions::trust::TrustStore;

/// The event that tells the windows a project's queue changed.
const QUEUE_CHANGED: &str = "session-merge-queue-changed";

#[derive(Serialize, Clone)]
struct QueueChanged<'a> {
    project: &'a str,
}

/// The app's session merge queues and the runners draining them.
#[derive(Default)]
pub struct SessionMergeQueues {
    /// Opened on first use, because finding Automatic's folder can fail.
    queue: OnceLock<Arc<SessionMergeQueue>>,
    runners: Arc<QueueRunners>,
}

impl SessionMergeQueues {
    fn queue(&self) -> Result<Arc<SessionMergeQueue>, String> {
        if let Some(queue) = self.queue.get() {
            return Ok(Arc::clone(queue));
        }
        let opened = Arc::new(SessionMergeQueue::default_location()?);
        // Another caller may have opened it first. Every caller must share one.
        Ok(Arc::clone(self.queue.get_or_init(|| opened)))
    }

    /// Make `project`'s queue run now, starting its runner when it has none.
    fn wake(&self, app: &AppHandle, project: &str) -> Result<(), String> {
        let queue = self.queue()?;
        if let Some(signal) = self.runners.wake(project) {
            let work = Arc::new(AppQueueWork { app: app.clone(), project: project.to_string() });
            let runners = Arc::clone(&self.runners);
            tauri::async_runtime::spawn(run_queue(queue, runners, project.to_string(), signal, work, RETRY_AFTER));
        }
        Ok(())
    }
}

/// Drain the queues saved before the app last quit. Runs once at startup,
/// while agent sessions are on. A queue file that cannot be read is logged,
/// and each project's Next Step bar shows the same error.
pub async fn resume_merge_queues(app: &AppHandle) {
    let queues = app.state::<SessionMergeQueues>();
    let started = match queues.queue() {
        Ok(queue) => match blocking(move || queue.projects()).await {
            Ok(projects) => projects.iter().try_for_each(|project| queues.wake(app, project)),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    };
    if let Err(e) = started {
        eprintln!("[automatic] could not resume the merge queues: {}", e);
    }
}

/// A queued session, as the windows show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedSession {
    session_id: String,
    branch: String,
    into: String,
    /// Why it has not merged yet. `None` while it only waits its turn.
    waiting: Option<String>,
    /// Its merge runs now.
    merging: bool,
}

/// `items` as the windows show them, with session `merging` being merged.
fn shown(items: Vec<QueueItem>, merging: Option<&str>) -> Vec<QueuedSession> {
    items
        .into_iter()
        .map(|item| QueuedSession {
            merging: merging == Some(item.session_id.as_str()),
            session_id: item.session_id,
            branch: item.work.branch,
            into: item.work.into,
            waiting: item.waiting,
        })
        .collect()
}

/// Why the session of `record` cannot go in a merge queue, if anything
/// about the session itself keeps it out.
fn refuse_to_queue(record: &SessionRecord) -> Result<(), String> {
    if record.orchestrator_run.is_some() {
        return Err("An orchestrator run has no work of its own to merge.".to_string());
    }
    if record.archived {
        return Err("This session is archived. Unarchive it before you add it to the merge queue.".to_string());
    }
    Ok(())
}

/// Read what session `session` of `project` would queue now, with the
/// project's canonical identifier.
fn read_work(project: &str, session: &str) -> Result<(String, QueuedBranch), String> {
    let found = project_checkout(project, Some(session))?;
    let record = found.record.as_ref().ok_or("The session was not found.")?;
    refuse_to_queue(record)?;
    let work = branch_to_queue(&found.checkout, found.merge_hints())?;
    Ok((crate::core::canonical_project_ident(project)?, work))
}

/// Add `session` to `project`'s merge queue, at the commit its branch is at
/// now, and start merging if nothing is ahead of it. A session already
/// there keeps its place and takes its branch's new commits.
#[tauri::command]
pub async fn session_merge_queue_add(
    app: AppHandle,
    queues: State<'_, SessionMergeQueues>,
    project: String,
    session: String,
) -> Result<(), String> {
    let queue = queues.queue()?;
    let (ident, changed) = blocking(move || {
        let (ident, work) = read_work(&project, &session)?;
        let item = QueueItem { session_id: session, work, added_at: chrono::Utc::now().to_rfc3339(), waiting: None };
        let changed = queue.add(&ident, item)?;
        Ok((ident, changed))
    })
    .await?;
    if changed {
        announce(&app, &ident);
    }
    queues.wake(&app, &ident)
}

/// Take `session` out of `project`'s merge queue. Refused while its merge
/// runs. A session that is not there is left alone.
#[tauri::command]
pub async fn session_merge_queue_remove(
    app: AppHandle,
    queues: State<'_, SessionMergeQueues>,
    project: String,
    session: String,
) -> Result<(), String> {
    let queue = queues.queue()?;
    let (ident, removed) = blocking(move || {
        let ident = crate::core::canonical_project_ident(&project)?;
        let removed = queue.remove(&ident, &session)?;
        Ok((ident, removed))
    })
    .await?;
    if removed {
        announce(&app, &ident);
        // The one behind it may be able to merge at once.
        queues.wake(&app, &ident)?;
    }
    Ok(())
}

/// `project`'s merge queue, first session first.
#[tauri::command]
pub async fn session_merge_queue_list(queues: State<'_, SessionMergeQueues>, project: String) -> Result<Vec<QueuedSession>, String> {
    let queue = queues.queue()?;
    blocking(move || {
        let (items, merging) = queue.snapshot(&crate::core::canonical_project_ident(&project)?)?;
        Ok(shown(items, merging.as_deref()))
    })
    .await
}

/// Tell the windows `project`'s queue changed, so they read it again.
fn announce(app: &AppHandle, project: &str) {
    if let Err(e) = app.emit(QUEUE_CHANGED, QueueChanged { project }) {
        eprintln!("[automatic] could not tell the windows the merge queue changed: {}", e);
    }
}

/// Whether a saved session can be merged now. `activity` is what its agent
/// is doing, `None` when it is not running. Pure.
fn standing_of(record: Option<&SessionRecord>, activity: Option<SessionActivity>) -> Standing {
    match record {
        None => Standing::Gone,
        Some(record) if record.archived => Standing::Gone,
        Some(_) if activity.is_some_and(|a| a != SessionActivity::Waiting) => Standing::MidTurn,
        Some(_) => Standing::Ready,
    }
}

/// Whether the agent of the session of `record` is told about a conflict.
/// Never one that is stopped, paused or on hold: a message would set it
/// going again. Pure.
fn takes_conflict(record: &SessionRecord, running: bool) -> bool {
    running && !record.paused && !record.on_hold
}

/// [`QueueWork`] for one project's queue in the running app.
struct AppQueueWork {
    app: AppHandle,
    project: String,
}

impl AppQueueWork {
    /// Send the session's agent the conflict message, unless it must not
    /// be disturbed. The record is read right before, so a pause or a hold
    /// the user placed meanwhile counts.
    async fn send_conflict(&self, item: &QueueItem, files: &[String]) -> Result<(), String> {
        let sessions = self.app.state::<SessionRegistry>();
        let record = load_saved_record(&item.session_id).await?;
        if !takes_conflict(&record, sessions.is_running(&item.session_id)) {
            return Ok(());
        }
        let text = conflict_message(&item.work, files);
        send_automatic_text(&sessions, &item.session_id, &text, PromptOrigin::Automatic).await.map(|_| ())
    }
}

impl QueueWork for AppQueueWork {
    async fn standing(&self, session_id: &str) -> Standing {
        let id = session_id.to_string();
        let found = blocking(move || TranscriptStore::default_location()?.find_record(&id)).await;
        let activity = self.app.state::<SessionRegistry>().agent_activity(session_id);
        match found {
            Ok(record) => standing_of(record.as_ref(), activity),
            Err(e) => {
                // The merge reads the record too, so it settles the item
                // with this error.
                eprintln!("[automatic] could not read queued session {}: {}", session_id, e);
                Standing::Ready
            }
        }
    }

    async fn merge(&self, item: &QueueItem, claim: impl FnOnce() -> bool + Send + 'static) -> QueueStep {
        let (project, session, queued) = (self.project.clone(), item.session_id.clone(), item.work.clone());
        let tried = run_write_unless_busy(&self.project, move |cancel| {
            let store = TrustStore::default_location()?;
            let found = project_checkout(&project, Some(&session))?;
            Ok(merge_queued(&store, &found.checkout, found.merge_hints(), &queued, cancel, with_undo, claim))
        })
        .await;
        match tried {
            Ok(Some(step)) => step,
            Ok(None) => QueueStep::Wait(MergeWait::GitBusy),
            Err(e) => QueueStep::Settled(failed_event(SessionGitAction::Merge, &e)),
        }
    }

    async fn record(&self, session_id: &str, event: SessionEvent) {
        record_in_session(&self.app, session_id, event).await;
    }

    async fn send_back(&self, item: &QueueItem, files: &[String]) {
        if let Err(e) = self.send_conflict(item, files).await {
            let message = format!("Automatic could not tell the agent about the conflict: {}", e);
            record_in_session(&self.app, &item.session_id, SessionEvent::Error { message }).await;
        }
    }

    fn changed(&self) {
        announce(&self.app, &self.project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::choice::ModelChoice;
    use crate::agent_sessions::mode::PermissionMode;
    use crate::agent_sessions::AgentKind;

    fn record() -> SessionRecord {
        let choice = ModelChoice { model: None, effort: None };
        SessionRecord::new("id", AgentKind::Claude, "p", "/work", &choice, PermissionMode::default(), "t")
    }

    #[test]
    fn only_a_deleted_or_archived_session_is_gone_and_only_a_busy_one_is_mid_turn() {
        let open = record();
        let archived = SessionRecord { archived: true, ..record() };
        assert_eq!(standing_of(None, None), Standing::Gone);
        assert_eq!(standing_of(Some(&archived), None), Standing::Gone);
        assert_eq!(standing_of(Some(&open), None), Standing::Ready, "a stopped session still merges");
        assert_eq!(standing_of(Some(&open), Some(SessionActivity::Waiting)), Standing::Ready);
        for busy in [SessionActivity::Working, SessionActivity::Question, SessionActivity::NeedsApproval] {
            assert_eq!(standing_of(Some(&open), Some(busy)), Standing::MidTurn, "{busy:?}");
        }
    }

    #[test]
    fn a_conflict_never_starts_resumes_or_unpauses_a_session() {
        assert!(takes_conflict(&record(), true));
        assert!(!takes_conflict(&record(), false), "stopped");
        assert!(!takes_conflict(&SessionRecord { paused: true, ..record() }, true), "paused");
        assert!(!takes_conflict(&SessionRecord { on_hold: true, ..record() }, true), "on hold");
    }

    #[test]
    fn archived_sessions_and_orchestrator_runs_are_refused() {
        assert_eq!(refuse_to_queue(&record()), Ok(()));
        assert!(refuse_to_queue(&SessionRecord { archived: true, ..record() }).unwrap_err().contains("archived"));
        assert!(refuse_to_queue(&SessionRecord { orchestrator_run: Some("o".into()), ..record() })
            .unwrap_err()
            .contains("orchestrator run"));
    }

    #[test]
    fn a_shown_queue_marks_the_merge_that_runs() {
        let item = |id: &str| QueueItem {
            session_id: id.into(),
            work: QueuedBranch { branch: format!("session/{id}"), head: "h".into(), into: "main".into() },
            added_at: "t".into(),
            waiting: None,
        };
        let rows = shown(vec![item("a"), item("b")], Some("b"));
        assert_eq!(rows.iter().map(|r| r.merging).collect::<Vec<_>>(), [false, true]);
    }
}
