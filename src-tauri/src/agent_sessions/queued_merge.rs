//! One merge from a project's session merge queue: the git part.
//!
//! It merges a session's branch as "Merge to main" does
//! ([`super::session_git`]), but unattended. So it pins the merge to the
//! commit the user queued, tells a block that passes from one that lasts,
//! and never leaves a merge half done in the main checkout.
//!
//! The queue itself is [`super::session_merge_queue`]. An orchestrator's
//! "merge queue" stage is a separate feature.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::events::{GitStopReason, SessionEvent, SessionGitAction};
use super::session_git::{
    carry_over_git_trust, check_merge_folder, main_checkout_block, main_checkout_trust, merge_event, merge_pair_in,
    untrusted_reason, GitCheckout, MainCheckoutBlock, MergePair, MergeTarget,
};
use super::trust::TrustStore;
use crate::core::git_ops::branches::MergeHints;
use crate::core::git_ops::status::Operation;
use crate::core::git_ops::write::integrate::{
    IntegrateAction, IntegrateBlock, IntegrateOutcome, IntegratePreview, MergeRefusal,
};
use crate::core::git_ops::write::{CancelFlag, WriteRepo};
use crate::core::git_ops::GitRepo;

/// The work a session put in the queue: its branch, at the commit it was at
/// then, and the branch it merges into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedBranch {
    pub branch: String,
    /// The commit `branch` was at when it was queued. Only it is merged.
    pub head: String,
    /// The branch it merges into.
    pub into: String,
}

/// A block that passes by itself or once the user acts, so the queue keeps
/// the item and tries again. Its text is what the user reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeWait {
    /// Another git action runs in the project.
    GitBusy,
    /// Another git command, or one that stopped part way, holds a lock the
    /// merge needs. The message names the lock's file.
    Locked(String),
    /// Another merge, rebase, cherry-pick or revert is in progress there.
    OperationInProgress,
    /// The main checkout has tracked changes that are not committed.
    Uncommitted { into: String },
    /// No folder has the branch to merge into checked out.
    OtherBranch { into: String },
    /// The branch to merge into moved while the merge was prepared.
    IntoMoved { into: String },
    /// The session's agent is in a turn.
    AgentWorking,
    /// The repository of this name in the session waits. A session that
    /// works on several merges all of them or none.
    InRepository(String, Box<MergeWait>),
}

/// Which other items of the queue a [`MergeWait`] holds up too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitScope {
    /// Only the session itself.
    Session,
    /// Every item that merges into the same branch.
    SameTarget,
    /// Every item of the project.
    Project,
}

impl MergeWait {
    /// Which other items wait for the same thing.
    pub fn scope(&self) -> WaitScope {
        match self {
            Self::GitBusy => WaitScope::Project,
            Self::Locked(_)
            | Self::OperationInProgress
            | Self::Uncommitted { .. }
            | Self::OtherBranch { .. }
            | Self::IntoMoved { .. } => WaitScope::SameTarget,
            Self::AgentWorking => WaitScope::Session,
            Self::InRepository(_, wait) => wait.scope(),
        }
    }

    /// Whether it can last until somebody acts, so the user is offered the
    /// session's agent to clear it. False for one that passes by itself.
    pub fn agent_can_fix(&self) -> bool {
        match self {
            Self::Locked(_) | Self::OperationInProgress | Self::Uncommitted { .. } | Self::OtherBranch { .. } => true,
            Self::GitBusy | Self::IntoMoved { .. } | Self::AgentWorking => false,
            Self::InRepository(_, wait) => wait.agent_can_fix(),
        }
    }
}

impl std::fmt::Display for MergeWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GitBusy => f.write_str("Another git action is running in this project."),
            Self::Locked(message) => f.write_str(message),
            Self::OperationInProgress => {
                f.write_str("Another merge, rebase, cherry-pick or revert is in progress. Finish or abort it in the Git area.")
            }
            Self::Uncommitted { into } => write!(f, "The folder {into} is checked out in has changes that are not committed."),
            Self::OtherBranch { into } => write!(f, "{into} is not checked out in any folder."),
            Self::IntoMoved { into } => write!(f, "{into} changed while the merge was prepared."),
            Self::AgentWorking => f.write_str("The agent is working on a turn."),
            Self::InRepository(name, wait) => write!(f, "{}: {wait}", crate::sync::shown_path(name)),
        }
    }
}

