//! Where a task and its sessions disagree. Pure, and worked out each time:
//! nothing here is stored.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::types::TaskStatusKind;

/// What the rules need to know about a task.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskFacts {
    pub id: String,
    pub kind: TaskStatusKind,
    /// As [`super::TaskStatus::recognized`]: `false` when `kind` is a guess.
    pub recognized: bool,
    pub assigned_to_me: bool,
}

impl TaskFacts {
    /// The kind, unless it is a guess.
    fn known_kind(&self) -> Option<TaskStatusKind> {
        self.recognized.then_some(self.kind)
    }

    /// Whether a rule needs the work of a linked session that is `archived`
    /// or not. Reading it takes several git calls.
    pub fn needs_work(&self, archived: bool) -> bool {
        match self.known_kind() {
            Some(TaskStatusKind::Started) => true,
            Some(TaskStatusKind::Done | TaskStatusKind::Canceled) => !archived,
            _ => false,
        }
    }
}

/// Where a session's work stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    Merged,
    /// Changes that are not committed, or commits that are not merged.
    Unmerged,
    NoWork,
    /// It could not be read, or nothing proves what became of it. Never
    /// shown as merged.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionWork {
    pub state: WorkState,
    /// When the work was merged, when that is known.
    pub merged_at: Option<DateTime<Utc>>,
}

impl SessionWork {
    pub fn of(state: WorkState) -> Self {
        Self { state, merged_at: None }
    }

    /// The work of one session over several repositories. What is unmerged
    /// or unknown in one of them holds for the session.
    pub fn combined(parts: &[SessionWork]) -> Self {
        let any = |state| parts.iter().any(|part| part.state == state);
        for state in [WorkState::Unmerged, WorkState::Unknown] {
            if any(state) {
                return Self::of(state);
            }
        }
        if any(WorkState::Merged) {
            return Self { state: WorkState::Merged, merged_at: latest_merge(parts.iter()) };
        }
        Self::of(WorkState::NoWork)
    }
}

/// The latest merge in `parts`, or `None` when one of them has no time.
fn latest_merge<'a>(parts: impl Iterator<Item = &'a SessionWork>) -> Option<DateTime<Utc>> {
    let times: Option<Vec<_>> =
        parts.filter(|part| part.state == WorkState::Merged).map(|part| part.merged_at).collect();
    times?.into_iter().max()
}

/// A session linked to a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedSession {
    pub session_id: String,
    pub task_id: String,
    pub archived: bool,
    pub work: SessionWork,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutOfStepReason {
    /// Started in the tracker, and all linked work is merged.
    Merged,
    /// Started and assigned to the user, with no session.
    NoSession,
    /// Done or canceled, with a session open that has unmerged work.
    SessionOpen,
}

/// A task that disagrees with its sessions. The screens choose the words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutOfStep {
    pub task_id: String,
    pub reason: OutOfStepReason,
    /// The sessions that were merged, or that are open. Empty for
    /// [`OutOfStepReason::NoSession`].
    pub session_ids: Vec<String>,
    /// For [`OutOfStepReason::Merged`]: the latest merge, when every one has
    /// a known time.
    pub merged_at: Option<DateTime<Utc>>,
}

/// The tasks in `tasks` that disagree with `sessions`, in the same order.
pub fn out_of_step(tasks: &[TaskFacts], sessions: &[LinkedSession]) -> Vec<OutOfStep> {
    tasks
        .iter()
        .filter_map(|task| {
            let linked: Vec<_> = sessions.iter().filter(|session| session.task_id == task.id).collect();
            match task.known_kind()? {
                TaskStatusKind::Started if linked.is_empty() => no_session(task),
                TaskStatusKind::Started => all_merged(task, &linked),
                TaskStatusKind::Done | TaskStatusKind::Canceled => session_open(task, &linked),
                TaskStatusKind::Backlog | TaskStatusKind::ToDo => None,
            }
        })
        .collect()
}

/// Whether a linked session whose work is at `work` says that the task may
/// not be finished yet.
pub fn holds_back(work: WorkState, archived: bool) -> bool {
    match work {
        WorkState::Merged => false,
        WorkState::Unmerged | WorkState::Unknown => true,
        // It may still be about to start.
        WorkState::NoWork => !archived,
    }
}

fn no_session(task: &TaskFacts) -> Option<OutOfStep> {
    // A teammate's sessions are on another computer.
    task.assigned_to_me.then(|| found(task, OutOfStepReason::NoSession, &[]))
}

fn all_merged(task: &TaskFacts, linked: &[&LinkedSession]) -> Option<OutOfStep> {
    if linked.iter().any(|session| holds_back(session.work.state, session.archived)) {
        return None;
    }
    let merged = in_state(linked, WorkState::Merged);
    if merged.is_empty() {
        return None;
    }
    let merged_at = latest_merge(merged.iter().map(|session| &session.work));
    Some(OutOfStep { merged_at, ..found(task, OutOfStepReason::Merged, &merged) })
}

fn session_open(task: &TaskFacts, linked: &[&LinkedSession]) -> Option<OutOfStep> {
    let mut open = in_state(linked, WorkState::Unmerged);
    open.retain(|session| !session.archived);
    (!open.is_empty()).then(|| found(task, OutOfStepReason::SessionOpen, &open))
}

fn in_state<'a>(linked: &[&'a LinkedSession], state: WorkState) -> Vec<&'a LinkedSession> {
    linked.iter().copied().filter(|session| session.work.state == state).collect()
}

