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
//! A branch that was gone when the session resumed is made again under the
//! same name. Each version of it needs its own proof, because the new one
//! holds nothing of the work on the old.
//!
//! `docs/plugins.md` lists the known limits.
//!
//! Read-only.

use std::cell::LazyCell;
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
/// gone or may have been made again. What cannot be read is logged and
/// unknown. Blocks on git.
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
    let events = SavedEvents(LazyCell::new(Box::new(read_events)));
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

type ReadEvents<'a> = Box<dyn FnOnce() -> Result<Vec<SessionEvent>, String> + 'a>;

/// The session's transcript, read at most once and only when it is asked for.
struct SavedEvents<'a>(LazyCell<Result<Vec<SessionEvent>, String>, ReadEvents<'a>>);

impl SavedEvents<'_> {
    fn read(&self) -> Result<&[SessionEvent], String> {
        self.0.as_deref().map_err(Clone::clone)
    }
}

/// The work of one checkout, whose next step is `step`. `repository` is its
/// name in a session over several.
fn checkout_work(
    record: &SessionRecord,
    project: &Project,
    step: &NextStep,
    events: &SavedEvents,
    repository: Option<&str>,
) -> Result<SessionWork, String> {
    let here = match step.state {
        NextStepState::Uncommitted | NextStepState::Unmerged => return Ok(SessionWork::of(WorkState::Unmerged)),
        NextStepState::None => return Ok(SessionWork::of(WorkState::Unknown)),
        NextStepState::Finished => return finished_work(record, project, events, repository),
        NextStepState::Untouched | NextStepState::Clean => SessionWork::of(WorkState::NoWork),
        NextStepState::Merged => match (&step.branch, &step.main_branch, git_install()) {
            (Some(branch), Some(main), Some(install)) => {
                branch_work(&GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?, branch, main, started_at(record)?)?
            }
            _ => SessionWork::of(WorkState::Unknown),
        },
    };
    Ok(match own_branch_work(record, step, events, repository)? {
        Some(own) => SessionWork::combined(&[here, own]),
        None => here,
    })
}

/// The work on the branch the session's worktree was made on that the
/// branch checked out there now does not show: the branch itself when
/// another one is checked out, and its earlier versions. `None` when there
/// is none of it.
fn own_branch_work(
    record: &SessionRecord,
    step: &NextStep,
    events: &SavedEvents,
    repository: Option<&str>,
) -> Result<Option<SessionWork>, String> {
    let Some(own) = &record.worktree_branch else { return Ok(None) };
    let (Some(main), Some(install)) = (&step.main_branch, git_install()) else {
        return Ok(Some(SessionWork::of(WorkState::Unknown)));
    };
    let git = GuardedGit::open(install, Path::new(&step.folder), PURPOSE)?;
    let reflog = since_start(record, git.reflog(main)?)?;
    let into = MergedInto { git: &git, main, reflog: &reflog };
    let now = step.branch.as_deref();
    if git.has_local_branch(own)? {
        let mut parts = Vec::from_iter(earlier_versions_work(record, own, own, events, repository, &into)?);
        if now.is_some_and(|now| now != own) {
            parts.push(branch_work(&git, own, main, started_at(record)?)?);
        }
        return Ok((!parts.is_empty()).then(|| SessionWork::combined(&parts)));
    }
    let Some(now) = now else { return Ok(None) };
    let renamed = format!("Branch: renamed refs/heads/{own} to ");
    if git.reflog(now)?.iter().any(|entry| entry.subject.starts_with(&renamed)) {
        return earlier_versions_work(record, own, now, events, repository, &into);
    }
    gone_versions_work(own, events.read()?, repository, &into).map(Some)
}

/// The work on the earlier versions of the session's branch `own`, whose
/// current version is local branch `current`. `None` when there are none.
fn earlier_versions_work(
    record: &SessionRecord,
    own: &str,
    current: &str,
    events: &SavedEvents,
    repository: Option<&str>,
    into: &MergedInto,
) -> Result<Option<SessionWork>, String> {
    // Git can have dropped the entry that says when the branch was made.
    let made = into.git.reflog(current)?.pop().filter(|entry| entry.subject.starts_with("branch: Created from ")).map(|entry| entry.at);
    // The worktree is made before the session's record is, so a branch that
    // is older than the record is the first version.
    let started = started_at(record)?;
    if made.is_some_and(|made| made <= started) {
        return Ok(None);
    }
    let events = events.read()?;
    let mut versions = branch_versions(events, repository);
    versions.pop();
    // A resume that stopped after it made the branch, such as for a trust
    // review, left no event. Nothing recorded says which version it is about.
    if versions.is_empty() && made.is_some() && !was_added_later(events, repository) {
        versions.push(&[]);
    }
    if versions.is_empty() {
        return Ok(None);
    }
    // A merge before the current version was made is one of an earlier
    // version. With several of those, it does not say which.
    let naming: Vec<ReflogEntry> = match (versions.len(), made) {
        (1, Some(made)) => into.reflog.iter().filter(|entry| entry.at < made).cloned().collect(),
        _ => Vec::new(),
    };
    versions_work(own, &versions, &naming, repository, into).map(Some)
}