/// What became of one try to merge a queued branch.
#[derive(Debug, Clone, PartialEq)]
pub enum QueueStep {
    /// It is done with: merged, nothing to merge, or refused for good. The
    /// event is the chat's record of it.
    Settled(SessionEvent),
    /// The branch conflicts in these files. Nothing was merged, and the
    /// main checkout is as it was.
    Conflicts(Vec<String>),
    /// The merge stopped and could not be undone, so the main checkout is
    /// left part way through it. The events are the chat's record.
    HalfMerged(Vec<SessionEvent>),
    /// The session works on several repositories, and this is what became of
    /// them. Its `wait` is `None`: a session that waits is [`Self::Wait`].
    Set(super::set_merge::SetMerge),
    /// It cannot merge yet.
    Wait(MergeWait),
    /// The item left the queue, or was queued again at a new commit, before
    /// its merge started.
    Withdrawn,
}

/// The work the session in `checkout` would queue now. Refused with a plain
/// reason when it has no branch to merge, nowhere it could ever merge, or no
/// commits the other branch lacks. `hints` are as for [`super::session_git::merge_target`].
pub fn branch_to_queue(checkout: &GitCheckout, hints: MergeHints) -> Result<QueuedBranch, String> {
    match work_now(checkout, hints)? {
        (work, false) => Ok(work),
        (work, true) => {
            Err(format!("{} has no commits that {} lacks, so there is nothing to merge.", work.branch, work.into))
        }
    }
}

/// The branch the session in `checkout` would merge now, and whether the
/// branch it merges into has all of it already. Refused as
/// [`branch_to_queue`] is, except for that.
pub(super) fn work_now(checkout: &GitCheckout, hints: MergeHints) -> Result<(QueuedBranch, bool), String> {
    let repo = open_session_repo(checkout)?;
    let pair = merge_pair_in(&repo.branches()?, hints)?;
    if let Some(reason) = never_checked_out(checkout, &pair) {
        return Err(reason);
    }
    let head = branch_commit(&repo, &pair.branch)?;
    let merged = is_merged(&repo, &head, &pair.main)?;
    Ok((QueuedBranch { branch: pair.branch, head, into: pair.main }, merged))
}

/// Why the branch `pair` merges into can never be checked out while the
/// session keeps its work: a session in the project folder itself holds that
/// folder on its own branch. `None` when some folder has it, or can have it.
fn never_checked_out(checkout: &GitCheckout, pair: &MergePair) -> Option<String> {
    let MergePair { branch, main, folder } = pair;
    (folder.is_none() && matches!(checkout, GitCheckout::Own(_))).then(|| {
        format!(
            "This session works in the project folder, on {branch}, and no other folder has {main} checked out, so the merge queue has nowhere to merge it. Ask the agent to merge it instead."
        )
    })
}

/// A queued merge that passed every check, pinned to the commits it was
/// checked at. [`merge_checked`] runs it.
pub struct CheckedMerge {
    /// The folder the branch to merge into is checked out in.
    folder: PathBuf,
    main_repo: GitRepo,
    /// The commit that branch was at.
    into_head: String,
    /// How many commits come in.
    commits: u64,
}

impl CheckedMerge {
    /// How many commits the merge brings in.
    pub fn commits(&self) -> u64 {
        self.commits
    }

