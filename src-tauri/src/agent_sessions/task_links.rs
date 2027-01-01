//! The tracker tasks sessions are linked to: which link is allowed, how a
//! project's tasks compare with its sessions, and the linked task as the
//! session's agent reads it.
//!
//! The link is on the session's record. Nothing about a task is stored, and
//! nothing here is added to a session's messages or instructions.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::transcript::SessionRecord;
use crate::core::tasks::linear::LinearClient;
use crate::core::tasks::{
    out_of_step, read_project_task, read_task_tracker, task_for_agent, LinkedSession, OutOfStep, SessionWork, TaskError,
    TaskErrorKind, TaskFacts, TaskLink, TaskTracker, WorkState,
};

/// Refuse `link` for a session of `project` unless the Tasks plugin is on
/// and the link is of the tracker and account the project uses now. Blocks.
pub fn check_link(project: &str, link: &TaskLink) -> Result<(), String> {
    link.check()?;
    if !tasks_are_on()? {
        return Err("The Tasks plugin is off. Turn it on to link a session to a task.".into());
    }
    let ident = crate::core::canonical_project_ident(project)?;
    match read_task_tracker(&ident).map_err(|e| e.message)? {
        Some(tracker) if link.uses(&tracker) => Ok(()),
        Some(_) => Err("The project's tasks now come from another account. Refresh the tasks and try again.".into()),
        None => Err("This project has no task tracker yet.".into()),
    }
}

/// Refuse a link for a run of an orchestrator, which has no work of its own.
pub fn check_can_link(record: &SessionRecord) -> Result<(), String> {
    match record.orchestrator_run {
        Some(_) => Err("This is a run of an orchestrator, so it cannot be linked to a task.".into()),
        None => Ok(()),
    }
}

/// Whether the Tasks plugin is on.
pub(super) fn tasks_are_on() -> Result<bool, String> {
    crate::core::is_app_plugin_enabled(crate::plugins::tasks::PLUGIN_ID)
}

// ── Tasks and sessions compared ──────────────────────────────────────────

/// How a project's tasks and its sessions compare.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTaskSessions {
    /// The tasks that disagree with their sessions, in the order given.
    pub out_of_step: Vec<OutOfStep>,
    /// Every session with a link, archived ones included.
    pub links: Vec<SessionTaskLink>,
    /// The sessions with no task that could have one: not archived, and no
    /// run or review of an orchestrator.
    pub without_task: Vec<String>,
}

/// A session and the task it is linked to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTaskLink {
    pub session_id: String,
    pub link: TaskLink,
    pub archived: bool,
    /// `None` when it was not read, because no rule needs it: the task is
    /// not in the list, or its status and the session make no difference.
    pub work: Option<WorkState>,
    /// When the work was merged, when that is known.
    pub merged_at: Option<DateTime<Utc>>,
}

/// Compare `tasks`, read with `account`, with those of `records` that are
/// sessions of the project with identifier `ident`. `work_of` reads where a
/// session's work stands. Refused when the project's tasks no longer come
/// from `account`, since the list is then of another tracker. Blocks.
pub fn project_task_sessions(
    ident: &str,
    account: &str,
    tasks: &[TaskFacts],
    records: &[SessionRecord],
    work_of: impl Fn(&SessionRecord) -> SessionWork,
) -> Result<ProjectTaskSessions, TaskError> {
    let Some(tracker) = read_task_tracker(ident)?.filter(|tracker| tracker.account() == account) else {
        return Err(TaskError::failed("The project's tasks no longer come from this account. Refresh the tasks."));
    };
    let records = sessions_of(ident, records);
    let mut links = Vec::new();
    let mut linked = Vec::new();
    for (record, link) in records.iter().filter_map(|record| Some((*record, record.task_link.as_ref()?))) {
        let task = tasks.iter().find(|task| link.tracker == tracker.name() && task.id == link.task_id);
        let work = task.filter(|task| task.needs_work(record.archived)).map(|_| work_of(record));
        links.push(SessionTaskLink {
            session_id: record.id.clone(),
            link: link.clone(),
            archived: record.archived,
            work: work.map(|work| work.state),
            merged_at: work.and_then(|work| work.merged_at),
        });
        if task.is_some() {
            linked.push(LinkedSession {
                session_id: record.id.clone(),
                task_id: link.task_id.clone(),
                archived: record.archived,
                work: work.unwrap_or(SessionWork::of(WorkState::Unknown)),
            });
        }
    }
    let could_have_one = |record: &&&SessionRecord| {
        record.task_link.is_none() && !record.archived && record.orchestrator_run.is_none() && record.reviews.is_none()
    };
    let without_task = records.iter().filter(could_have_one).map(|record| record.id.clone()).collect();
    Ok(ProjectTaskSessions { out_of_step: out_of_step(tasks, &linked), links, without_task })
}

/// The sessions of the project `ident` in `records`. A record names its
/// project by key or name.
fn sessions_of<'a>(ident: &str, records: &'a [SessionRecord]) -> Vec<&'a SessionRecord> {
    let mut known: HashMap<&str, bool> = HashMap::new();
    records
        .iter()
        .filter(|record| {
            *known.entry(record.project.as_str()).or_insert_with(|| {
                // A session can outlive its project, which then has no identifier.
                crate::core::canonical_project_ident(&record.project).is_ok_and(|found| found == ident)
            })
        })
        .collect()
}

