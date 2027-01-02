//! Which status an event moves a task to, and why a change is not made.
//! Pure. Rules use a status's kind and its place in the team, never its name.

use serde::{Deserialize, Serialize};

use super::settings::{EventTarget, StatusUpdates};
use super::types::{TaskErrorKind, TaskStanding, TaskStatusKind, TeamStatus, TeamStatuses, TeamTargets};

/// What happened to a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveTrigger {
    Start,
    PullRequest,
    Merge,
    /// Written by a later version.
    #[serde(other)]
    Unknown,
}

/// Why a status was not changed, as a fixed code. The screens choose the
/// words, so a saved one holds nothing a tracker or a person wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveReason {
    // Settings.
    /// The Tasks plugin is off.
    PluginOff,
    /// The project never changes statuses.
    Never,
    /// Nothing is chosen for this event, or for the task's team.
    NoChange,
    /// The link, the tracker or the chosen status changed since.
    SettingsChanged,
    /// The chosen status is gone, or is of another team.
    TargetGone,
    /// An event cannot move a task to the chosen status.
    TargetNotAllowed,
    // The task.
    AlreadyThere,
    /// The task is further on, or at the same place.
    NotForward,
    /// The task is done or canceled.
    TaskClosed,
    TaskArchived,
    /// Its status is of a type this version does not know.
    UnknownStatus,
    /// It no longer has the status it was expected to have.
    StatusChanged,
    // The sessions.
    /// Another session of the task has work that is not merged.
    OtherSessionOpen,
    /// The session itself has work left.
    OwnWorkLeft,
    /// Git could not be read.
    WorkUnread,
    /// The session had no commits to merge when the user pressed Merge.
    NothingToMerge,
    // Failures.
    /// The tracker did not accept the key.
    KeyRefused,
    NoAccess,
    /// The account is missing or damaged.
    AccountUnusable,
    SecretStore,
    RateLimited,
    Unreachable,
    TimedOut,
    /// The task or its project is gone, or the key cannot see it.
    NotFound,
    BadReply,
    Failed,
    /// Written by a later version.
    #[serde(other)]
    Unknown,
}

impl From<TaskErrorKind> for MoveReason {
    fn from(kind: TaskErrorKind) -> Self {
        match kind {
            TaskErrorKind::InvalidKey | TaskErrorKind::KeyRefused => Self::KeyRefused,
            TaskErrorKind::NoAccess => Self::NoAccess,
            TaskErrorKind::AccountMissing | TaskErrorKind::AccountDamaged => Self::AccountUnusable,
            TaskErrorKind::SecretStore => Self::SecretStore,
            TaskErrorKind::RateLimited => Self::RateLimited,
            TaskErrorKind::Unreachable => Self::Unreachable,
            TaskErrorKind::TimedOut => Self::TimedOut,
            TaskErrorKind::NotFound | TaskErrorKind::SourceMissing => Self::NotFound,
            TaskErrorKind::BadReply => Self::BadReply,
            TaskErrorKind::NotSetUp | TaskErrorKind::UnreadableSettings => Self::SettingsChanged,
            TaskErrorKind::AlreadyAdded | TaskErrorKind::DifferentWorkspace | TaskErrorKind::Failed => Self::Failed,
        }
    }
}

impl StatusUpdates {
    /// What the user chose for `trigger`.
    pub fn target(&self, trigger: MoveTrigger) -> &EventTarget {
        match trigger {
            MoveTrigger::Start => &self.on_start,
            MoveTrigger::PullRequest => &self.on_pull_request,
            MoveTrigger::Merge => &self.on_merge,
            MoveTrigger::Unknown => &EventTarget::NoChange,
        }
    }
}

/// The status `trigger` moves a task of `team` to. By default a start uses
/// the team's first started status, a merge its first done one, and a pull
/// request the one the team itself uses for reviews.
pub fn target_of<'a>(
    trigger: MoveTrigger,
    chosen: &EventTarget,
    team: &'a TeamStatuses,
) -> Result<&'a TeamStatus, MoveReason> {
    let first = |kind| team.statuses.iter().find(|found| found.selectable && found.status.kind == kind);
    let found = match (chosen, trigger) {
        (EventTarget::NoChange, _) | (_, MoveTrigger::Unknown) => return Err(MoveReason::NoChange),
        (EventTarget::Statuses { by_team }, _) => {
            let id = by_team.get(&team.id).ok_or(MoveReason::NoChange)?;
            team.find(id).ok_or(MoveReason::TargetGone)?
        }
        (EventTarget::Default, MoveTrigger::Start) => first(TaskStatusKind::Started).ok_or(MoveReason::NoChange)?,
        (EventTarget::Default, MoveTrigger::Merge) => first(TaskStatusKind::Done).ok_or(MoveReason::NoChange)?,
        (EventTarget::Default, MoveTrigger::PullRequest) => {
            let id = team.review.as_deref().ok_or(MoveReason::NoChange)?;
            team.find(id).ok_or(MoveReason::TargetGone)?
        }
    };
    if !found.selectable || found.status.kind == TaskStatusKind::Canceled {
        return Err(MoveReason::TargetNotAllowed);
    }
    Ok(found)
}