/// The work on the session's branch `own`, which is gone, in all its
/// versions. The reflog does not say which of several a merge was of, so
/// then only the session's own record of each merge counts.
fn gone_versions_work(own: &str, events: &[SessionEvent], repository: Option<&str>, into: &MergedInto) -> Result<SessionWork, String> {
    let versions = branch_versions(events, repository);
    let naming = if versions.len() == 1 { into.reflog } else { &[] };
    versions_work(own, &versions, naming, repository, into)
}

/// The work of `versions` of `branch`, each the events of its time. None of
/// them is there any more. `naming` are the moves of the main branch that
/// can prove a merge by the branch's name.
fn versions_work(
    branch: &str,
    versions: &[&[SessionEvent]],
    naming: &[ReflogEntry],
    repository: Option<&str>,
    into: &MergedInto,
) -> Result<SessionWork, String> {
    let parts = versions.iter().map(|events| gone_branch_work(branch, recorded_merge(branch, events, repository), naming, into));
    Ok(SessionWork::combined(&parts.collect::<Result<Vec<_>, String>>()?))
}

/// `events` split where the session's branch was made again. Never empty.
fn branch_versions<'a>(events: &'a [SessionEvent], repository: Option<&str>) -> Vec<&'a [SessionEvent]> {
    events
        .split(|event| matches!(event_in(event, repository), SessionEvent::WorktreeRestored { branch_recreated: true, .. }))
        .collect()
}

/// Whether `repository` joined the session after it started, so its branch
/// is newer than the session.
fn was_added_later(events: &[SessionEvent], repository: Option<&str>) -> bool {
    events.iter().any(|event| match event {
        SessionEvent::RepositoriesAdded { repositories } => repositories.iter().any(|added| Some(added.name.as_str()) == repository),
        _ => false,
    })
}

/// `event`, or the event it holds about `repository`.
fn event_in<'a>(event: &'a SessionEvent, repository: Option<&str>) -> &'a SessionEvent {
    match event {
        SessionEvent::InRepository { repository: name, event } if Some(name.as_str()) == repository => event,
        other => other,
    }
}

/// The work on local branch `branch`. It is merged only when `main` has
/// every commit the branch was ever at. Commits that a reset, an amend or a
/// rebase took off it make it unknown: they may be replaced, on another
/// branch or thrown away, and git does not say which.
///
/// Work from before the session `started` counts only when `main` got it
/// after that, since a session can check out a branch only to read it.
fn branch_work(git: &GuardedGit, branch: &str, main: &str, started: DateTime<Utc>) -> Result<SessionWork, String> {
    if !git.is_merged_into(branch, main)? {
        return Ok(SessionWork::of(WorkState::Unmerged));
    }
    let moves = git.reflog(branch)?;
    let commits: HashSet<&str> = moves.iter().map(|entry| entry.commit.as_str()).collect();
    // No reflog, no way to tell.
    if moves.is_empty() || git.has_commits_outside(&commits, main)? {
        return Ok(SessionWork::of(WorkState::Unknown));
    }
    let Some(last) = moves.iter().position(|entry| adds_work(&entry.subject, main)) else {
        return Ok(SessionWork::of(WorkState::NoWork));
    };
    // Any other later move may have brought work in too, and then the time
    // of the last work is not known. A rename leaves the commit as it was.
    let adds_nothing = |pair: &[ReflogEntry]| pair[0].commit == pair[1].commit || catches_up(&pair[0].subject, main);
    let is_last = moves[..=last].windows(2).all(adds_nothing);
    let having = git.commits_on_the_way(&moves[last].commit, main)?;
    let main_moves = git.reflog(main)?;
    if moves[last].at < started {
        let goes_back = main_moves.iter().any(|entry| entry.at < started);
        match if goes_back { git.had_before(main, &moves[last].commit, started)? } else { None } {
            Some(true) if is_last => return Ok(SessionWork::of(WorkState::NoWork)),
            Some(false) => {}
            _ => return Ok(SessionWork::of(WorkState::Unknown)),
        }
    }
    Ok(merged_at(if is_last { had_since(&main_moves, &having) } else { None }))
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
        return !names_main(from, main) && !is_commit_hash(from);
    }
    ["commit", "cherry-pick", "revert", "am"].iter().any(|action| {
        subject.strip_prefix(action).is_some_and(|rest| rest.starts_with([':', ' ']))
    })
}