// ── The linked task, for the agent ───────────────────────────────────────

/// The task a session's agent may read now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadableTask {
    ident: String,
    link: TaskLink,
    /// The link can outlive a change of tracker, and the read uses this one.
    tracker: TaskTracker,
}

/// The accounts whose key the system secret store did not give to a
/// background read, by an agent or for a status change. Each read can show
/// the keychain dialog, so nothing in the background reads again until the
/// user's own read worked.
static LOCKED_ACCOUNTS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

fn locked_accounts() -> std::sync::MutexGuard<'static, HashSet<String>> {
    LOCKED_ACCOUNTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether the secret store refused the key of `account` and no read by the
/// user has worked since. Nothing in the background may read then.
pub(super) fn is_locked(account: &str) -> bool {
    locked_accounts().contains(account)
}

/// Keep `error`, from a read or write with `account`, in mind when it says
/// that the secret store refused the key.
pub(super) fn note_failure(account: &str, error: TaskErrorKind) {
    if error == TaskErrorKind::SecretStore {
        locked_accounts().insert(account.to_string());
    }
}

/// The user read tasks of the project with identifier `ident`, so the key
/// of its account can be read again.
pub fn user_read_tasks(ident: &str) {
    // Without a tracker there is nothing to unlock.
    if let Ok(Some(tracker)) = read_task_tracker(ident) {
        locked_accounts().remove(tracker.account());
    }
}

const KEY_LOCKED: &str = "The task was not read, because Automatic could not get the tracker's API key from the system's secret store. \
     Ask the user to open Tasks in Automatic. Do not call this again before they did.";

/// The task `record`'s session is linked to, or why its agent cannot read
/// one, as text for the agent. Sends nothing. Blocks.
pub fn readable_task(record: &SessionRecord) -> Result<ReadableTask, String> {
    let gone = || "This session's project or its task settings could not be read in Automatic, so the task was not read.";
    if !tasks_are_on().map_err(|_| gone())? {
        return Err("The Tasks plugin is off in Automatic, so no task can be read. Only the user can turn it on.".into());
    }
    let Some(link) = record.task_link.clone() else {
        return Err("This session is not linked to a task. Only the user can link it, in Automatic.".into());
    };
    let ident = crate::core::canonical_project_ident(&record.project).map_err(|_| gone())?;
    let tracker = read_task_tracker(&ident).map_err(|_| gone())?.filter(|tracker| link.uses(tracker));
    let Some(tracker) = tracker else {
        return Err(format!(
            "This session is linked to {}, but its project's tasks no longer come from the tracker account the link was made with. \
             Ask the user to link the session again.",
            link.key
        ));
    };
    if locked_accounts().contains(&link.account) {
        return Err(KEY_LOCKED.into());
    }
    Ok(ReadableTask { ident, link, tracker })
}

/// Read `task` from its tracker, as text for the agent. The caller checks
/// afterwards that the session may still read it.
pub async fn read_for_agent(client: &LinearClient, task: &ReadableTask) -> Result<String, String> {
    match read_project_task(client, &task.ident, &task.link.task_id).await {
        Ok(detail) => Ok(task_for_agent(&detail, &uuid::Uuid::new_v4().simple().to_string())),
        Err(error) => {
            note_failure(&task.link.account, error.kind);
            Err(failure_for_agent(&error, &task.link.key))
        }
    }
}

/// Why a read failed, for the agent. Only the kind is used: the message is
/// for the user and can name files on this machine.
fn failure_for_agent(error: &TaskError, key: &str) -> String {
    let why = match error.kind {
        TaskErrorKind::SecretStore => return KEY_LOCKED.into(),
        TaskErrorKind::RateLimited => {
            let until = error.retry_at.map(|at| format!(" before {}", at.to_rfc3339())).unwrap_or_default();
            return format!("{key} was not read: the tracker takes no more requests for now. Do not try again{until}.");
        }
        TaskErrorKind::NotFound | TaskErrorKind::SourceMissing => "the tracker no longer has it, or the user's key cannot see it.",
        TaskErrorKind::NoAccess => "the user's API key may not read it.",
        TaskErrorKind::KeyRefused | TaskErrorKind::InvalidKey => {
            "the tracker did not accept the user's API key. Ask the user to replace it in Automatic, under Library > Integrations."
        }
        TaskErrorKind::AccountMissing | TaskErrorKind::AccountDamaged => {
            "its tracker account is missing or damaged in Automatic. Ask the user to open Tasks in Automatic."
        }
        TaskErrorKind::NotSetUp | TaskErrorKind::UnreadableSettings => {
            "this project's task tracker is not set up in Automatic. Ask the user to open Tasks in Automatic."
        }
        TaskErrorKind::Unreachable | TaskErrorKind::TimedOut => "the tracker could not be reached. You can try again later.",
        TaskErrorKind::BadReply => "the tracker's answer could not be read. You can try again later.",
        TaskErrorKind::AlreadyAdded | TaskErrorKind::DifferentWorkspace | TaskErrorKind::Failed => "something failed in Automatic.",
    };
    format!("{key} was not read: {why}")
}

#[cfg(test)]
#[path = "task_links_tests.rs"]
mod tests;