    /// The files git does not track in the main checkout that merging
    /// `queued` would write over. Git refuses such a merge once it starts,
    /// which is too late when it is one of several. Files git ignores are
    /// left out, as git itself writes over those.
    pub(super) fn untracked_in_the_way(&self, queued: &QueuedBranch) -> Result<Vec<String>, String> {
        let range = format!("{}...{}", self.into_head, queued.head);
        let added = self.main_repo.output(&["diff", "--name-only", "-z", "--no-renames", "--diff-filter=A", &range, "--"], "list the files the merge adds")?;
        let added = crate::core::git_ops::diff::split_nul(&added);
        if added.is_empty() {
            return Ok(Vec::new());
        }
        let untracked = self.main_repo.output(&["ls-files", "--others", "--exclude-standard", "-z", "--full-name", ":/"], "list the untracked files")?;
        let inside = |path: &str, folder: &str| path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
        // A file where the merge needs a folder stops it too, and the reverse.
        let mut found = crate::core::git_ops::diff::split_nul(&untracked);
        let added_set: std::collections::HashSet<&str> = added.iter().map(String::as_str).collect();
        found.retain(|file| {
            added_set.contains(file.as_str())
                || file.match_indices('/').any(|(at, _)| added_set.contains(&file[..at]))
                || added.iter().any(|path| inside(path, file))
        });
        Ok(found)
    }
}

/// What [`check_queued`] found.
pub enum Checked {
    /// It can merge now.
    Merge(CheckedMerge),
    /// This try ends here.
    Done(QueueStep),
    /// The main checkout is not trusted, with the step that says so. A git
    /// action that changes the settings and then keeps the trust may be
    /// between the two, so check again with [`check_queued`] as the
    /// project's one git write before the try ends.
    Untrusted(QueueStep),
}

/// Read what merging `queued` for the session in `checkout` would do now.
/// Changes nothing but the main checkout's trust record in `store`, as the
/// preview of "Merge to main" does, so it needs no turn among the project's
/// git writes, except to confirm [`Checked::Untrusted`]. `hints` are as for [`super::session_git::merge_target`]. An
/// error reading git settles the item, so one broken session never holds up
/// the rest.
pub fn check_queued(store: &TrustStore, checkout: &GitCheckout, hints: MergeHints, queued: &QueuedBranch) -> Checked {
    ready_to_merge(store, checkout, hints, queued).unwrap_or_else(|e| Checked::Done(QueueStep::Settled(refused(queued, &e))))
}

/// [`check_queued`] with the error reading git, if any. Finished work
/// settles first, so an item merged right before a crash leaves the queue
/// whatever state the checkout is in. Predicted conflicts end it before
/// anything is written.
fn ready_to_merge(store: &TrustStore, checkout: &GitCheckout, hints: MergeHints, queued: &QueuedBranch) -> Result<Checked, String> {
    let done = |step| Ok(Checked::Done(step));
    let session_repo = open_session_repo(checkout)?;
    let pair = merge_pair_in(&session_repo.branches()?, hints)?;
    if let Some(step) = settled_already(&session_repo, &pair, queued)? {
        return done(step);
    }
    if let Some(reason) = never_checked_out(checkout, &pair) {
        return done(QueueStep::Settled(refused(queued, &reason)));
    }
    let Some(folder) = pair.folder else {
        return done(QueueStep::Wait(MergeWait::OtherBranch { into: pair.main }));
    };
    let target = MergeTarget { branch: pair.branch, main: pair.main, folder };
    check_merge_folder(&target, checkout.project_dir())?;
    let main_repo = GitRepo::open(&target.folder)?
        .ok_or_else(|| format!("{} is not in a git repository.", target.folder.display()))?;
    carry_over_git_trust(store, &target.folder)?;
    let trust = main_checkout_trust(store, &target.folder, &main_repo.trust_scan()?)?;
    if let Some(reason) = untrusted_reason(&target.folder, &trust) {
        return Ok(Checked::Untrusted(QueueStep::Settled(refused(queued, &reason))));
    }
    // Before the checkout's own checks: a merge in progress also shows as
    // uncommitted changes.
    if main_repo.integrate_blocked()? == Some(IntegrateBlock::OperationInProgress) {
        return done(QueueStep::Wait(MergeWait::OperationInProgress));
    }
    if let Some(block) = main_checkout_block(&main_repo, &target)? {
        let into = target.main;
        return done(QueueStep::Wait(match block {
            MainCheckoutBlock::OtherBranch => MergeWait::OtherBranch { into },
            MainCheckoutBlock::Uncommitted => MergeWait::Uncommitted { into },
        }));
    }
    let preview = main_repo.integrate_preview(IntegrateAction::Merge, &target.branch)?;
    Ok(match stopped_by_preview(&preview, queued) {
        Some(step) => Checked::Done(step),
        None => Checked::Merge(CheckedMerge { folder: target.folder, main_repo, into_head: preview.current_head, commits: preview.total }),
    })
}