/// Whether the reflog entry `subject` of a session's branch moved it to what
/// `main` had, and brought in nothing else.
fn catches_up(subject: &str, main: &str) -> bool {
    let merged = subject.strip_prefix("merge ").and_then(|rest| rest.split(':').next());
    merged.or_else(|| subject.strip_prefix("reset: moving to ")).is_some_and(|from| names_main(from, main))
}

/// Whether `from` is `main`, or a remote's copy of it.
fn names_main(from: &str, main: &str) -> bool {
    from == main || from.ends_with(&format!("/{main}"))
}

/// Since when a branch has had one of `commits` without a break, from its
/// reflog, newest first. A merge that was undone and made again counts from
/// the second time. `None` when even the oldest entry has one: it was there
/// before that.
fn had_since(reflog: &[ReflogEntry], commits: &HashSet<String>) -> Option<DateTime<Utc>> {
    let lacking = reflog.iter().position(|entry| !commits.contains(&entry.commit))?;
    reflog[..lacking].last().map(|entry| entry.at)
}

/// When `record`'s session started, in whole seconds as git keeps time, so
/// what happened in its first second is not taken for older.
fn started_at(record: &SessionRecord) -> Result<DateTime<Utc>, String> {
    let started = DateTime::parse_from_rfc3339(&record.started_at).map_err(|e| format!("its start time: {e}"))?;
    DateTime::from_timestamp(started.timestamp(), 0).ok_or_else(|| "its start time is out of range".to_string())
}

/// The entries of `reflog` since `record`'s session started.
fn since_start(record: &SessionRecord, mut reflog: Vec<ReflogEntry>) -> Result<Vec<ReflogEntry>, String> {
    let started = started_at(record)?;
    reflog.retain(|entry| entry.at >= started);
    Ok(reflog)
}

/// The work of a session whose worktree and branch are gone.
fn finished_work(
    record: &SessionRecord,
    project: &Project,
    events: &SavedEvents,
    repository: Option<&str>,
) -> Result<SessionWork, String> {
    let unknown = Ok(SessionWork::of(WorkState::Unknown));
    let events = events.read()?;
    let (Some(branch), Some(install)) = (&record.worktree_branch, git_install()) else { return unknown };
    let repo = crate::core::session_main_checkout(Path::new(&project.directory), Path::new(&record.folder));
    let git = GuardedGit::open(install, &repo, PURPOSE)?;
    let Some(main) = git.merge_branch(record.merge_hints(project))?.found() else { return unknown };
    let reflog = since_start(record, git.reflog(&main)?)?;
    let into = MergedInto { git: &git, main: &main, reflog: &reflog };
    let first = gone_versions_work(branch, events, repository, &into)?;
    let Some(other) = &record.worktree_other_branch else { return Ok(first) };
    let second = match git.has_local_branch(other)? {
        true => branch_work(&git, other, &main, started_at(record)?)?,
        false => gone_branch_work(other, recorded_merge(other, events, repository), &reflog, &into)?,
    };
    Ok(SessionWork::combined(&[first, second]))
}

/// The work of `branch`, which is gone: merged with proof, else unknown. See
/// [`merge_proof`].
fn gone_branch_work(branch: &str, recorded: Option<&str>, naming: &[ReflogEntry], into: &MergedInto) -> Result<SessionWork, String> {
    Ok(match merge_proof(branch, recorded, naming, into)? {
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
/// from `naming`, the moves of the main branch that can prove it by name, else
/// from the commit of the merge the session `recorded`.
fn merge_proof(branch: &str, recorded: Option<&str>, naming: &[ReflogEntry], into: &MergedInto) -> Result<Option<MergeProof>, String> {
    for entry in naming.iter().filter(|entry| merges(entry, branch)) {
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
        match event_in(event, repository) {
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
