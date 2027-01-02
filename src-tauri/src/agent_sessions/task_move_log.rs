//! What a session's transcript says about changes of its task's status.
//!
//! Each change is a [`TaskMove`] entry, and each step of it is saved as one
//! more event with the same id. The last step is where it stands. The
//! transcript is the only proof that a change was sent, so it is what keeps
//! a restart or a repeated check from sending it again. An entry holds ids
//! and status names, and no other text of a task.
//!
//! Pure: everything here works on events that were read already.

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

use super::events::{is_format_or_separator, PromptOrigin, SessionEvent, SessionGitAction};
use crate::core::tasks::{MoveReason, MoveTrigger, TaskLink, TaskStatus};

/// How long a press of the bar's Merge button counts. An agent can wait for
/// tests or for an answer, but a merge days later is not what was pressed.
pub const PRESS_LIFETIME: Duration = Duration::hours(24);

/// The longest status name kept, in characters.
const MAX_STATUS_NAME: usize = 80;

/// A ticked box that changes the task's status: what the user saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveTask {
    pub task_id: String,
    /// The status the box named.
    pub status_id: String,
    /// The box started unticked because of other work, and the user ticked it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub even_if_others_open: bool,
}

/// A status, as an entry names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusName {
    pub id: String,
    pub name: String,
}

impl From<&TaskStatus> for StatusName {
    fn from(status: &TaskStatus) -> Self {
        let name = status.name.chars().filter(|c| !c.is_control() && !is_format_or_separator(*c)).take(MAX_STATUS_NAME).collect();
        Self { id: status.id.clone(), name }
    }
}

/// A commit the user asked to merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressedCommit {
    /// For a session that works on several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub commit: String,
    /// The branch it was to be merged into, as it was at the press. What a
    /// later look finds can differ: the project's settings and the branch
    /// checked out both have a say in it. Without one, nothing is proven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
}

/// Where a change stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveStep {
    /// The user pressed the bar's Merge button. The change is made once the
    /// agent has merged `commits`.
    Pressed,
    /// That press no longer counts.
    Withdrawn,
    /// The session asks the user.
    Offered,
    Declined,
    /// Saved before the tracker is asked. When it is the last step, whether
    /// the status changed is not known.
    Sending,
    Done,
    AlreadyThere,
    /// A rule stopped it.
    Skipped,
    Failed,
    /// It was sent, and nothing says whether it arrived.
    Unconfirmed,
    /// As `Sending`, for an undo.
    Undoing,
    Undone,
    UndoFailed,
    /// Written by a later version.
    #[serde(other)]
    Unknown,
}

/// One step of a change of the status of a session's task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskMove {
    /// The same in every step of one change.
    pub id: String,
    pub trigger: MoveTrigger,
    pub link: TaskLink,
    pub step: MoveStep,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<MoveReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<StatusName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<StatusName>,
    /// The commit a merge by Automatic left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_commit: Option<String>,
    /// For [`MoveStep::Pressed`]: what has to reach the main branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<PressedCommit>,
    /// The ticked box, or the accepted question. `None` when the change
    /// needed none, or the user was not asked yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<MoveTask>,
    /// When, in epoch milliseconds.
    pub at_ms: i64,
}

impl TaskMove {
    pub fn new(id: String, trigger: MoveTrigger, link: TaskLink, step: MoveStep) -> Self {
        Self {
            id,
            trigger,
            link,
            step,
            reason: None,
            from: None,
            to: None,
            merge_commit: None,
            commits: Vec::new(),
            tick: None,
            at_ms: Utc::now().timestamp_millis(),
        }
    }

    /// The next step of the same change, at this moment.
    pub fn next(&self, step: MoveStep) -> Self {
        Self {
            step,
            reason: None,
            commits: Vec::new(),
            at_ms: Utc::now().timestamp_millis(),
            ..self.clone()
        }
    }

    pub fn because(self, reason: MoveReason) -> Self {
        Self { reason: Some(reason), ..self }
    }

    pub fn between(self, from: Option<&TaskStatus>, to: Option<&TaskStatus>) -> Self {
        Self { from: from.map(StatusName::from), to: to.map(StatusName::from), ..self }
    }

    pub fn can_retry(&self) -> bool {
        matches!(self.step, MoveStep::Sending | MoveStep::Failed | MoveStep::Unconfirmed)
    }

    /// Only a status Automatic set can be taken back.
    pub fn can_undo(&self) -> bool {
        matches!(self.step, MoveStep::Done | MoveStep::Undoing | MoveStep::UndoFailed)
    }

    fn is_about(&self, trigger: MoveTrigger, link: &TaskLink) -> bool {
        self.trigger == trigger && same_task(&self.link, link)
    }
}

/// Whether both links name one task, read with one account.
pub fn same_task(a: &TaskLink, b: &TaskLink) -> bool {
    (&a.tracker, &a.account, &a.task_id) == (&b.tracker, &b.account, &b.task_id)
}

/// Whether both links name one task, whatever key reads it.
pub fn same_issue(a: &TaskLink, b: &TaskLink) -> bool {
    (&a.tracker, &a.task_id) == (&b.tracker, &b.task_id)
}

/// Every change in `events` at its last step, in the order they began.
pub fn moves(events: &[SessionEvent]) -> Vec<TaskMove> {
    let mut found: Vec<TaskMove> = Vec::new();
    for entry in events.iter().filter_map(entry_of) {
        match found.iter_mut().find(|known| known.id == entry.id) {
            Some(known) => *known = entry.clone(),
            None => found.push(entry.clone()),
        }
    }
    found
}

/// The change `id` at its last step.
pub fn find_move(events: &[SessionEvent], id: &str) -> Option<TaskMove> {
    events.iter().rev().filter_map(entry_of).find(|entry| entry.id == id).cloned()
}

