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
            Self::OperationInProgress | Self::Uncommitted { .. } | Self::OtherBranch { .. } | Self::IntoMoved { .. } => {
                WaitScope::SameTarget
            }
            Self::AgentWorking => WaitScope::Session,
        }
    }
}

impl std::fmt::Display for MergeWait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GitBusy => f.write_str("Another git action is running in this project."),
            Self::OperationInProgress => {
                f.write_str("Another merge, rebase, cherry-pick or revert is in progress. Finish or abort it in the Git area.")
            }
            Self::Uncommitted { into } => write!(f, "The folder {into} is checked out in has changes that are not committed."),
            Self::OtherBranch { into } => write!(f, "{into} is not checked out in any folder."),
            Self::IntoMoved { into } => write!(f, "{into} changed while the merge was prepared."),
            Self::AgentWorking => f.write_str("The agent is working on a turn."),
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
    let repo = open_session_repo(checkout)?;
    let pair = merge_pair_in(&repo.branches()?, hints)?;
    if let Some(reason) = never_checked_out(checkout, &pair) {
        return Err(reason);
    }
    let head = branch_commit(&repo, &pair.branch)?;
    if is_merged(&repo, &head, &pair.main)? {
        return Err(format!("{} has no commits that {} lacks, so there is nothing to merge.", pair.branch, pair.main));
    }
    Ok(QueuedBranch { branch: pair.branch, head, into: pair.main })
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
}

/// What [`check_queued`] found.
pub enum Checked {
    /// It can merge now.
    Merge(CheckedMerge),
    /// This try ends here.
    Done(QueueStep),
}

/// Read what merging `queued` for the session in `checkout` would do now.
/// Changes nothing but the main checkout's trust record in `store`, as the
/// preview of "Merge to main" does, so it needs no turn among the project's
/// git writes. `hints` are as for [`super::session_git::merge_target`]. An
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
        return done(QueueStep::Settled(refused(queued, &reason)));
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
        None => Checked::Merge(CheckedMerge { folder: target.folder, main_repo, into_head: preview.current_head }),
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
/// that started and then failed, such as when signing fails, is undone first.
fn after_refusal(main_repo: &GitRepo, writer: WriteRepo<'_>, queued: &QueuedBranch, refusal: MergeRefusal) -> QueueStep {
    let into = queued.into.clone();
    match refusal {
        MergeRefusal::Blocked(block) => blocked(queued, &block),
        MergeRefusal::Locked(_) => QueueStep::Wait(MergeWait::GitBusy),
        MergeRefusal::OtherBranch(_) => QueueStep::Wait(MergeWait::OtherBranch { into }),
        MergeRefusal::CurrentMoved(_) => QueueStep::Wait(MergeWait::IntoMoved { into }),
        MergeRefusal::BranchMoved(_) => QueueStep::Settled(moved(queued)),
        MergeRefusal::Failed(reason) => match main_repo.integrate_blocked() {
            // Somebody else's operation began first, so git refused.
            Ok(Some(IntegrateBlock::OperationInProgress)) => QueueStep::Wait(MergeWait::OperationInProgress),
            _ => QueueStep::Settled(refused(queued, &reason)),
        },
        MergeRefusal::Unfinished { reason, locked } => match undo_own_merge(writer, queued) {
            Undone::Yes | Undone::Gone if locked => QueueStep::Wait(MergeWait::GitBusy),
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
fn refused(queued: &QueuedBranch, reason: &str) -> SessionEvent {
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
