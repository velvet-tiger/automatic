//! Merging a session that works on several repositories: every repository,
//! or none.
//!
//! Each repository's merge is one queued merge ([`super::queued_merge`]),
//! pinned to the commit the user saw. All of them are checked first, and
//! nothing is merged while one cannot. Git has no transaction across
//! repositories, so a merge can still fail once others are done. Those stay
//! merged, the rest are not tried, and the result says which is which. A
//! later merge finds the finished ones merged and passes over them.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::events::{GitStopReason, SessionEvent, SessionGitAction};
use super::queued_merge::{check_queued, conflict_event, merge_checked, refused, work_now, Checked, CheckedMerge, MergeWait, QueueStep, QueuedBranch};
use super::session_git::GitCheckout;
use super::transcript::SessionRecord;
use super::trust::TrustStore;
use crate::core::git_ops::write::{CancelFlag, WriteRepo};
use crate::core::git_ops::branches::MergeHints;
use crate::core::git_ops::GitRepo;
use crate::core::Project;

/// One repository's part of a merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryWork {
    pub name: String,
    #[serde(flatten)]
    pub work: QueuedBranch,
}

/// One repository of the session, and where its merge runs.
struct SetCheckout {
    name: String,
    checkout: GitCheckout,
    view: SessionRecord,
}

/// Where one repository stands, before a merge or after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum RepositoryMergeState {
    /// It can merge now. Only before a merge.
    #[serde(rename_all = "camelCase")]
    Ready { commits: u64 },
    /// It merged. Only after a merge.
    Merged,
    /// The other branch has every commit already.
    NothingToMerge,
    /// It cannot merge now, for this reason. Nothing was started in it.
    Blocked { reason: String },
    /// Its branch conflicts in these files. Nothing was merged in it.
    Conflicts { files: Vec<String> },
    /// Its merge started and did not finish.
    Failed { reason: String },
    /// It could merge, but another repository could not, so it was not tried.
    NotTried,
}

/// One repository's result, in the session's order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryMerge {
    pub name: String,
    pub branch: Option<String>,
    pub into: Option<String>,
    /// The commit that merges. Pass it back to merge exactly this.
    pub head: Option<String>,
    #[serde(flatten)]
    pub state: RepositoryMergeState,
}

/// What one try to merge a session's repositories came to.
#[derive(Debug, Clone, PartialEq)]
pub struct SetMerge {
    pub repositories: Vec<RepositoryMerge>,
    /// The chat's record of it, each event about one repository.
    pub events: Vec<SessionEvent>,
    /// Set when nothing merged and what holds it up passes by itself or once
    /// the user acts: the repository, and why it waits.
    pub wait: Option<(String, MergeWait)>,
    /// Nothing is left to merge in any repository.
    pub all_merged: bool,
}

/// The repositories of `record`'s session that still have a worktree or a
/// branch, in the project folder `project_dir`. Refused for a session that
/// does not run in a session set. Blocks.
fn set_checkouts(record: &SessionRecord, project_dir: &Path) -> Result<Vec<SetCheckout>, String> {
    if !record.runs_in_set() {
        return Err("This session has no worktrees of its own to merge. Use the project's Git area.".to_string());
    }
    let mut found = Vec::new();
    for repository in &record.repositories {
        let view = record.for_repository(repository);
        let checkout = GitCheckout::for_session(&view, project_dir);
        if !checkout.dir().is_dir() && branch_gone(&checkout, repository.branch.as_deref())? {
            // Its worktree and branch were removed, which ends its work.
            continue;
        }
        found.push(SetCheckout { name: repository.name.clone(), checkout, view });
    }
    Ok(found)
}

/// Whether the main checkout of `checkout` no longer has `branch`.
fn branch_gone(checkout: &GitCheckout, branch: Option<&str>) -> Result<bool, String> {
    let (Some(branch), Some(main)) = (branch, GitRepo::open(checkout.project_dir())?) else { return Ok(false) };
    Ok(main.resolve(&format!("refs/heads/{branch}"))?.is_none())
}

