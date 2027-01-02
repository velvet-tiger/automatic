//! Commands for a project's session merge queue, and its background
//! runners. The queue is [`crate::agent_sessions::session_merge_queue`],
//! and each merge goes through [`super::git`]'s one write per project.
//!
//! The page names a project and a session only. The branch, the folders and
//! their trust are read afresh for every step.

use std::sync::{Arc, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::agent_sessions::{announce_sessions_changed, archive_and_clean, blocking, record_in_session, send_automatic_text};
use super::git::{project_checkout, run_write_unless_busy, session_set, with_undo};
use crate::agent_sessions::activity::SessionActivity;
use crate::agent_sessions::events::{ArchiveSource, PromptOrigin, SessionEvent, SessionGitAction, SubagentStatus};
use crate::agent_sessions::queued_merge::{branch_to_queue, check_queued, merge_checked, Checked, MergeWait, QueueStep, QueuedBranch};
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::session_git::failed_event;
use crate::agent_sessions::set_merge::{merge_set, set_work, RepositoryWork};
use crate::agent_sessions::session_merge_queue::{
    conflict_message, run_queue, QueueItem, QueueRunners, QueueSnapshot, QueueWork, SessionMergeQueue, Standing, UnsentConflict,
    RETRY_AFTER,
};
use crate::agent_sessions::task_move_log::MoveTask;
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::agent_sessions::trust::TrustStore;
use crate::core::Project;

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

/// Drain the saved queues. Runs at startup while agent sessions are on, and
/// when the user turns them on. A queue file that cannot be read is logged,
/// and each project's Next Step bar shows the same error.
pub async fn resume_merge_queues(app: &AppHandle) {
    let queues = app.state::<SessionMergeQueues>();
    let resumed = match queues.queue() {
        Ok(queue) => wake_saved(queue, |project| queues.wake(app, project)).await,
        Err(e) => Err(e),
    };
    if let Err(e) = resumed {
        eprintln!("[automatic] could not resume the merge queues: {}", e);
    }
}

/// Call `wake` for each project `queue` has work saved for.
async fn wake_saved(queue: Arc<SessionMergeQueue>, mut wake: impl FnMut(&str) -> Result<(), String>) -> Result<(), String> {
    let projects = blocking(move || queue.projects()).await?;
    projects.iter().try_for_each(|project| wake(project))
}

/// Look at `project`'s queue again now that `event` may have freed session
/// `session_id`'s branch, so it does not wait for the next try. Does nothing
/// for a session that is not queued.
pub(super) fn session_moved_on(app: &AppHandle, project: &str, session_id: &str, event: &SessionEvent) {
    if !may_free_the_branch(event) {
        return;
    }
    let (app, project, session) = (app.clone(), project.to_string(), session_id.to_string());
    // It reads files, so keep it off the session's own task.
    tauri::async_runtime::spawn_blocking(move || {
        let queues = app.state::<SessionMergeQueues>();
        let nudged = queues.queue().and_then(|queue| nudge_if_queued(&queue, &queues.runners, &project, &session));
        if let Err(e) = nudged {
            eprintln!("[automatic] could not look at the merge queue after a turn: {}", e);
        }
    });
}

/// Whether `event` can end what [`Standing::MidTurn`] waits for. Pure.
fn may_free_the_branch(event: &SessionEvent) -> bool {
    match event {
        SessionEvent::TurnEnded { .. } | SessionEvent::Exited { .. } => true,
        SessionEvent::SubagentUpdated { status, .. } => *status != SubagentStatus::Running,
        _ => false,
    }
}

/// Nudge the runner of `project`, if it has one and `session` is queued.
fn nudge_if_queued(queue: &SessionMergeQueue, runners: &QueueRunners, project: &str, session: &str) -> Result<(), String> {
    let ident = crate::core::canonical_project_ident(project)?;
    if runners.runs(&ident) && queue.holds(&ident, session)? {
        runners.nudge(&ident);
    }
    Ok(())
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
    /// The session's agent could clear what `waiting` names.
    agent_can_fix: bool,
    /// Its merge runs now.
    merging: bool,
    /// It is archived once it is merged.
    archive_after: bool,
}

/// `queue` as the windows show it. A pass that failed holds up every
/// session, so its reason stands in for each one's own.
fn shown(queue: QueueSnapshot) -> Vec<QueuedSession> {
    let QueueSnapshot { items, merging, problem } = queue;
    items
        .into_iter()
        .map(|item| QueuedSession {
            merging: merging.as_deref() == Some(item.session_id.as_str()),
            session_id: item.session_id,
            branch: item.work.branch,
            into: item.work.into,
            // An agent working on the branches cannot mend a failed pass.
            agent_can_fix: problem.is_none() && item.agent_can_fix,
            waiting: problem.clone().or(item.waiting),
            archive_after: item.archive_after,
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

/// Why the merge queue leaves `project` alone, if it does. It merges
/// unattended, so it keeps out of a project the user archived or made read
/// only. "Merge to main" is the user's own act, and stays allowed.
fn refuse_project(project: &Project) -> Result<(), String> {
    if crate::core::project_is_archived(project)? {
        return Err("This project is archived, so the merge queue does not merge in it. Unarchive it first.".to_string());
    }
    if crate::core::project_is_read_only(project)? {
        return Err("This project is read only, so the merge queue does not merge in it. Turn off read-only mode first.".to_string());
    }
    Ok(())
}

/// The work a session puts in the queue: its branch, and for a session that
/// works on several repositories, each one's.
type Work = (QueuedBranch, Vec<RepositoryWork>);

/// Read what session `session` of `project` would queue now, with the
/// project's canonical identifier.
fn read_work(project: &str, session: &str) -> Result<(String, Work), String> {
    if let Some(set) = session_set(project, session)? {
        refuse_project(&set.project)?;
        refuse_to_queue(&set.record)?;
        let repositories = set_work(&set.record, &set.project, &set.dir)?;
        let first = repositories.first().ok_or("There is nothing to merge.")?.work.clone();
        return Ok((crate::core::canonical_project_ident(project)?, (first, repositories)));
    }
    let found = project_checkout(project, Some(session), None)?;
    refuse_project(&found.project)?;
    let record = found.record.as_ref().ok_or("The session was not found.")?;
    refuse_to_queue(record)?;
    let work = branch_to_queue(&found.checkout, found.merge_hints())?;
    Ok((crate::core::canonical_project_ident(project)?, (work, Vec::new())))
}

/// Add `session` to `project`'s merge queue, at the commit its branch is at
/// now, and start merging if nothing is ahead of it. A session already
/// there keeps its place and takes its branch's new commits. With
/// `archive_after`, the session is archived once its branch is merged.
/// `move_task`, when given, is the ticked box that changes the status of the
/// session's task then.
#[tauri::command]
pub async fn session_merge_queue_add(
    app: AppHandle,
    queues: State<'_, SessionMergeQueues>,
    project: String,
    session: String,
    archive_after: bool,
    move_task: Option<MoveTask>,
) -> Result<(), String> {
    let queue = queues.queue()?;
    let (ident, changed) = blocking(move || {
        let (ident, (work, repositories)) = read_work(&project, &session)?;
        let added_at = chrono::Utc::now().to_rfc3339();
        let item = QueueItem { session_id: session, work, added_at, waiting: None, agent_can_fix: false, archive_after, move_task, repositories };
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

/// Archive `session` once `project`'s merge queue has merged its branch.
/// Allowed while its merge runs. Refused when it is not in the queue.
#[tauri::command]
pub async fn session_merge_queue_archive_when_done(
    app: AppHandle,
    queues: State<'_, SessionMergeQueues>,
    project: String,
    session: String,
) -> Result<(), String> {
    let queue = queues.queue()?;
    let (ident, changed) = blocking(move || {
        let ident = crate::core::canonical_project_ident(&project)?;
        let changed = queue.archive_when_done(&ident, &session)?;
        Ok((ident, changed))
    })
    .await?;
    if changed {
        announce(&app, &ident);
    }
    Ok(())
}

/// `project`'s merge queue, first session first.
#[tauri::command]
pub async fn session_merge_queue_list(queues: State<'_, SessionMergeQueues>, project: String) -> Result<Vec<QueuedSession>, String> {
    let queue = queues.queue()?;
    blocking(move || {
        Ok(shown(queue.snapshot(&crate::core::canonical_project_ident(&project)?)?))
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

/// Whether the session of `record` may be archived now that its branch is
/// merged. Not one the user paused, put on hold or gave other work since. A
/// stopped session may. `activity` is as for [`standing_of`]. Pure.
fn may_archive(record: &SessionRecord, activity: Option<SessionActivity>) -> bool {
    !record.archived && !record.paused && !record.on_hold && activity.is_none_or(|a| a == SessionActivity::Waiting)
}

/// Whether the agent of the session of `record` is told about a conflict.
/// Never one that is stopped, paused or on hold: a message would set it
/// going again. Nor one that began other work since its merge was tried.
/// `activity` is as for [`standing_of`]. Pure.
fn takes_conflict(record: &SessionRecord, activity: Option<SessionActivity>) -> bool {
    activity == Some(SessionActivity::Waiting) && !record.paused && !record.on_hold
}

/// Send `conflict` to its session's agent, unless it must not be disturbed.
/// The record and the activity are read right before, and the session itself
/// refuses the message while paused, so a pause that comes in between holds
/// too. The chat has the conflict already, so an agent that is not told is
/// no error.
async fn deliver_conflict(sessions: &SessionRegistry, conflict: &UnsentConflict) -> Result<(), String> {
    let id = &conflict.session_id;
    let Some(record) = find_saved_record(id).await? else { return Ok(()) };
    if !takes_conflict(&record, sessions.agent_activity(id)) {
        return Ok(());
    }
    let text = conflict_message(conflict);
    match send_automatic_text(sessions, id, &text, PromptOrigin::MergeQueue).await {
        Ok(_) => Ok(()),
        Err(e) => after_failed_send(find_saved_record(id).await?.as_ref(), e),
    }
}

/// `error`, unless the session of `record` was paused, held or deleted while
/// the message was on its way, which is why it was not taken. Pure.
fn after_failed_send(record: Option<&SessionRecord>, error: String) -> Result<(), String> {
    match record {
        Some(record) if !record.paused && !record.on_hold => Err(error),
        _ => Ok(()),
    }
}

/// The saved record of session `id`, or `None` when it was deleted.
async fn find_saved_record(id: &str) -> Result<Option<SessionRecord>, String> {
    let id = id.to_string();
    blocking(move || TranscriptStore::default_location()?.find_record(&id)).await
}

/// Archive the merged session `id` as archiving by hand does, worktree
/// included, when [`may_archive`] allows it now.
async fn archive_merged(app: &AppHandle, id: &str) -> Result<(), String> {
    let Some(record) = find_saved_record(id).await? else { return Ok(()) };
    if !may_archive(&record, app.state::<SessionRegistry>().agent_activity(id)) {
        return Ok(());
    }
    let archived = archive_and_clean(app, id, true, ArchiveSource::MergeQueue).await;
    // The session's end refreshed the list before the archive was saved.
    announce_sessions_changed(app);
    archived.map(|_| ())
}

/// What a try to merge as the project's one git write came to. `None`:
/// another write runs there. Pure.
fn step_of(tried: Result<Option<QueueStep>, String>) -> QueueStep {
    match tried {
        Ok(Some(step)) => step,
        Ok(None) => QueueStep::Wait(MergeWait::GitBusy),
        Err(e) => QueueStep::Settled(failed_event(SessionGitAction::Merge, &e)),
    }
}

/// Check `queued` of session `session` of `project`, with everything read
/// afresh. Blocks.
fn check_item(project: &str, session: &str, queued: &QueuedBranch) -> Result<Checked, String> {
    let found = project_checkout(project, Some(session), None)?;
    refuse_project(&found.project)?;
    Ok(check_queued(&TrustStore::default_location()?, &found.checkout, found.merge_hints(), queued))
}

/// Try to merge `item` of `project`. The checks only read, so they run
/// beside the user's own git actions. Only the merge, with its last checks,
/// takes a turn as the project's one git write.
async fn merge_item(project: &str, item: &QueueItem, claim: impl FnOnce() -> bool + Send + 'static) -> QueueStep {
    if !item.repositories.is_empty() {
        return merge_set_item(project, item, claim).await;
    }
    let read = {
        let (project, session, queued) = (project.to_string(), item.session_id.clone(), item.work.clone());
        move || check_item(&project, &session, &queued)
    };
    let checked = match blocking(read.clone()).await {
        Ok(Checked::Done(step)) => return step,
        Err(e) => return step_of(Err(e)),
        Ok(checked) => checked,
    };
    let queued = item.work.clone();
    let tried = run_write_unless_busy(project, move |cancel| {
        // Another git action may have been about to keep the trust. None
        // runs now, so what is read here holds.
        let checked = if matches!(checked, Checked::Untrusted(_)) { read()? } else { checked };
        match checked {
            Checked::Merge(checked) => {
                Ok(merge_checked(&TrustStore::default_location()?, &checked, &queued, cancel, with_undo, claim))
            }
            Checked::Done(step) | Checked::Untrusted(step) => Ok(step),
        }
    })
    .await;
    step_of(tried)
}

/// [`merge_item`] for a session that works on several repositories. The
/// checks run with the merges, as the project's one git write, because all
/// of them must hold together.
async fn merge_set_item(project: &str, item: &QueueItem, claim: impl FnOnce() -> bool + Send + 'static) -> QueueStep {
    let (key, session, work) = (project.to_string(), item.session_id.clone(), item.repositories.clone());
    let tried = run_write_unless_busy(project, move |cancel| {
        let set = session_set(&key, &session)?.ok_or("This session no longer works on several repositories.")?;
        refuse_project(&set.project)?;
        let store = TrustStore::default_location()?;
        merge_set(&store, &set.record, &set.project, &set.dir, &work, cancel, with_undo, claim)
    })
    .await;
    step_of(tried.map(|tried| {
        tried.map(|merged| match merged {
            None => QueueStep::Withdrawn,
            Some(mut merge) => match merge.wait.take() {
                Some((name, wait)) => QueueStep::Wait(MergeWait::InRepository(name, Box::new(wait))),
                None => QueueStep::Set(merge),
            },
        })
    }))
}

/// [`QueueWork`] for one project's queue in the running app.
struct AppQueueWork {
    app: AppHandle,
    project: String,
}

impl QueueWork for AppQueueWork {
    async fn active(&self) -> Result<bool, String> {
        blocking(|| Ok(crate::core::read_settings()?.agent_sessions_enabled)).await
    }

    async fn standing(&self, session_id: &str) -> Standing {
        let found = find_saved_record(session_id).await;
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
        merge_item(&self.project, item, claim).await
    }

    async fn record(&self, session_id: &str, event: SessionEvent) {
        record_in_session(&self.app, session_id, event).await;
    }

    async fn send_back(&self, conflict: &UnsentConflict) {
        if let Err(e) = deliver_conflict(&self.app.state::<SessionRegistry>(), conflict).await {
            let message = format!("Automatic could not tell the agent about the conflict: {}", e);
            record_in_session(&self.app, &conflict.session_id, SessionEvent::Error { message }).await;
        }
    }

    async fn archive(&self, session_id: &str) {
        if let Err(e) = archive_merged(&self.app, session_id).await {
            let message = format!("The branch is merged, but Automatic could not archive this session: {}", e);
            record_in_session(&self.app, session_id, SessionEvent::Error { message }).await;
        }
    }

    async fn work_merged(&self, session_id: &str, events: &[SessionEvent], tick: Option<MoveTask>, archives: bool) {
        match archives {
            true => super::task_status::work_merged_before_archive(&self.app, session_id, events, tick).await,
            false => super::task_status::work_merged(&self.app, session_id, events, tick),
        }
    }

    fn box_unused(&self, session_id: &str, tick: MoveTask) {
        super::task_status::merge_unproven(&self.app, session_id, tick);
    }

    fn changed(&self) {
        announce(&self.app, &self.project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::choice::ModelChoice;
    use crate::agent_sessions::events::{GitStopReason, TurnStop};
    use crate::agent_sessions::pause::PAUSED_TEXT;
    use crate::agent_sessions::queued_merge::tests::{git, refusal, Fixture};
    use crate::commands::agent_sessions::{stop_before_change, tests::cat_spec};
    use std::sync::Mutex;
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
        let idle = Some(SessionActivity::Waiting);
        assert!(takes_conflict(&record(), idle));
        assert!(!takes_conflict(&record(), None), "stopped");
        assert!(!takes_conflict(&record(), Some(SessionActivity::Working)), "in a new turn");
        assert!(!takes_conflict(&SessionRecord { paused: true, ..record() }, idle), "paused");
        assert!(!takes_conflict(&SessionRecord { on_hold: true, ..record() }, idle), "on hold");
    }

    #[test]
    fn a_merged_session_is_archived_unless_the_user_went_on_or_set_it_aside() {
        let idle = Some(SessionActivity::Waiting);
        assert!(may_archive(&record(), idle));
        assert!(may_archive(&record(), None), "stopped");
        for busy in [SessionActivity::Working, SessionActivity::Question, SessionActivity::NeedsApproval] {
            assert!(!may_archive(&record(), Some(busy)), "{busy:?}");
        }
        assert!(!may_archive(&SessionRecord { paused: true, ..record() }, idle), "paused");
        assert!(!may_archive(&SessionRecord { on_hold: true, ..record() }, None), "on hold");
        assert!(!may_archive(&SessionRecord { archived: true, ..record() }, None), "archived already");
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
        let queue = |problem| QueueSnapshot {
            items: vec![QueueItem { waiting: Some("why".into()), agent_can_fix: true, ..item("a") }, QueueItem { archive_after: true, ..item("b") }],
            merging: Some("b".into()),
            problem,
        };
        // The page reads these names.
        let expected = serde_json::json!([
            { "sessionId": "a", "branch": "session/a", "into": "main", "waiting": "why", "agentCanFix": true, "merging": false, "archiveAfter": false },
            { "sessionId": "b", "branch": "session/b", "into": "main", "waiting": null, "agentCanFix": false, "merging": true, "archiveAfter": true },
        ]);
        assert_eq!(serde_json::to_value(shown(queue(None))).unwrap(), expected);
        let rows = shown(queue(Some("disk full".into())));
        assert!(rows.iter().all(|r| r.waiting.as_deref() == Some("disk full") && !r.agent_can_fix), "{rows:?}");
    }

    fn item(id: &str) -> QueueItem {
        QueueItem {
            session_id: id.into(),
            work: QueuedBranch { branch: format!("session/{id}"), head: "h".into(), into: "main".into() },
            added_at: "t".into(),
            waiting: None,
            agent_can_fix: false,
            archive_after: false,
            move_task: None,
            repositories: Vec::new(),
        }
    }

    #[test]
    fn a_busy_project_waits_and_a_failed_try_settles() {
        assert_eq!(step_of(Ok(None)), QueueStep::Wait(MergeWait::GitBusy));
        assert_eq!(step_of(Ok(Some(QueueStep::Withdrawn))), QueueStep::Withdrawn);
        assert_eq!(refusal(&step_of(Err("broken".into()))), "broken");
    }

    #[test]
    fn only_an_event_that_can_end_a_turn_looks_at_the_queue_again() {
        assert!(may_free_the_branch(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }));
        assert!(may_free_the_branch(&SessionEvent::Exited { code: None, requested: true }));
        assert!(!may_free_the_branch(&SessionEvent::TurnStarted));
    }

    /// A new project in `folder`. Returns its identifier.
    fn save_project(folder: &std::path::Path) -> String {
        let name = format!("queue-{}", uuid::Uuid::new_v4());
        let mut project = Project { name: name.clone(), directory: folder.display().to_string(), ..Default::default() };
        crate::core::prepare_new_project_keys(&mut project).unwrap();
        crate::core::save_project(&name, &serde_json::to_string(&project).unwrap()).unwrap();
        crate::core::canonical_project_ident(&name).unwrap()
    }

    #[tokio::test]
    async fn a_queued_session_whose_turn_ends_wakes_the_runner() {
        let dir = tempfile::tempdir().unwrap();
        let project = save_project(dir.path());
        let queue = SessionMergeQueue::at(dir.path().join("merge-queue.json"));
        queue.add(&project, item("a")).unwrap();
        let runners = QueueRunners::default();
        let signal = runners.wake(&project).unwrap();
        nudge_if_queued(&queue, &runners, &project, "other").unwrap();
        assert!(!signal.is_woken(), "a session that is not queued");
        nudge_if_queued(&queue, &runners, &project, "a").unwrap();
        assert!(signal.is_woken());
    }

    #[tokio::test]
    async fn every_saved_queue_is_woken() {
        let dir = tempfile::tempdir().unwrap();
        let queue = Arc::new(SessionMergeQueue::at(dir.path().join("merge-queue.json")));
        for project in ["one", "two"] {
            queue.add(project, item("a")).unwrap();
        }
        let mut woken = Vec::new();
        let wake = |project: &str| {
            woken.push(project.to_string());
            Ok(())
        };
        wake_saved(Arc::clone(&queue), wake).await.unwrap();
        assert_eq!(woken, ["one", "two"]);
    }

    /// The merge goes through the project's one write, and only when the
    /// project may be written to.
    #[tokio::test]
    async fn an_item_merges_only_when_its_project_is_free_and_may_change() {
        let repo = Fixture::new();
        let work = repo.session("one", "b.txt", "two\n");
        repo.trust_in(&TrustStore::default_location().unwrap());
        let project = save_project(&repo.project);
        let id = uuid::Uuid::new_v4().to_string();
        let folder = repo.worktree("one").display().to_string();
        let choice = ModelChoice { model: None, effort: None };
        let record = SessionRecord::new(&id, AgentKind::Claude, &project, &folder, &choice, PermissionMode::default(), "t");
        let record = SessionRecord { worktree_branch: Some(work.branch.clone()), ..record };
        TranscriptStore::default_location().unwrap().save_record(&record).unwrap();
        let queued = QueueItem { session_id: id.clone(), work: work.clone(), added_at: "t".into(), waiting: None, move_task: None, agent_can_fix: false, archive_after: false, repositories: Vec::new() };
        let before = repo.main_state();

        crate::core::set_project_archived(&project, true).unwrap();
        assert!(refusal(&merge_item(&project, &queued, || true).await).contains("project is archived"));
        assert!(read_work(&project, &id).unwrap_err().contains("project is archived"));
        crate::core::set_project_archived(&project, false).unwrap();
        crate::core::set_project_read_only(&project, true).unwrap();
        assert!(refusal(&merge_item(&project, &queued, || true).await).contains("project is read only"));
        assert!(read_work(&project, &id).unwrap_err().contains("project is read only"));
        crate::core::set_project_read_only(&project, false).unwrap();
        assert_eq!(repo.main_state(), before);

        // Another git action holds the project's write for the whole try.
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (started, running) = tokio::sync::oneshot::channel();
        let busy = project.clone();
        let other = tokio::spawn(async move {
            run_write_unless_busy(&busy, move |_| {
                started.send(()).unwrap();
                held.recv().map_err(|e| e.to_string())
            })
            .await
        });
        running.await.unwrap();
        let step = merge_item(&project, &queued, || panic!("the merge must not start")).await;
        assert_eq!(step, QueueStep::Wait(MergeWait::GitBusy));
        // The checks need no turn, so what else holds it up still shows.
        std::fs::write(repo.project.join("a.txt"), "edited\n").unwrap();
        let step = merge_item(&project, &queued, || true).await;
        assert_eq!(step, QueueStep::Wait(MergeWait::Uncommitted { into: "main".into() }));
        std::fs::write(repo.project.join("a.txt"), "one\n").unwrap();

        // A remote change by that action leaves the folder untrusted for a
        // moment, until the action keeps the trust.
        git(&repo.project, &["config", "core.sshCommand", "ssh -v"]);
        let step = merge_item(&project, &queued, || panic!("the merge must not start")).await;
        assert_eq!(step, QueueStep::Wait(MergeWait::GitBusy), "not settled while another action runs");
        release.send(()).unwrap();
        assert_eq!(other.await.unwrap(), Ok(Some(())));
        let step = merge_item(&project, &queued, || panic!("the merge must not start")).await;
        assert!(refusal(&step).contains("changed since you trusted it"), "{step:?}");
        repo.trust_in(&TrustStore::default_location().unwrap());

        assert_eq!(read_work(&project, &id).unwrap(), (project.clone(), (work, Vec::new())));
        let step = merge_item(&project, &queued, || true).await;
        assert!(matches!(step, QueueStep::Settled(SessionEvent::GitActed { .. })), "{step:?}");
        let step = merge_item(&project, &queued, || true).await;
        assert!(
            matches!(step, QueueStep::Settled(SessionEvent::GitStopped { reason: GitStopReason::NothingToDo, .. })),
            "{step:?}"
        );
    }

    #[tokio::test]
    async fn a_conflict_reaches_an_idle_agent_and_never_ends_a_pause() {
        let store = TranscriptStore::default_location().unwrap();
        let conflict = |id: &str| UnsentConflict { session_id: id.into(), work: item("a").work, files: vec!["a.txt".into()], repositories: Vec::new() };
        // Whether the record says paused, and whether the session itself is.
        for (recorded, live) in [(false, false), (true, true), (false, true)] {
            let id = uuid::Uuid::new_v4().to_string();
            store.save_record(&SessionRecord { id: id.clone(), paused: recorded, ..record() }).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let sessions = SessionRegistry::default();
            let events = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&events);
            let sink = Arc::new(move |_: &str, event: SessionEvent| seen.lock().unwrap().push(event));
            let mut spec = cat_spec(dir.path());
            spec.paused = live;
            sessions.start(AgentKind::Claude, &spec, &id, sink, Arc::new(|_: &str, _| {})).unwrap();
            let sent = deliver_conflict(&sessions, &conflict(&id)).await;
            let prompts: Vec<_> =
                events.lock().unwrap().iter().filter(|e| matches!(e, SessionEvent::UserPrompt { .. })).cloned().collect();
            match (recorded, live) {
                (false, false) => {
                    assert_eq!(sent, Ok(()));
                    assert!(matches!(&prompts[..], [SessionEvent::UserPrompt { origin: Some(PromptOrigin::MergeQueue), .. }]));
                }
                (true, _) => assert_eq!((sent, prompts.len()), (Ok(()), 0)),
                // The pause is not in the record yet, so the session refuses.
                (false, true) => assert_eq!((sent, prompts.len()), (Err(PAUSED_TEXT.to_string()), 0)),
            }
            stop_before_change(&sessions, &id).await.unwrap();
            let count = events.lock().unwrap().len();
            assert_eq!(deliver_conflict(&sessions, &conflict(&id)).await, Ok(()), "a stopped session is left alone");
            assert_eq!(events.lock().unwrap().len(), count);
        }
        let deleted = conflict(&uuid::Uuid::new_v4().to_string());
        assert_eq!(deliver_conflict(&SessionRegistry::default(), &deleted).await, Ok(()), "a deleted session");
    }

    #[test]
    fn a_failed_send_is_an_error_unless_the_user_paused_or_held_the_session() {
        assert_eq!(after_failed_send(Some(&record()), "stuck".into()), Err("stuck".into()));
        assert_eq!(after_failed_send(Some(&SessionRecord { paused: true, ..record() }), "stuck".into()), Ok(()));
        assert_eq!(after_failed_send(Some(&SessionRecord { on_hold: true, ..record() }), "stuck".into()), Ok(()));
        assert_eq!(after_failed_send(None, "stuck".into()), Ok(()));
    }

    #[tokio::test]
    async fn a_session_over_several_repositories_merges_from_the_queue() {
        use crate::agent_sessions::set_merge::{RepositoryMergeState, SetMerge};
        use crate::sync::session_sets::tests::{commit, SetProject};
        let f = SetProject::in_shared_home("queue-set");
        let set = f.create(&["crm", "web"], "session/one").unwrap();
        let store = TrustStore::default_location().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let choice = Default::default();
        let mut record = SessionRecord::new(&id, AgentKind::Claude, &f.name, &set.folder, &choice, PermissionMode::default(), "t");
        for made in &set.repositories {
            let folder = std::path::Path::new(&made.folder);
            std::fs::write(folder.join("new.txt"), "new").unwrap();
            commit(folder, "work");
            let main = f.root.join(&made.name);
            let print = crate::core::git_ops::GitRepo::open(&main).unwrap().unwrap().trust_scan().unwrap().fingerprint;
            store.trust_git(&main, Some(&crate::agent_sessions::trust::settings_fingerprint(&main)), &print).unwrap();
            let entry = serde_json::json!({ "name": made.name, "folder": made.folder, "branch": "session/one", "startBranch": "main" });
            record.repositories.push(serde_json::from_value(entry).unwrap());
        }
        TranscriptStore::default_location().unwrap().save_record(&record).unwrap();

        let (_, (work, repositories)) = read_work(&f.name, &id).unwrap();
        assert_eq!(repositories.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["crm", "web"]);
        let queued = QueueItem { session_id: id, work, repositories, ..item("one") };

        // A repository that waits holds up both, and names itself.
        std::fs::write(f.root.join("web/a.txt"), "not committed").unwrap();
        let step = merge_item(&f.name, &queued, || panic!("the merge must not start")).await;
        let QueueStep::Wait(wait) = &step else { panic!("{step:?}") };
        assert!(wait.to_string().starts_with("web: ") && wait.agent_can_fix(), "{wait}");
        std::fs::write(f.root.join("web/a.txt"), "one\n").unwrap();

        // One that cannot merge ends the try, with nothing merged.
        std::fs::write(f.root.join("web/new.txt"), "the user's own").unwrap();
        let step = merge_item(&f.name, &queued, || panic!("the merge must not start")).await;
        assert!(matches!(&step, QueueStep::Set(SetMerge { all_merged: false, .. })), "{step:?}");
        assert!(!f.root.join("crm/new.txt").exists());
        std::fs::remove_file(f.root.join("web/new.txt")).unwrap();

        assert_eq!(merge_item(&f.name, &queued, || false).await, QueueStep::Withdrawn);
        let QueueStep::Set(merge) = merge_item(&f.name, &queued, || true).await else { panic!("not merged") };
        assert!(merge.all_merged && merge.repositories.iter().all(|r| r.state == RepositoryMergeState::Merged), "{merge:?}");
        assert!(f.root.join("crm/new.txt").exists() && f.root.join("web/new.txt").exists());
    }
}
