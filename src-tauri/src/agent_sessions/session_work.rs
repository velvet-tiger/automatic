//! Whether a session's work is merged, and when, for the rules that compare
//! tasks with their sessions ([`crate::core::tasks::out_of_step`]).
//!
//! [`next_step`](super::next_step) finds a branch merged when the main one
//! has all its commits, which is also true after a reset threw them away. And
//! a session whose worktree and branch are both gone is finished there,
//! whatever became of its work. So merged needs proof here. While the branch
//! exists, the main one must have every commit the branch was ever at. Once
//! it is gone, the session's own record of the merge or the reflog of the
//! main branch must show it. Anything without proof is unknown.
//!
//! `docs/plugins.md` lists the known limits.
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
    let here = match step.state {
        NextStepState::Uncommitted | NextStepState::Unmerged => return Ok(SessionWork::of(WorkState::Unmerged)),
        NextStepState::None => return Ok(SessionWork::of(WorkState::Unknown)),
        NextStepState::Finished => return finished_work(record, project, events, repository),
        NextStepState::Untouched | NextStepState::Clean => SessionWork::of(WorkState::NoWork),
        NextStepState::Merged => match (&step.branch, &step.main_branch, git_install()) {
            (Some(branch), Some(main), Some(install)) => {
                branch_work(&GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?, branch, main)?
            }
            _ => SessionWork::of(WorkState::Unknown),
        },
    };
    Ok(match first_branch_work(record, step)? {
        Some(first) => SessionWork::combined(&[here, first]),
        None => here,
    })
}

/// The work on the branch the session's worktree was made on, when another
/// one is checked out there now. `None` when there is no such branch, or
/// when it only got another name.
fn first_branch_work(record: &SessionRecord, step: &NextStep) -> Result<Option<SessionWork>, String> {
    let (Some(first), Some(now), Some(main), Some(install)) =
        (&record.worktree_branch, &step.branch, &step.main_branch, git_install())
    else {
        return Ok(None);
    };
    if first == now {
        return Ok(None);
    }
    let git = GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?;
    if git.has_local_branch(first)? {
        return branch_work(&git, first, main).map(Some);
    }
    let renamed = format!("Branch: renamed refs/heads/{first} to ");
    if git.reflog(now)?.iter().any(|entry| entry.subject.starts_with(&renamed)) {
        return Ok(None);
    }
    // The transcript was not read for this, so a merge only it knows of is
    // unknown here.
    let reflog = since_start(record, git.reflog(main)?)?;
    gone_branch_work(first, None, &MergedInto { git: &git, main, reflog: &reflog }).map(Some)
}

/// The work on local branch `branch`. It is merged only when `main` has
/// every commit the branch was ever at. Commits that a reset, an amend or a
/// rebase took off it make it unknown: they may be replaced, on another
/// branch or thrown away, and git does not say which.
fn branch_work(git: &GuardedGit, branch: &str, main: &str) -> Result<SessionWork, String> {
    if !git.is_merged_into(branch, main)? {
        return Ok(SessionWork::of(WorkState::Unmerged));
    }
    let moves = git.reflog(branch)?;
    let commits: HashSet<&str> = moves.iter().map(|entry| entry.commit.as_str()).collect();
    // No reflog, no way to tell.
    if moves.is_empty() || git.has_commits_outside(&commits, main)? {
        return Ok(SessionWork::of(WorkState::Unknown));
    }
    if !moves.iter().any(|entry| adds_work(&entry.subject, main)) {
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

/// The entries of `reflog` since `record`'s session started.
fn since_start(record: &SessionRecord, mut reflog: Vec<ReflogEntry>) -> Result<Vec<ReflogEntry>, String> {
    let started = DateTime::parse_from_rfc3339(&record.started_at).map_err(|e| format!("its start time: {e}"))?;
    reflog.retain(|entry| entry.at >= started);
    Ok(reflog)
}

/// The work of a session whose worktree and branch are gone.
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
    let reflog = since_start(record, git.reflog(&main)?)?;
    let into = MergedInto { git: &git, main: &main, reflog: &reflog };
    let first = gone_branch_work(branch, recorded_merge(branch, events, repository), &into)?;
    let Some(other) = &record.worktree_other_branch else { return Ok(first) };
    let second = match git.has_local_branch(other)? {
        true => branch_work(&git, other, &main)?,
        false => gone_branch_work(other, recorded_merge(other, events, repository), &into)?,
    };
    Ok(SessionWork::combined(&[first, second]))
}

/// The work of `branch`, which is gone: merged with proof, else unknown.
fn gone_branch_work(branch: &str, recorded: Option<&str>, into: &MergedInto) -> Result<SessionWork, String> {
    Ok(match merge_proof(branch, recorded, into)? {
        Some(proof) => merged_at(proof.at),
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
/// from the reflog, else from the commit of the merge the session `recorded`.
fn merge_proof(branch: &str, recorded: Option<&str>, into: &MergedInto) -> Result<Option<MergeProof>, String> {
    for entry in into.reflog.iter().filter(|entry| merges(entry, branch)) {
        if into.git.has_in_history(&entry.commit, into.main)? {
            return Ok(Some(MergeProof { at: Some(entry.at) }));
        }
    }
    let Some(commit) = recorded else { return Ok(None) };
    if !into.git.has_in_history(commit, into.main)? {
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

/// The commit the last merge of `branch` in `events` left, unless later work
/// followed it. A saved state of merged is no proof: a branch that was reset
/// to the main one has that state too.
fn recorded_merge<'a>(branch: &str, events: &'a [SessionEvent], repository: Option<&str>) -> Option<&'a str> {
    let mut merge = None;
    for event in events {
        let event = match event {
            SessionEvent::InRepository { repository: name, event } if Some(name.as_str()) == repository => &**event,
            other => other,
        };
        match event {
            SessionEvent::GitActed { action: SessionGitAction::Merge, branch: Some(merged), commit: Some(commit), .. } if merged == branch => {
                merge = Some(commit.as_str());
            }
            SessionEvent::GitActed { action: SessionGitAction::Commit | SessionGitAction::Amend, .. }
            | SessionEvent::WorkStateChanged { state: NextStepState::Uncommitted | NextStepState::Unmerged }
            | SessionEvent::ProjectMoved { .. } => merge = None,
            _ => {}
        }
    }
    merge
}

#[cfg(test)]
#[path = "session_work_tests.rs"]
mod tests;