/// What merging `record`'s session would do in each repository now, read
/// without changing anything but trust records, as [`check_queued`] does.
/// Blocks.
pub fn preview_set(store: &TrustStore, record: &SessionRecord, project: &Project, project_dir: &Path) -> Result<Vec<RepositoryMerge>, String> {
    let checkouts = set_checkouts(record, project_dir)?;
    Ok(checkouts
        .iter()
        .map(|repository| {
            let hints = repository.view.merge_hints(project);
            let (work, merged) = match work_now(&repository.checkout, hints) {
                Ok(found) => found,
                Err(reason) => return result_of(&repository.name, None, RepositoryMergeState::Blocked { reason }),
            };
            let state = match merged {
                true => RepositoryMergeState::NothingToMerge,
                false => match check_whole(store, &repository.checkout, hints, &work) {
                    Checked::Merge(checked) => RepositoryMergeState::Ready { commits: checked.commits() },
                    Checked::Done(step) | Checked::Untrusted(step) => stopped_state(&step),
                },
            };
            result_of(&repository.name, Some(&work), state)
        })
        .collect())
}

/// The work `record`'s session would merge now, one entry per repository
/// that has any. Refused when a repository cannot be read or could never
/// merge, or none has commits to merge. Blocks.
pub fn set_work(record: &SessionRecord, project: &Project, project_dir: &Path) -> Result<Vec<RepositoryWork>, String> {
    let mut work = Vec::new();
    for repository in set_checkouts(record, project_dir)? {
        let (found, merged) = work_now(&repository.checkout, repository.view.merge_hints(project))
            .map_err(|e| format!("{}: {}", repository.name, e))?;
        if !merged {
            work.push(RepositoryWork { name: repository.name, work: found });
        }
    }
    if work.is_empty() {
        return Err("No repository of this session has commits to merge.".to_string());
    }
    Ok(work)
}

/// Merge `wanted`, the work the user saw or queued, for `record`'s session.
/// Run it as the project's one git write, so nothing the project's own
/// actions do comes between the checks and the merges. Every repository of
/// the session is checked, also one that is not in `wanted`: commits it
/// gained since would otherwise stay behind unseen. `prepare` readies each
/// writer, such as with an undo log. `claim` is called once, right before
/// the first merge starts, and stops them all by returning false: `Ok(None)`
/// then. An error means that nothing was merged. Blocks.
#[allow(clippy::too_many_arguments)]
pub fn merge_set(
    store: &TrustStore,
    record: &SessionRecord,
    project: &Project,
    project_dir: &Path,
    wanted: &[RepositoryWork],
    cancel: CancelFlag,
    prepare: impl for<'a> Fn(WriteRepo<'a>) -> Result<WriteRepo<'a>, String>,
    claim: impl FnOnce() -> bool,
) -> Result<Option<SetMerge>, String> {
    let checkouts = set_checkouts(record, project_dir)?;
    if let Some(gone) = wanted.iter().find(|work| !checkouts.iter().any(|c| c.name == work.name)) {
        return Err(format!("{} has no worktree or branch of this session any more. Look again before you merge.", gone.name));
    }
    let checks: Vec<RepositoryCheck> = checkouts.iter().map(|checkout| check_repository(store, checkout, project, wanted)).collect();
    if checks.iter().any(|check| matches!(check.found, Found::Stopped(_))) {
        return Ok(Some(nothing_merged(checks)));
    }
    if !checks.iter().any(|check| matches!(check.found, Found::Ready(_))) {
        return Ok(Some(nothing_left(checks)));
    }
    if !claim() {
        return Ok(None);
    }
    Ok(Some(merge_in_order(store, checks, cancel, prepare)))
}

/// [`check_queued`], and also whether git would refuse the merge once it
/// starts because of files it does not track.
fn check_whole(store: &TrustStore, checkout: &GitCheckout, hints: MergeHints, work: &QueuedBranch) -> Checked {
    let checked = match check_queued(store, checkout, hints, work) {
        Checked::Merge(checked) => checked,
        stopped => return stopped,
    };
    let reason = match checked.untracked_in_the_way(work) {
        Ok(files) => match files.first() {
            None => return Checked::Merge(checked),
            Some(first) => {
                let first = crate::sync::shown_path(first);
                let more = if files.len() > 1 { format!(" and {} more", files.len() - 1) } else { String::new() };
                format!("The merge would write over files that git does not track in the folder {} is checked out in: {first}{more}. Move or commit them first.", work.into)
            }
        },
        Err(e) => e,
    };
    Checked::Done(QueueStep::Settled(refused(work, &reason)))
}

/// What the check of one repository found.
enum Found {
    Ready(CheckedMerge),
    /// The other branch has all its commits.
    Merged,
    Stopped(QueueStep),
}