fn found(task: &TaskFacts, reason: OutOfStepReason, sessions: &[&LinkedSession]) -> OutOfStep {
    OutOfStep {
        task_id: task.id.clone(),
        reason,
        session_ids: sessions.iter().map(|session| session.session_id.clone()).collect(),
        merged_at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use TaskStatusKind::*;
    use WorkState::*;

    fn task(kind: TaskStatusKind) -> TaskFacts {
        TaskFacts { id: "t1".into(), kind, recognized: true, assigned_to_me: true }
    }

    fn day(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, 9, 0, 0).single().expect("date")
    }

    fn session(id: &str, state: WorkState) -> LinkedSession {
        LinkedSession { session_id: id.into(), task_id: "t1".into(), archived: false, work: SessionWork::of(state) }
    }

    fn merged(id: &str, on: u32) -> LinkedSession {
        LinkedSession { work: SessionWork { state: Merged, merged_at: Some(day(on)) }, ..session(id, Merged) }
    }

    fn archived(session: LinkedSession) -> LinkedSession {
        LinkedSession { archived: true, ..session }
    }

    fn one(task: TaskFacts, sessions: &[LinkedSession]) -> Option<OutOfStep> {
        let mut found = out_of_step(&[task], sessions);
        assert!(found.len() <= 1);
        found.pop()
    }

    #[test]
    fn a_started_task_whose_work_is_all_merged_is_out_of_step() {
        let found = one(task(Started), &[merged("s1", 28), archived(merged("s2", 30))]).expect("found");
        assert_eq!(found.reason, OutOfStepReason::Merged);
        assert_eq!(found.session_ids, ["s1", "s2"]);
        assert_eq!(found.merged_at, Some(day(30)));
        // A teammate's task counts too: the merged session is on this machine.
        assert!(one(TaskFacts { assigned_to_me: false, ..task(Started) }, &[merged("s1", 28)]).is_some());
    }

    #[test]
    fn one_session_that_is_not_known_to_be_merged_holds_it_back() {
        for state in [Unmerged, Unknown] {
            assert_eq!(one(task(Started), &[merged("s1", 28), session("s2", state)]), None, "{state:?}");
            assert_eq!(one(task(Started), &[merged("s1", 28), archived(session("s2", state))]), None, "{state:?}");
            assert_eq!(one(task(Started), &[session("s1", state)]), None, "{state:?} alone");
        }
    }

    #[test]
    fn a_session_with_no_work_holds_it_back_only_while_it_is_not_archived() {
        assert_eq!(one(task(Started), &[merged("s1", 28), session("s2", NoWork)]), None);
        let found = one(task(Started), &[merged("s1", 28), archived(session("s2", NoWork))]).expect("found");
        assert_eq!(found.session_ids, ["s1"]);
        assert_eq!(one(task(Started), &[archived(session("s1", NoWork))]), None, "nothing was merged");
    }

    #[test]
    fn a_merge_with_no_known_time_gives_no_time() {
        let found = one(task(Started), &[merged("s1", 28), session("s2", Merged)]).expect("found");
        assert_eq!((found.reason, found.merged_at), (OutOfStepReason::Merged, None));
    }

    #[test]
    fn only_my_own_started_task_needs_a_session() {
        let found = one(task(Started), &[]).expect("found");
        assert_eq!((found.reason, found.session_ids.len()), (OutOfStepReason::NoSession, 0));
        assert_eq!(one(TaskFacts { assigned_to_me: false, ..task(Started) }, &[]), None, "a teammate's");
        assert_eq!(one(task(Started), &[archived(session("s1", Unmerged))]), None, "an archived session is one");
        let other = LinkedSession { task_id: "t2".into(), ..session("s1", Unmerged) };
        assert!(one(task(Started), &[other]).is_some(), "another task's session is not");
        for kind in [Backlog, ToDo] {
            assert_eq!(one(task(kind), &[]), None, "{kind:?}");
            assert_eq!(one(task(kind), &[merged("s1", 28)]), None, "{kind:?}");
        }
    }

    #[test]
    fn a_closed_task_with_open_unmerged_work_is_out_of_step() {
        for kind in [Done, Canceled] {
            let found = one(task(kind), &[merged("s1", 28), session("s2", Unmerged)]).expect("found");
            assert_eq!(found.reason, OutOfStepReason::SessionOpen);
            assert_eq!(found.session_ids, ["s2"]);
            for state in [Merged, NoWork, Unknown] {
                assert_eq!(one(task(kind), &[session("s1", state)]), None, "{kind:?} {state:?}");
            }
            assert_eq!(one(task(kind), &[archived(session("s1", Unmerged))]), None, "it is not open");
            assert_eq!(one(task(kind), &[]), None);
        }
    }

    #[test]
    fn a_guessed_kind_gives_no_result() {
        for kind in [Backlog, Started, Done] {
            let guessed = TaskFacts { recognized: false, ..task(kind) };
            assert_eq!(one(guessed.clone(), &[]), None);
            assert_eq!(one(guessed.clone(), &[session("s1", Unmerged)]), None);
            assert!(!guessed.needs_work(false));
        }
    }

    #[test]
    fn several_repositories_are_merged_only_together() {
        let at = |state, on: Option<u32>| SessionWork { state, merged_at: on.map(day) };
        let combined = |parts: &[SessionWork]| {
            let work = SessionWork::combined(parts);
            (work.state, work.merged_at)
        };
        assert_eq!(combined(&[at(Merged, Some(28)), at(Merged, Some(30)), at(NoWork, None)]), (Merged, Some(day(30))));
        assert_eq!(combined(&[at(Merged, Some(28)), at(Merged, None)]), (Merged, None));
        assert_eq!(combined(&[at(Merged, Some(28)), at(Unknown, None)]), (Unknown, None));
        assert_eq!(combined(&[at(Unknown, None), at(Unmerged, None)]), (Unmerged, None));
        assert_eq!(combined(&[]), (NoWork, None));
    }
}