/// Where the tasks of `team` go. `updates` is `None` when the project's
/// settings cannot be read, and then nothing says where a merged task goes.
///
/// The button on a merged task is a change by hand, so it is there whatever
/// the mode is. A project that chose no status for a merge gets the default.
pub fn targets_of(team: &TeamStatuses, updates: Option<&StatusUpdates>) -> TeamTargets {
    let id = |trigger, chosen: &EventTarget| target_of(trigger, chosen, team).map(|found| found.status.id.clone());
    let default = |trigger| id(trigger, &EventTarget::Default).ok();
    let merged = updates.and_then(|updates| match id(MoveTrigger::Merge, &updates.on_merge) {
        Err(MoveReason::NoChange) => default(MoveTrigger::Merge),
        found => found.ok(),
    });
    TeamTargets {
        default_start: default(MoveTrigger::Start),
        default_pull_request: default(MoveTrigger::PullRequest),
        default_merge: default(MoveTrigger::Merge),
        merged,
    }
}

/// Whether an event may move the task of `standing` to `target`: only
/// forward, and never away from done or canceled.
pub fn check_event_move(standing: &TaskStanding, target: &TeamStatus) -> Result<(), MoveReason> {
    if standing.archived {
        return Err(MoveReason::TaskArchived);
    }
    if standing.status.id == target.status.id {
        return Err(MoveReason::AlreadyThere);
    }
    let now = standing.team.find(&standing.status.id).filter(|now| now.status.recognized);
    let now = now.ok_or(MoveReason::UnknownStatus)?;
    match now.status.kind {
        TaskStatusKind::Done | TaskStatusKind::Canceled => Err(MoveReason::TaskClosed),
        _ if target.order <= now.order => Err(MoveReason::NotForward),
        _ => Ok(()),
    }
}