struct RepositoryCheck {
    name: String,
    work: Option<QueuedBranch>,
    found: Found,
}

fn check_repository(store: &TrustStore, repository: &SetCheckout, project: &Project, wanted: &[RepositoryWork]) -> RepositoryCheck {
    let hints = repository.view.merge_hints(project);
    let name = repository.name.clone();
    let Some(work) = wanted.iter().find(|work| work.name == name).map(|work| work.work.clone()) else {
        // It had nothing to merge when the user looked.
        return match work_now(&repository.checkout, hints) {
            Ok((work, true)) => RepositoryCheck { name, work: Some(work), found: Found::Merged },
            Ok((work, false)) => {
                let reason = "It has gained commits since you chose to merge. Look again before you merge.";
                let step = QueueStep::Settled(refused(&work, reason));
                RepositoryCheck { name, work: Some(work), found: Found::Stopped(step) }
            }
            Err(reason) => {
                let step = QueueStep::Settled(super::session_git::failed_event(SessionGitAction::Merge, &reason));
                RepositoryCheck { name, work: None, found: Found::Stopped(step) }
            }
        };
    };
    let found = match check_whole(store, &repository.checkout, hints, &work) {
        Checked::Merge(checked) => Found::Ready(checked),
        Checked::Done(QueueStep::Settled(event)) if nothing_to_do(&event) => Found::Merged,
        Checked::Done(step) | Checked::Untrusted(step) => Found::Stopped(step),
    };
    RepositoryCheck { name, work: Some(work), found }
}

/// Run each ready merge in turn and stop at the first that does not finish.
fn merge_in_order(
    store: &TrustStore,
    checks: Vec<RepositoryCheck>,
    cancel: CancelFlag,
    prepare: impl for<'a> Fn(WriteRepo<'a>) -> Result<WriteRepo<'a>, String>,
) -> SetMerge {
    let mut merge = SetMerge { repositories: Vec::new(), events: Vec::new(), wait: None, all_merged: false };
    let mut stopped_in: Option<String> = None;
    for RepositoryCheck { name, work, found } in checks {
        let state = match (found, &work, &stopped_in) {
            (Found::Ready(checked), Some(work), None) => {
                let step = merge_checked(store, &checked, work, cancel.clone(), &prepare, || true);
                let state = finished_state(&step);
                merge.events.extend(step_events(&step, work).into_iter().map(|event| event.in_repository(Some(&name))));
                if !matches!(state, RepositoryMergeState::Merged | RepositoryMergeState::NothingToMerge) {
                    stopped_in = Some(name.clone());
                }
                state
            }
            (Found::Ready(_), Some(work), Some(other)) => {
                merge.events.push(refused(work, &not_tried_text(other)).in_repository(Some(&name)));
                RepositoryMergeState::NotTried
            }
            _ => RepositoryMergeState::NothingToMerge,
        };
        merge.repositories.push(result_of(&name, work.as_ref(), state));
    }
    merge.all_merged = stopped_in.is_none();
    merge
}

/// The result when a check stopped the merge before anything changed.
fn nothing_merged(checks: Vec<RepositoryCheck>) -> SetMerge {
    let mut merge = SetMerge { repositories: Vec::new(), events: Vec::new(), wait: None, all_merged: false };
    // A wait only holds the whole session up while nothing else ends the try.
    let mut lasting = false;
    for RepositoryCheck { name, work, found } in checks {
        let state = match found {
            Found::Ready(_) => RepositoryMergeState::NotTried,
            Found::Merged => RepositoryMergeState::NothingToMerge,
            Found::Stopped(step) => {
                let state = stopped_state(&step);
                match step {
                    QueueStep::Wait(wait) => {
                        merge.wait.get_or_insert((name.clone(), wait));
                    }
                    step => {
                        lasting = true;
                        let events = match (&step, &work) {
                            (QueueStep::Settled(event), _) => vec![event.clone()],
                            (step, Some(work)) => step_events(step, work),
                            _ => Vec::new(),
                        };
                        merge.events.extend(events.into_iter().map(|event| event.in_repository(Some(&name))));
                    }
                }
                state
            }
        };
        merge.repositories.push(result_of(&name, work.as_ref(), state));
    }
    if lasting {
        merge.wait = None;
    }
    merge
}