/// The step that ends the try when `queued` needs no merge any more, or is
/// not what the user queued. `pair` is what the session would merge now.
fn settled_already(session_repo: &GitRepo, pair: &MergePair, queued: &QueuedBranch) -> Result<Option<QueueStep>, String> {
    if pair.branch != queued.branch || pair.main != queued.into {
        let reason = format!(
            "The session was queued to merge {} into {}, and it would now merge {} into {}. Add it to the merge queue again.",
            queued.branch, queued.into, pair.branch, pair.main
        );
        return Ok(Some(QueueStep::Settled(refused(queued, &reason))));
    }
    let head = branch_commit(session_repo, &pair.branch)?;
    if is_merged(session_repo, &head, &pair.main)? {
        let event = merge_event(&queued.branch, &queued.into, &IntegrateOutcome::UpToDate);
        return Ok(Some(QueueStep::Settled(event)));
    }
    if head == queued.head {
        return Ok(None);
    }
    let event = if is_merged(session_repo, &queued.head, &pair.main)? { merged_before(queued) } else { moved(queued) };
    Ok(Some(QueueStep::Settled(event)))
}

/// The step that ends the try because of what `preview` says merging
/// `queued` would do, or `None` when the merge can start.
fn stopped_by_preview(preview: &IntegratePreview, queued: &QueuedBranch) -> Option<QueueStep> {
    if preview.current != queued.into {
        return Some(QueueStep::Wait(MergeWait::OtherBranch { into: queued.into.clone() }));
    }
    if let Some(block) = &preview.block {
        return Some(blocked(queued, block));
    }
    if preview.branch_head != queued.head {
        return Some(QueueStep::Settled(moved(queued)));
    }
    // `None`: this git cannot tell, so the merge itself finds out.
    let conflicts = preview.conflicts.as_ref().filter(|files| !files.is_empty())?;
    Some(QueueStep::Conflicts(conflicts.clone()))
}

/// Merge `queued`, which `checked` found ready. Run it as the project's one
/// git write: the last checks, of the branch and commit the main checkout is
/// at and of its trust in `store`, are made here. `prepare` readies the
/// writer, such as with an undo log. `claim` is called right before the
/// merge starts, and stops it by returning false.
pub fn merge_checked(
    store: &TrustStore,
    checked: &CheckedMerge,
    queued: &QueuedBranch,
    cancel: CancelFlag,
    prepare: impl for<'a> FnOnce(WriteRepo<'a>) -> Result<WriteRepo<'a>, String>,
    claim: impl FnOnce() -> bool,
) -> QueueStep {
    let main_repo = &checked.main_repo;
    let trusted = |fingerprint: &str| store.is_git_trusted(&checked.folder, fingerprint);
    let writer = match main_repo.for_writes(trusted, cancel).and_then(prepare) {
        Ok(writer) => writer,
        Err(e) => return QueueStep::Settled(refused(queued, &e)),
    };
    if !claim() {
        return QueueStep::Withdrawn;
    }
    match writer.try_merge_branch(&queued.branch, &queued.head, &queued.into, &checked.into_head) {
        Ok(IntegrateOutcome::Stopped { conflicts, .. }) => match undo_own_merge(writer, queued) {
            Undone::Yes => QueueStep::Conflicts(conflicts),
            Undone::Gone => QueueStep::Wait(MergeWait::OperationInProgress),
            Undone::Failed(e) => QueueStep::HalfMerged(vec![
                conflict_event(queued, conflicts.len(), false),
                refused(queued, &half_merged_text(main_repo, &e)),
            ]),
        },
        Ok(outcome) => QueueStep::Settled(merge_event(&queued.branch, &queued.into, &outcome)),
        Err(refusal) => after_refusal(main_repo, writer, queued, refusal),
    }
}