/// The status with the id `picked`, when the user may move the task of
/// `standing` there by hand. `shown` is the id of the status the user saw.
/// Any direction is allowed.
pub fn check_picked<'a>(standing: &'a TaskStanding, picked: &str, shown: &str) -> Result<&'a TeamStatus, MoveReason> {
    if standing.archived {
        return Err(MoveReason::TaskArchived);
    }
    let target = standing.team.find(picked).ok_or(MoveReason::TargetGone)?;
    if standing.status.id == picked {
        return Err(MoveReason::AlreadyThere);
    }
    if standing.status.id != shown {
        return Err(MoveReason::StatusChanged);
    }
    match target.selectable {
        true => Ok(target),
        false => Err(MoveReason::TargetNotAllowed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::tasks::{StatusUpdateMode, TaskStatus};
    use std::collections::BTreeMap;
    use TaskStatusKind::*;

    /// A team with one status for each of `kinds`, in that order, named by
    /// its place.
    fn team(kinds: &[TaskStatusKind]) -> TeamStatuses {
        let statuses = kinds.iter().enumerate().map(|(at, kind)| TeamStatus {
            status: TaskStatus { id: at.to_string(), name: "Same".into(), color: String::new(), kind: *kind, recognized: true },
            order: at as u32,
            selectable: true,
        });
        TeamStatuses { id: "team".into(), name: "Team".into(), statuses: statuses.collect(), review: None }
    }

    const FLOW: [TaskStatusKind; 8] = [Backlog, ToDo, ToDo, Started, Started, Done, Done, Canceled];

    fn standing(at: usize) -> TaskStanding {
        let team = team(&FLOW);
        TaskStanding {
            task_id: "t".into(),
            archived: false,
            status: team.statuses[at].status.clone(),
            team,
            read_at: crate::core::tasks::types::ReadAt::now(),
        }
    }

    #[test]
    fn an_event_moves_a_task_only_forward_and_never_once_it_is_closed() {
        for from in 0..FLOW.len() {
            for to in 0..FLOW.len() {
                let task = standing(from);
                let moved = check_event_move(&task, &task.team.statuses[to]);
                let expected = match FLOW[from] {
                    _ if from == to => Err(MoveReason::AlreadyThere),
                    Done | Canceled => Err(MoveReason::TaskClosed),
                    _ if to > from => Ok(()),
                    _ => Err(MoveReason::NotForward),
                };
                assert_eq!(moved, expected, "{from} to {to}");
            }
        }
    }

    #[test]
    fn a_task_that_cannot_be_judged_is_left_alone() {
        let target = team(&FLOW).statuses[5].clone();
        let archived = TaskStanding { archived: true, ..standing(3) };
        assert_eq!(check_event_move(&archived, &target), Err(MoveReason::TaskArchived));
        let mut unknown = standing(3);
        unknown.team.statuses[3].status.recognized = false;
        assert_eq!(check_event_move(&unknown, &target), Err(MoveReason::UnknownStatus));
        let mut elsewhere = standing(3);
        elsewhere.status.id = "of another team".into();
        assert_eq!(check_event_move(&elsewhere, &target), Err(MoveReason::UnknownStatus));
        let mut same_place = standing(3);
        same_place.team.statuses[4].order = 3;
        let next = same_place.team.statuses[4].clone();
        assert_eq!(check_event_move(&same_place, &next), Err(MoveReason::NotForward));
    }

    #[test]
    fn the_default_targets_come_from_the_kind_and_the_place() {
        let mut team = team(&FLOW);
        let of = |team: &TeamStatuses, trigger| target_of(trigger, &EventTarget::Default, team).map(|t| t.status.id.clone());
        assert_eq!(of(&team, MoveTrigger::Start), Ok("3".into()));
        assert_eq!(of(&team, MoveTrigger::Merge), Ok("5".into()));
        assert_eq!(of(&team, MoveTrigger::PullRequest), Err(MoveReason::NoChange));
        team.review = Some("4".into());
        assert_eq!(of(&team, MoveTrigger::PullRequest), Ok("4".into()));
        team.statuses.retain(|found| found.status.kind != Done);
        assert_eq!(of(&team, MoveTrigger::Merge), Err(MoveReason::NoChange));
        assert_eq!(of(&team, MoveTrigger::Unknown), Err(MoveReason::NoChange));
    }

    #[test]
    fn a_chosen_target_counts_only_for_its_own_team() {
        let team = team(&FLOW);
        let chosen = |team: &str, status: &str| EventTarget::Statuses { by_team: BTreeMap::from([(team.into(), status.into())]) };
        let of = |target: &EventTarget| target_of(MoveTrigger::Merge, target, &team).map(|t| t.status.id.clone());
        assert_eq!(of(&chosen("team", "6")), Ok("6".into()));
        assert_eq!(of(&chosen("other", "6")), Err(MoveReason::NoChange));
        assert_eq!(of(&chosen("team", "gone")), Err(MoveReason::TargetGone));
        assert_eq!(of(&chosen("team", "7")), Err(MoveReason::TargetNotAllowed), "canceled");
        assert_eq!(of(&EventTarget::NoChange), Err(MoveReason::NoChange));
    }

    #[test]
    fn a_merged_task_goes_where_the_project_chose_or_to_the_first_done_status() {
        let team = team(&FLOW);
        let merged = |mode, on_merge: EventTarget| targets_of(&team, Some(&StatusUpdates { mode, on_merge, ..Default::default() })).merged;
        let chosen = |team: &str, status: &str| EventTarget::Statuses { by_team: BTreeMap::from([(team.into(), status.into())]) };
        for mode in [StatusUpdateMode::Offer, StatusUpdateMode::Always, StatusUpdateMode::Never] {
            assert_eq!(merged(mode, EventTarget::Default).as_deref(), Some("5"));
            assert_eq!(merged(mode, EventTarget::NoChange).as_deref(), Some("5"));
            assert_eq!(merged(mode, chosen("team", "6")).as_deref(), Some("6"));
            assert_eq!(merged(mode, chosen("other", "6")).as_deref(), Some("5"));
            assert_eq!(merged(mode, chosen("team", "gone")), None, "never another status than the chosen one");
            assert_eq!(merged(mode, chosen("team", "7")), None);
        }
        let unread = targets_of(&team, None);
        assert_eq!(unread, TeamTargets { default_start: Some("3".into()), default_merge: Some("5".into()), ..Default::default() });
    }

    #[test]
    fn a_picked_status_may_go_any_way_from_the_one_that_was_shown() {
        for from in 0..FLOW.len() {
            for to in 0..FLOW.len() {
                let task = standing(from);
                let picked = check_picked(&task, &to.to_string(), &from.to_string()).map(|t| t.status.id.clone());
                let expected = if from == to { Err(MoveReason::AlreadyThere) } else { Ok(to.to_string()) };
                assert_eq!(picked, expected, "{from} to {to}");
            }
        }
        assert_eq!(check_picked(&standing(3), "5", "2").map(|_| ()), Err(MoveReason::StatusChanged));
        assert_eq!(check_picked(&standing(3), "gone", "3").map(|_| ()), Err(MoveReason::TargetGone));
        let mut reserved = standing(3);
        reserved.team.statuses[0].selectable = false;
        assert_eq!(check_picked(&reserved, "0", "3").map(|_| ()), Err(MoveReason::TargetNotAllowed));
    }

    #[test]
    fn a_reason_or_trigger_of_a_later_version_still_reads() {
        assert_eq!(serde_json::from_str::<MoveReason>("\"somethingNew\"").expect("reason"), MoveReason::Unknown);
        assert_eq!(serde_json::from_str::<MoveTrigger>("\"somethingNew\"").expect("trigger"), MoveTrigger::Unknown);
        assert_eq!(serde_json::to_string(&MoveReason::OtherSessionOpen).expect("json"), "\"otherSessionOpen\"");
    }
}
