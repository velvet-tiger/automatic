//! Whether a session's work is merged, and when, for the rules that compare
//! tasks with their sessions ([`crate::core::tasks::out_of_step`]).
//!
//! [`next_step`](super::next_step) says where the work stands while its
//! branch exists. A session whose worktree and branch are both gone is
//! finished there, whether its work was merged or thrown away. So merged
//! needs proof here: the session's own record of the merge, or the reflog of
//! the branch it merges into. Anything without proof is unknown.
//!
//! Two limits follow. Commits added after a merge and then deleted with the
//! branch still read as merged. A squash merge leaves no proof.
//!
//! Read-only.

use std::collections::HashSet;
use std::path::Path;

use chrono::{DateTime, Utc};

use super::events::{SessionEvent, SessionGitAction};
use super::guarded_git::{is_commit_hash, GuardedGit, ReflogEntry};
use super::next_step::{next_step_for, NextStep, NextStepState};
use super::transcript::SessionRecord;
use crate::core::git_guard::git_install;
use crate::core::tasks::{SessionWork, WorkState};
use crate::core::Project;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "see whether a session's work is merged";

/// Where the work of `record`'s session stands. `read_events` reads its
/// transcript, which can be large, and is called only when the branch is
/// gone. What cannot be read is logged and unknown. Blocks on git.
pub fn session_work(
    record: &SessionRecord,
    project: &Project,
    read_events: impl FnOnce() -> Result<Vec<SessionEvent>, String>,
) -> SessionWork {
    read_work(record, project, read_events).unwrap_or_else(|e| {
        eprintln!("[automatic] could not tell whether the work of session {} is merged: {}", record.id, e);
        SessionWork::of(WorkState::Unknown)
    })
}

fn read_work(
    record: &SessionRecord,
    project: &Project,
    read_events: impl FnOnce() -> Result<Vec<SessionEvent>, String>,
) -> Result<SessionWork, String> {
    let step = next_step_for(record, project)?;
    let finished = |step: &NextStep| step.state == NextStepState::Finished;
    let events = match finished(&step) || step.repositories.iter().any(|repository| finished(&repository.step)) {
        true => read_events()?,
        false => Vec::new(),
    };
    if record.repositories.is_empty() {
        return checkout_work(record, project, &step, &events, None);
    }
    let parts = record.repositories.iter().map(|repository| {
        let name = &repository.name;
        match step.repositories.iter().find(|found| found.name == *name) {
            Some(found) if found.unread => Ok(SessionWork::of(WorkState::Unknown)),
            Some(found) => checkout_work(&record.for_repository(repository), project, &found.step, &events, Some(name)),
            None if step.left_alone.contains_key(name) => Ok(SessionWork::of(WorkState::NoWork)),
            // Nothing was read there, such as in a folder that is gone.
            None => Ok(SessionWork::of(WorkState::Unknown)),
        }
    });
    Ok(SessionWork::combined(&parts.collect::<Result<Vec<_>, String>>()?))
}

/// The work of one checkout, whose next step is `step`. `repository` is its
/// name in a session over several.
fn checkout_work(
    record: &SessionRecord,
    project: &Project,
    step: &NextStep,
    events: &[SessionEvent],
    repository: Option<&str>,
) -> Result<SessionWork, String> {
    match step.state {
        NextStepState::Uncommitted | NextStepState::Unmerged => Ok(SessionWork::of(WorkState::Unmerged)),
        NextStepState::Untouched | NextStepState::Clean => Ok(SessionWork::of(WorkState::NoWork)),
        NextStepState::None => Ok(SessionWork::of(WorkState::Unknown)),
        NextStepState::Merged => merged_branch(step),
        NextStepState::Finished => finished_work(record, project, events, repository),
    }
}

/// The work on a branch that is still there, and that the branch it merges
/// into has all of.
fn merged_branch(step: &NextStep) -> Result<SessionWork, String> {
    let (Some(branch), Some(main), Some(install)) = (&step.branch, &step.main_branch, git_install()) else {
        return Ok(SessionWork::of(WorkState::Unknown));
    };
    let git = GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?;
    if !git.reflog(branch)?.iter().any(|entry| adds_work(&entry.subject, main)) {
        // It only caught up with `main`.
        return Ok(SessionWork::of(WorkState::NoWork));
    }
    let having = git.commits_on_the_way(branch, main)?;
    Ok(merged_at(first_with(&git.reflog(main)?, &having)))
}

fn merged_at(merged_at: Option<DateTime<Utc>>) -> SessionWork {
    SessionWork { state: WorkState::Merged, merged_at }
}

/// Whether the reflog entry `subject` of a session's branch added work to
/// it, rather than making it, moving it or catching up with `main`.
fn adds_work(subject: &str, main: &str) -> bool {
    if let Some(merged) = subject.strip_prefix("merge ") {
        let from = merged.split(':').next().unwrap_or_default();
        // A hash does not say whose commit it was.
        return from != main && !from.ends_with(&format!("/{main}")) && !is_commit_hash(from);
    }
    ["commit", "cherry-pick", "revert", "am"].iter().any(|action| {
        subject.strip_prefix(action).is_some_and(|rest| rest.starts_with([':', ' ']))
    })
}

/// When a branch first had one of `commits`, from its reflog, newest first.
/// `None` when even the oldest entry has one: it was there before that.
fn first_with(reflog: &[ReflogEntry], commits: &HashSet<String>) -> Option<DateTime<Utc>> {
    let at = reflog.iter().rposition(|entry| commits.contains(&entry.commit))?;
    (at + 1 < reflog.len()).then(|| reflog[at].at)
}