/// The result when every repository is merged already.
fn nothing_left(checks: Vec<RepositoryCheck>) -> SetMerge {
    let repositories: Vec<RepositoryMerge> = checks
        .iter()
        .map(|check| result_of(&check.name, check.work.as_ref(), RepositoryMergeState::NothingToMerge))
        .collect();
    let first = checks.iter().find_map(|check| check.work.as_ref());
    let events = first
        .map(|work| SessionEvent::GitStopped {
            action: SessionGitAction::Merge,
            reason: GitStopReason::NothingToDo,
            branch: Some(work.branch.clone()),
            into: Some(work.into.clone()),
            conflicts: 0,
            nothing_merged: false,
            error: None,
        })
        .into_iter()
        .collect();
    SetMerge { repositories, events, wait: None, all_merged: true }
}

fn result_of(name: &str, work: Option<&QueuedBranch>, state: RepositoryMergeState) -> RepositoryMerge {
    RepositoryMerge {
        name: name.to_string(),
        branch: work.map(|w| w.branch.clone()),
        into: work.map(|w| w.into.clone()),
        head: work.map(|w| w.head.clone()),
        state,
    }
}

fn not_tried_text(other: &str) -> String {
    format!("The merge stopped in {other}, so this repository was not merged. Merge the session again to finish it.")
}

/// Whether `event` records that there was nothing to merge.
fn nothing_to_do(event: &SessionEvent) -> bool {
    matches!(event, SessionEvent::GitStopped { reason: GitStopReason::NothingToDo, .. })
}

/// Why a repository's check stopped, as the user reads it.
fn stopped_state(step: &QueueStep) -> RepositoryMergeState {
    match step {
        QueueStep::Settled(event) if nothing_to_do(event) => RepositoryMergeState::NothingToMerge,
        QueueStep::Conflicts(files) => RepositoryMergeState::Conflicts { files: files.clone() },
        QueueStep::Wait(wait) => RepositoryMergeState::Blocked { reason: wait.to_string() },
        QueueStep::Settled(event) => RepositoryMergeState::Blocked { reason: event_reason(event) },
        QueueStep::HalfMerged(events) => RepositoryMergeState::Blocked { reason: last_reason(events) },
        QueueStep::Set(_) | QueueStep::Withdrawn => RepositoryMergeState::NotTried,
    }
}

/// What a merge that was started came to.
fn finished_state(step: &QueueStep) -> RepositoryMergeState {
    match step {
        QueueStep::Settled(SessionEvent::GitActed { .. }) => RepositoryMergeState::Merged,
        QueueStep::HalfMerged(events) => RepositoryMergeState::Failed { reason: last_reason(events) },
        step => match stopped_state(step) {
            RepositoryMergeState::Blocked { reason } => RepositoryMergeState::Failed { reason },
            state => state,
        },
    }
}

fn last_reason(events: &[SessionEvent]) -> String {
    events.last().map(event_reason).unwrap_or_else(|| "The merge did not finish.".to_string())
}

fn event_reason(event: &SessionEvent) -> String {
    match event {
        SessionEvent::GitStopped { error: Some(error), .. } => error.clone(),
        SessionEvent::GitActed { note: Some(note), .. } => note.clone(),
        _ => "The merge did not finish.".to_string(),
    }
}

/// The chat's record of `step`, which merging `work` came to.
fn step_events(step: &QueueStep, work: &QueuedBranch) -> Vec<SessionEvent> {
    match step {
        QueueStep::Settled(event) => vec![event.clone()],
        QueueStep::Conflicts(files) => vec![conflict_event(work, files.len(), true)],
        QueueStep::HalfMerged(events) => events.clone(),
        QueueStep::Wait(wait) => vec![refused(work, &wait.to_string())],
        QueueStep::Set(_) | QueueStep::Withdrawn => Vec::new(),
    }
}

/// The files in conflict of `merge`, each with its repository's name in
/// front, as a path in the session folder.
pub fn conflict_files(merge: &SetMerge) -> Vec<String> {
    merge
        .repositories
        .iter()
        .filter_map(|repository| match &repository.state {
            RepositoryMergeState::Conflicts { files } => Some(files.iter().map(|file| format!("{}/{}", repository.name, file))),
            _ => None,
        })
        .flatten()
        .collect()
}

#[cfg(test)]
#[path = "set_merge_tests.rs"]
mod tests;