/// What a merge that git or Automatic refused means for the queue. A merge
/// known to be the queue's own is undone first. One that may be somebody
/// else's, and files git changed before it failed, are left for the user.
fn after_refusal(main_repo: &GitRepo, writer: WriteRepo<'_>, queued: &QueuedBranch, refusal: MergeRefusal) -> QueueStep {
    let into = queued.into.clone();
    match refusal {
        MergeRefusal::Blocked(block) => blocked(queued, &block),
        MergeRefusal::Locked { lock, .. } => QueueStep::Wait(MergeWait::Locked(lock)),
        MergeRefusal::OtherBranch(_) => QueueStep::Wait(MergeWait::OtherBranch { into }),
        MergeRefusal::CurrentMoved(_) => QueueStep::Wait(MergeWait::IntoMoved { into }),
        MergeRefusal::BranchMoved(_) => QueueStep::Settled(moved(queued)),
        MergeRefusal::Failed(reason) => match main_repo.integrate_blocked() {
            // Somebody else's operation began first, so git refused.
            Ok(Some(IntegrateBlock::OperationInProgress)) => QueueStep::Wait(MergeWait::OperationInProgress),
            _ => QueueStep::Settled(refused(queued, &reason)),
        },
        MergeRefusal::UnfinishedInDoubt(reason) => {
            QueueStep::HalfMerged(vec![refused(queued, &format!("{reason}\n\n{}", in_doubt_text(main_repo, queued)))])
        }
        MergeRefusal::LeftChanges { reason, staged, unstaged } => {
            let left = changes_left_text(main_repo, queued, staged, unstaged);
            QueueStep::Settled(refused(queued, &format!("{reason}\n\n{left}")))
        }
        MergeRefusal::Unfinished(reason) => match undo_own_merge(writer, queued) {
            Undone::Yes | Undone::Gone => QueueStep::Settled(refused(queued, &reason)),
            Undone::Failed(e) => {
                QueueStep::HalfMerged(vec![refused(queued, &format!("{reason}\n\n{}", half_merged_text(main_repo, &e)))])
            }
        },
    }
}

/// Whether [`undo_own_merge`] put the main checkout back.
enum Undone {
    Yes,
    /// The merge is no longer in progress.
    Gone,
    Failed(String),
}

/// Abort the merge of `queued` that `writer` started and left in progress.
/// Call it only when [`WriteRepo::try_merge_branch`] says it did: any other
/// merge is somebody else's. Runs even after the user stopped the merge
/// itself.
fn undo_own_merge(writer: WriteRepo<'_>, queued: &QueuedBranch) -> Undone {
    let writer = writer.with_cancel(CancelFlag::default());
    // The user may have aborted it already.
    if writer.start_key(Operation::Merge).as_deref() != Some(queued.head.as_str()) {
        return Undone::Gone;
    }
    match writer.abort_operation(Operation::Merge) {
        Ok(()) => Undone::Yes,
        Err(e) => Undone::Failed(e),
    }
}

/// What a block of the main checkout means for the queue.
fn blocked(queued: &QueuedBranch, block: &IntegrateBlock) -> QueueStep {
    let into = queued.into.clone();
    match block {
        IntegrateBlock::OperationInProgress => QueueStep::Wait(MergeWait::OperationInProgress),
        IntegrateBlock::Uncommitted => QueueStep::Wait(MergeWait::Uncommitted { into }),
        IntegrateBlock::Detached => QueueStep::Wait(MergeWait::OtherBranch { into }),
        IntegrateBlock::ConfigIncludes(_) | IntegrateBlock::FastForwardOnly { .. } | IntegrateBlock::CheckedOut { .. } => {
            QueueStep::Settled(refused(queued, &block.to_string()))
        }
    }
}