/// The work of a session whose worktree and branch are gone: merged with
/// proof, else unknown.
fn finished_work(
    record: &SessionRecord,
    project: &Project,
    events: &[SessionEvent],
    repository: Option<&str>,
) -> Result<SessionWork, String> {
    let unknown = Ok(SessionWork::of(WorkState::Unknown));
    let (Some(branch), Some(install)) = (&record.worktree_branch, git_install()) else { return unknown };
    let repo = crate::core::session_main_checkout(Path::new(&project.directory), Path::new(&record.folder));
    let git = GuardedGit::open(install, &repo, PURPOSE)?;
    let Some(main) = git.merge_branch(record.merge_hints(project))?.found() else { return unknown };
    let started = DateTime::parse_from_rfc3339(&record.started_at).map_err(|e| format!("its start time: {e}"))?;
    let mut reflog = git.reflog(&main)?;
    reflog.retain(|entry| entry.at >= started);

    let saved = record.work_state.filter(|_| repository.is_none());
    let history = MergedInto { git: &git, main: &main, reflog: &reflog };
    let Some(proof) = merge_proof(branch, recorded_merge(branch, events, repository, saved), &history)? else { return unknown };
    let Some(other) = &record.worktree_other_branch else { return Ok(merged_at(proof.at)) };
    // Still there, it is merged: the session would not be finished otherwise.
    if git.has_local_branch(other)? {
        return Ok(merged_at(None));
    }
    Ok(match merge_proof(other, recorded_merge(other, events, repository, None), &history)? {
        Some(second) => merged_at(proof.at.zip(second.at).map(|(a, b)| a.max(b))),
        None => SessionWork::of(WorkState::Unknown),
    })
}

/// Proof that a branch was merged.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MergeProof {
    /// `None` when the proof does not say.
    at: Option<DateTime<Utc>>,
}

/// The branch a session's work merges into.
struct MergedInto<'a> {
    git: &'a GuardedGit<'a>,
    main: &'a str,
    /// Its moves since the session started, newest first.
    reflog: &'a [ReflogEntry],
}

/// Proof that `branch` was merged and that the merge was not undone since:
/// from the reflog, else from the merge the session `recorded`.
fn merge_proof(branch: &str, recorded: Option<RecordedMerge>, into: &MergedInto) -> Result<Option<MergeProof>, String> {
    for entry in into.reflog.iter().filter(|entry| merges(entry, branch)) {
        if into.git.has_in_history(&entry.commit, into.main)? {
            return Ok(Some(MergeProof { at: Some(entry.at) }));
        }
    }
    let Some(recorded) = recorded else { return Ok(None) };
    let Some(commit) = recorded.commit else { return Ok(Some(MergeProof { at: None })) };
    if !into.git.has_in_history(&commit, into.main)? {
        return Ok(None);
    }
    Ok(Some(MergeProof { at: into.reflog.iter().rfind(|entry| entry.commit == commit).map(|entry| entry.at) }))
}

/// Whether `entry` of the reflog of the branch merged into is a merge of
/// `branch`. A merge Automatic runs names a commit there, and the branch in
/// the merge commit's own subject.
fn merges(entry: &ReflogEntry, branch: &str) -> bool {
    let subject = entry.subject.as_str();
    if subject.strip_prefix("merge ").and_then(|rest| rest.strip_prefix(branch)).is_some_and(|rest| rest.starts_with(':')) {
        return true;
    }
    let is_merge = subject.starts_with("commit (merge):") || (subject.starts_with("merge ") && subject.contains(": Merge made by"));
    let names = |start: &str, ends: &[&str]| {
        let rest = entry.commit_subject.strip_prefix(start);
        rest.is_some_and(|rest| rest.is_empty() || ends.iter().any(|end| rest.starts_with(end)))
    };
    is_merge && (names(&format!("Merge branch '{branch}'"), &[" into "]) || names(&format!("Merge {branch}"), &[" (by orchestrator "]))
}

/// A merge the session's transcript holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordedMerge {
    /// The commit the merge left. `None` when a check only found the work
    /// merged.
    commit: Option<String>,
}

/// The last merge of `branch` in `events`, unless later work followed it.
/// `saved` is the state on the record, which a check can change without an
/// event. A state is for the whole session, so it proves nothing about one
/// `repository` of several.
fn recorded_merge(
    branch: &str,
    events: &[SessionEvent],
    repository: Option<&str>,
    saved: Option<NextStepState>,
) -> Option<RecordedMerge> {
    let mut merge = None;
    // A branch that only caught up with the main one also reads as merged.
    let mut worked = false;
    let last = saved.map(|state| SessionEvent::WorkStateChanged { state });
    for event in events.iter().chain(&last) {
        let event = match event {
            SessionEvent::InRepository { repository: name, event } if Some(name.as_str()) == repository => &**event,
            other => other,
        };
        match event {
            SessionEvent::GitActed { action: SessionGitAction::Merge, branch: Some(merged), commit: Some(commit), .. } if merged == branch => {
                merge = Some(RecordedMerge { commit: Some(commit.clone()) });
            }
            SessionEvent::GitActed { action: SessionGitAction::Commit | SessionGitAction::Amend, .. }
            | SessionEvent::WorkStateChanged { state: NextStepState::Uncommitted | NextStepState::Unmerged } => {
                worked = true;
                merge = None;
            }
            SessionEvent::WorkStateChanged { state: NextStepState::Merged } if worked && repository.is_none() => {
                merge = merge.or(Some(RecordedMerge { commit: None }));
            }
            SessionEvent::ProjectMoved { .. } => {
                worked = false;
                merge = None;
            }
            _ => {}
        }
    }
    merge
}

#[cfg(test)]
#[path = "session_work_tests.rs"]
mod tests;