fn entry_of(event: &SessionEvent) -> Option<&TaskMove> {
    match event {
        SessionEvent::TaskStatusUpdated(entry) => Some(entry),
        _ => None,
    }
}

/// Whether `trigger` was dealt with before for the task of `link`. A start
/// and a pull request count once in a session. A merge counts once for its
/// commit, and not at all when a press already covered it.
pub fn is_dealt_with(events: &[SessionEvent], trigger: MoveTrigger, link: &TaskLink, merge_commit: Option<&str>) -> bool {
    let mut about = events.iter().filter_map(entry_of).filter(|entry| entry.is_about(trigger, link));
    match trigger {
        MoveTrigger::Merge => {
            about.any(|entry| merge_commit.is_some() && entry.merge_commit.as_deref() == merge_commit)
                || merge_commit.is_some_and(|commit| press_covered(events, link, commit))
        }
        _ => about.next().is_some(),
    }
}

/// Whether a press sent its change for the work that Automatic's own merge
/// `commit` merged: after that merge, or before it with no work in between.
fn press_covered(events: &[SessionEvent], link: &TaskLink, commit: &str) -> bool {
    let is_merge = |event: &SessionEvent| {
        matches!(inner(event), SessionEvent::GitActed { action: SessionGitAction::Merge, commit: Some(made), .. } if made == commit)
    };
    let Some(merged) = events.iter().rposition(is_merge) else { return false };
    let sent = |event: &SessionEvent| {
        entry_of(event).is_some_and(|entry| {
            entry.step == MoveStep::Sending && entry.merge_commit.is_none() && entry.is_about(MoveTrigger::Merge, link)
        })
    };
    let Some(sent) = events.iter().rposition(sent) else { return false };
    sent > merged || !events[sent..merged].iter().any(adds_work)
}

/// The entry to tell the user that a merge with a ticked box changed
/// nothing because no merge of Automatic's own was proven: `None` when the
/// task of `link` was dealt with since the last work, else the commit of the
/// last own merge that holds all of the work, if there is one.
pub fn unproven_merge(events: &[SessionEvent], link: &TaskLink) -> Option<Option<String>> {
    let worked = events.iter().rposition(adds_work).map_or(0, |at| at + 1);
    let since = &events[worked..];
    let dealt_with = |event: &SessionEvent| {
        entry_of(event).is_some_and(|entry| {
            !matches!(entry.step, MoveStep::Pressed | MoveStep::Withdrawn) && entry.is_about(MoveTrigger::Merge, link)
        })
    };
    if since.iter().any(dealt_with) {
        return None;
    }
    Some(since.iter().rev().find_map(|event| match inner(event) {
        SessionEvent::GitActed { action: SessionGitAction::Merge, commit, .. } => commit.clone(),
        _ => None,
    }))
}

/// Whether more work can have come with `event`.
fn adds_work(event: &SessionEvent) -> bool {
    matches!(
        inner(event),
        SessionEvent::UserPrompt { .. }
            | SessionEvent::TurnStarted
            | SessionEvent::GitActed { action: SessionGitAction::Commit | SessionGitAction::Amend, .. }
    )
}

/// `event`, or the one it holds about one repository.
fn inner(event: &SessionEvent) -> &SessionEvent {
    match event {
        SessionEvent::InRepository { event, .. } => event,
        other => other,
    }
}

/// The press of the bar's Merge button that still counts, if any.
///
/// It stops counting when:
/// - any message goes to the agent after it, by the user or an orchestrator,
///   because what follows is then no longer only what was pressed. Another
///   press is such a message. The session saves a press right after its own
///   message, so no later one can be taken for that;
/// - the user merges with one of Automatic's own buttons, which has a tick
///   box of its own;
/// - the session gets another task or project.
///
/// The caller also checks its age, [`PRESS_LIFETIME`], and the settings.
pub fn pending_press(events: &[SessionEvent]) -> Option<TaskMove> {
    let mut pending: Option<TaskMove> = None;
    for event in events {
        match inner(event) {
            SessionEvent::TaskStatusUpdated(entry) if entry.step == MoveStep::Pressed => {
                pending = Some((**entry).clone());
            }
            SessionEvent::TaskStatusUpdated(entry) if pending.as_ref().is_some_and(|press| press.id == entry.id) => pending = None,
            SessionEvent::UserPrompt { origin, .. } if !continues_the_work(origin.as_ref()) => pending = None,
            SessionEvent::GitActed { action: SessionGitAction::Merge, .. }
            | SessionEvent::GitStopped { action: SessionGitAction::Merge, .. }
            | SessionEvent::TaskLinkChanged { .. }
            | SessionEvent::ProjectMoved { .. } => pending = None,
            _ => {}
        }
    }
    pending
}

/// Whether a message from `origin` only sets the agent going again on what
/// it was doing: after a restart or a pause, or when its turn in a queue
/// came.
fn continues_the_work(origin: Option<&PromptOrigin>) -> bool {
    matches!(origin, Some(PromptOrigin::Automatic | PromptOrigin::Pause | PromptOrigin::Queue))
}

/// Whether `press` is young enough at `now`, and no link or setting was
/// changed after it. `changed` are the times of those changes.
pub fn press_is_current(press: &TaskMove, now: DateTime<Utc>, changed: &[Option<DateTime<Utc>>]) -> bool {
    let Some(at) = DateTime::from_timestamp_millis(press.at_ms) else { return false };
    now - at < PRESS_LIFETIME && !changed.iter().flatten().any(|changed| *changed > at)
}

#[cfg(test)]
#[path = "task_move_log_tests.rs"]
mod tests;