/// The chat's record of a queued branch that conflicts in `files` files.
/// `nothing_merged` is false only when the merge was left in progress.
pub fn conflict_event(queued: &QueuedBranch, files: usize, nothing_merged: bool) -> SessionEvent {
    SessionEvent::GitStopped {
        action: SessionGitAction::Merge,
        reason: GitStopReason::Conflicts,
        branch: Some(queued.branch.clone()),
        into: Some(queued.into.clone()),
        conflicts: files,
        nothing_merged,
        error: None,
    }
}

/// The chat's record of a queued merge that did not happen, and why.
pub(super) fn refused(queued: &QueuedBranch, reason: &str) -> SessionEvent {
    SessionEvent::GitStopped {
        action: SessionGitAction::Merge,
        reason: GitStopReason::Failed,
        branch: Some(queued.branch.clone()),
        into: Some(queued.into.clone()),
        conflicts: 0,
        nothing_merged: false,
        error: Some(reason.to_string()),
    }
}

/// The chat's record of a queued commit that is in the target branch
/// already, such as after a crash right after its merge, while the branch
/// has other commits by now.
fn merged_before(queued: &QueuedBranch) -> SessionEvent {
    SessionEvent::GitActed {
        action: SessionGitAction::Merge,
        branch: Some(queued.branch.clone()),
        into: Some(queued.into.clone()),
        commit: None,
        note: Some(format!(
            "{} has newer commits, which are not merged. Add it to the merge queue again to merge them.",
            queued.branch
        )),
    }
}

/// The chat's record of a branch that moved after it was queued.
fn moved(queued: &QueuedBranch) -> SessionEvent {
    let reason = format!(
        "{} has gained commits, or was rewritten, since it was added to the merge queue. Nothing was merged. Add it to the merge queue again.",
        queued.branch
    );
    refused(queued, &reason)
}

/// Why the main checkout is left part way through a merge.
fn half_merged_text(main_repo: &GitRepo, error: &str) -> String {
    format!(
        "Automatic could not undo the merge, so {} is left part way through it. Finish or abort it in the project's Git area. The merge queue waits until then. {error}",
        main_repo.dir().display()
    )
}

/// Why a merge that may be the queue's own is left in progress.
fn in_doubt_text(main_repo: &GitRepo, queued: &QueuedBranch) -> String {
    format!(
        "A merge of {} into {} is in progress in {}. Automatic cannot be sure that it started that merge, so it did not abort it. Finish or abort it in the project's Git area. The merge queue waits until then.",
        queued.branch,
        queued.into,
        main_repo.dir().display()
    )
}

/// What a merge that failed part way left in the main checkout, and how the
/// user clears it. Automatic does not, since the files may have changes of
/// the user's by now.
fn changes_left_text(main_repo: &GitRepo, queued: &QueuedBranch, staged: usize, unstaged: usize) -> String {
    let mut text = format!(
        "The merge of {} into {} did not finish. {} now has {staged} staged and {unstaged} unstaged changed files.",
        queued.branch,
        queued.into,
        main_repo.dir().display()
    );
    if staged > 0 {
        text.push_str(" To clear the staged ones, first remove any lock file named above, then run `git reset --merge` in that folder.");
    }
    if unstaged > 0 {
        text.push_str(" Look at the unstaged ones in the project's Git area, and discard those that are not yours.");
    }
    text.push_str(" Then add the session to the merge queue again.");
    text
}

/// The repository of the session's checkout.
fn open_session_repo(checkout: &GitCheckout) -> Result<GitRepo, String> {
    GitRepo::open(checkout.dir())?
        .ok_or_else(|| "This session's folder is not in a git repository, or git is not installed.".to_string())
}

/// The commit local branch `branch` is at.
fn branch_commit(repo: &GitRepo, branch: &str) -> Result<String, String> {
    repo.resolve(&format!("refs/heads/{branch}"))?
        .ok_or_else(|| format!("There is no branch named {branch} here."))
}

/// Whether local branch `into` has every commit of `head`.
fn is_merged(repo: &GitRepo, head: &str, into: &str) -> Result<bool, String> {
    Ok(repo.ahead_behind(&branch_commit(repo, into)?, head)?.1 == 0)
}

#[cfg(test)]
#[path = "queued_merge_tests.rs"]
pub(crate) mod tests;
