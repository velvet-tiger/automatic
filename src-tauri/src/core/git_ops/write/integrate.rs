//! Merging a branch into the current one, rebasing a branch onto the
//! current one, and cherry-picking or reverting one commit.
//!
//! Each runs only from a clean working tree, with no other operation in
//! progress, and only on exactly the commits the user saw in the preview:
//! the caller passes back the hashes [`IntegratePreview`] named, and a
//! branch that moved since is refused. A merge or rebase is
//! non-interactive and never opens an editor.
//!
//! These rewrite the working tree, so they are [`Kind::Tree`] writes with
//! every hook off: `pre-merge-commit`, `post-merge`, `pre-rebase`,
//! `post-rewrite`, `prepare-commit-msg` and `commit-msg` do not run from
//! the Git area. A merge or rebase could otherwise put a hook file into a
//! tracked hooks folder and run it in the same command. Signing still runs.
//!
//! An operation that stops on a conflict is left for the conflict view
//! ([`super::conflicts`]), which can continue or abort it.

use serde::{Deserialize, Serialize};

use super::network::RemoteCommit;
use super::undo::{MoveAction, PendingStart, Recorded};
use super::{args, locked_message, Editor, Kind, MessageFile, RunFailure, WriteRepo};
use crate::core::git_ops::status::Operation;
use crate::core::git_ops::validate::check_hash;
use crate::core::git_ops::write::branches::check_existing_branch;
use crate::core::git_ops::GitRepo;

/// Commits a preview lists. The total is counted in full.
pub const MAX_PREVIEW_COMMITS: usize = 50;

/// Merge a branch into the current one, or rebase it onto the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IntegrateAction {
    Merge,
    Rebase,
}

impl IntegrateAction {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "merge" => Ok(Self::Merge),
            "rebase" => Ok(Self::Rebase),
            other => Err(format!("'{other}' is not merge or rebase")),
        }
    }
}

/// What merging `branch` into the current branch, or rebasing `branch`
/// onto it, would do. Read before the user confirms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegratePreview {
    pub action: IntegrateAction,
    /// The branch the user chose in the Branches tab.
    pub branch: String,
    /// Its commit now. Pass it back to run exactly this.
    pub branch_head: String,
    /// The branch HEAD is on.
    pub current: String,
    pub current_head: String,
    /// The commits that come in, newest first, up to
    /// [`MAX_PREVIEW_COMMITS`]: for a merge, those of `branch` that the
    /// current branch lacks; for a rebase, those of the current branch
    /// that `branch` lacks.
    pub commits: Vec<RemoteCommit>,
    pub total: u64,
    /// A rebase replays this many commits of `branch`. 0 for a merge.
    pub replayed: u64,
    /// A merge that only moves the current branch forward.
    pub fast_forward: bool,
    /// The files a merge of the two would leave in conflict. `None` when
    /// this git cannot tell.
    pub conflicts: Option<Vec<String>>,
    /// Why it cannot run now, or `None` when it can.
    pub blocked: Option<String>,
    /// [`IntegratePreview::blocked`] as a kind, for code that must tell a
    /// passing block from a lasting one. The page reads only the text.
    #[serde(skip)]
    pub block: Option<IntegrateBlock>,
    /// For a rebase, the other local branches whose commits it would
    /// rewrite, sorted, up to [`super::network::MAX_STRANDED_LISTED`]. They would then
    /// show as not merged into `branch`. Empty for a merge.
    pub stranded: Vec<String>,
    /// How many such branches there are in all.
    pub stranded_total: u64,
}

/// Why a merge, rebase, cherry-pick or revert cannot start in a checkout.
/// Its text is what the user reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrateBlock {
    /// The repository's config includes another file
    /// ([`GitRepo::config_includes_refusal`]), with the reason.
    ConfigIncludes(String),
    /// Another merge, rebase, cherry-pick or revert is in progress.
    OperationInProgress,
    /// Tracked files have changes that are not committed.
    Uncommitted,
    /// HEAD is not on a branch.
    Detached,
    /// `merge.ff` is `only`, and `current` has commits `branch` lacks.
    FastForwardOnly { current: String, branch: String },
    /// A branch to rebase is checked out in this worktree.
    CheckedOut { branch: String, worktree: String },
}

impl std::fmt::Display for IntegrateBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfigIncludes(reason) => f.write_str(reason),
            Self::OperationInProgress => {
                f.write_str("Another merge, rebase, cherry-pick or revert is in progress. Finish or abort it first.")
            }
            Self::Uncommitted => f.write_str("You have changes that are not committed. Commit or stash them first."),
            Self::Detached => f.write_str("HEAD is not on a branch. Switch to a branch first."),
            Self::FastForwardOnly { current, branch } => write!(
                f,
                "Your git config sets merge.ff to only, and {current} has commits {branch} lacks, so git would refuse to make a merge commit."
            ),
            Self::CheckedOut { branch, worktree } => {
                write!(f, "{branch} is checked out in the worktree at {worktree}, so it cannot be rebased here.")
            }
        }
    }
}

/// Why [`WriteRepo::try_merge_branch`] did not merge. Its text is what the
/// user reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeRefusal {
    /// The checkout cannot start a merge now.
    Blocked(IntegrateBlock),
    /// Another git command holds a lock git needs. `lock` is the message
    /// that names the lock's file, and `reason` the whole error.
    Locked { reason: String, lock: String },
    /// The checkout is on this branch, not the one to merge into.
    OtherBranch(String),
    /// The current branch, named here, moved since the preview.
    CurrentMoved(String),
    /// The branch to merge, named here, moved since the preview.
    BranchMoved(String),
    /// git or Automatic failed before this merge started, with the reason.
    /// Any operation in progress is not this merge.
    Failed(String),
    /// This merge started, then failed with no file in conflict, such as
    /// when every conflict was resolved from a recorded resolution. It is
    /// still in progress.
    Unfinished(String),
    /// git failed, and a merge of the same commit is in progress that may
    /// be this one or somebody else's. Do not abort it.
    UnfinishedInDoubt(String),
    /// git failed with no merge in progress, after it changed files in the
    /// checkout. `staged` and `unstaged` count the changed files there now.
    LeftChanges { reason: String, staged: usize, unstaged: usize },
}

impl std::fmt::Display for MergeRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Blocked(block) => block.fmt(f),
            Self::CurrentMoved(branch) | Self::BranchMoved(branch) => {
                write!(f, "{branch} changed since the preview. Look again before you go on.")
            }
            Self::OtherBranch(current) => write!(f, "The folder is on {current} now. Look again before you go on."),
            Self::Locked { reason, .. }
            | Self::Failed(reason)
            | Self::Unfinished(reason)
            | Self::UnfinishedInDoubt(reason)
            | Self::LeftChanges { reason, .. } => f.write_str(reason),
        }
    }
}

impl From<String> for MergeRefusal {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

impl From<MergeRefusal> for String {
    fn from(refusal: MergeRefusal) -> Self {
        refusal.to_string()
    }
}

/// What a merge, rebase, cherry-pick or revert did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum IntegrateOutcome {
    /// It finished. `branch` moved from `before` to `after`.
    #[serde(rename_all = "camelCase")]
    Done {
        operation: Operation,
        branch: String,
        before: String,
        after: String,
        /// Why Undo cannot reverse it, or `None` when it can or there is
        /// nothing to reverse.
        not_undoable: Option<String>,
    },
    /// It stopped on conflicts in these files, which the conflict view
    /// shows. Nothing is committed yet.
    Stopped { operation: Operation, conflicts: Vec<String> },
    /// There was nothing to bring in. Nothing changed.
    UpToDate,
    /// It finished on a detached HEAD, so no branch moved.
    Detached { operation: Operation },
}

/// The exit code of a `git merge` that ran and stopped for the user.
const MERGE_STOPPED: i32 = 1;

/// What a merge did, and whether the operation it left in progress, if
/// any, is the one it started.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct BranchMerge {
    pub(super) outcome: IntegrateOutcome,
    pub(super) own: bool,
}

/// How a merge may move the branch, from the user's `merge.ff`. The merge
/// always passes the matching option, so `branch.<name>.mergeOptions`
/// cannot make it differ from the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FastForward {
    /// Forward when it can, else a merge commit. git's default.
    Allowed,
    /// Always a merge commit (`merge.ff = false`).
    Never,
    /// Only forward (`merge.ff = only`).
    Only,
}

impl FastForward {
    fn arg(self) -> &'static str {
        match self {
            Self::Allowed => "--ff",
            Self::Never => "--no-ff",
            Self::Only => "--ff-only",
        }
    }
}

impl GitRepo {
    /// The user's `merge.ff` setting. A value git would not take as a
    /// boolean or `only` counts as the default.
    fn merge_fast_forward(&self) -> Result<FastForward, String> {
        let value = self.config_value("merge.ff")?.map(|v| v.to_ascii_lowercase());
        Ok(match value.as_deref() {
            Some("false" | "no" | "off" | "0") => FastForward::Never,
            Some("only") => FastForward::Only,
            _ => FastForward::Allowed,
        })
    }

    /// Whether the index holds exactly the files of `commit`, a full hash.
    fn index_is_at(&self, commit: &str) -> Result<bool, String> {
        let differing = self.output(&["diff", "--cached", "--name-only", "-z", &check_hash(commit)?, "--"], "diff")?;
        Ok(differing.is_empty())
    }

    /// Why no merge, rebase, cherry-pick or revert can start now: the
    /// repository's config includes another file
    /// ([`GitRepo::config_includes_refusal`]), another operation is in
    /// progress, the working tree has tracked changes, or HEAD is not on a
    /// branch. `None` when one can.
    pub(crate) fn integrate_blocked(&self) -> Result<Option<IntegrateBlock>, String> {
        if let Some(reason) = self.config_includes_refusal()? {
            return Ok(Some(IntegrateBlock::ConfigIncludes(reason)));
        }
        let status = self.status()?;
        if status.operation.is_some() {
            return Ok(Some(IntegrateBlock::OperationInProgress));
        }
        if !status.conflicted.is_empty() || !status.staged.is_empty() || !status.unstaged.is_empty() {
            return Ok(Some(IntegrateBlock::Uncommitted));
        }
        if status.branch.is_none() {
            return Ok(Some(IntegrateBlock::Detached));
        }
        Ok(None)
    }

    /// What merging the local branch `branch` into the current branch, or
    /// rebasing it onto the current branch, would do.
    pub fn integrate_preview(&self, action: IntegrateAction, branch: &str) -> Result<IntegratePreview, String> {
        check_existing_branch(branch)?;
        let current = self.current_branch()?;
        if current == branch {
            return Err(format!("{branch} is the current branch."));
        }
        let full = format!("refs/heads/{branch}");
        let branch_head = self
            .resolve(&full)?
            .ok_or_else(|| format!("There is no branch named {branch} here."))?;
        let current_head = self
            .resolve("HEAD")?
            .ok_or_else(|| "This branch has no commits yet.".to_string())?;
        let mut block = self.integrate_blocked()?;
        let mut stranded = (Vec::new(), 0);
        let (commits, total, replayed, fast_forward) = match action {
            IntegrateAction::Merge => {
                let (commits, total) = self.commits_missing_from(&current_head, &branch_head)?;
                let (ahead, _) = self.ahead_behind(&current_head, &branch_head)?;
                let can_forward = ahead == 0 && total > 0;
                let ff = self.merge_fast_forward()?;
                if block.is_none() && ff == FastForward::Only && !can_forward && total > 0 {
                    block = Some(IntegrateBlock::FastForwardOnly { current: current.clone(), branch: branch.to_string() });
                }
                (commits, total, 0, can_forward && ff != FastForward::Never)
            }
            IntegrateAction::Rebase => {
                if block.is_none() {
                    if let Some(worktree) = self.branch_worktree(branch)? {
                        block = Some(IntegrateBlock::CheckedOut { branch: branch.to_string(), worktree });
                    }
                }
                let (commits, total) = self.commits_missing_from(&branch_head, &current_head)?;
                let (replayed, _) = self.ahead_behind(&branch_head, &current_head)?;
                if total > 0 {
                    stranded = self.stranded_branches(&current_head, &branch_head, branch)?;
                }
                (commits, total, replayed, false)
            }
        };
        let conflicts = if total == 0 || fast_forward {
            Some(Vec::new())
        } else {
            self.predicted_conflicts(&current_head, &branch_head)?
        };
        Ok(IntegratePreview {
            action,
            branch: branch.to_string(),
            branch_head,
            current,
            current_head,
            commits,
            total,
            replayed,
            fast_forward,
            conflicts,
            blocked: block.as_ref().map(IntegrateBlock::to_string),
            block,
            stranded: stranded.0,
            stranded_total: stranded.1,
        })
    }
}

/// A cherry-pick or a revert of one commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickAction {
    CherryPick,
    Revert,
}

impl PickAction {
    fn operation(self) -> Operation {
        match self {
            Self::CherryPick => Operation::CherryPick,
            Self::Revert => Operation::Revert,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

impl WriteRepo<'_> {
    /// Fail unless a merge, rebase, cherry-pick or revert can start, and
    /// the current branch is still at `expected_head`, and is `expected`
    /// when that names one. Returns the branch.
    fn ready_to_integrate(&self, expected: Option<&str>, expected_head: &str) -> Result<String, MergeRefusal> {
        if let Some(block) = self.repo.integrate_blocked()? {
            return Err(MergeRefusal::Blocked(block));
        }
        let current = self.repo.current_branch()?;
        if expected.is_some_and(|branch| branch != current) {
            return Err(MergeRefusal::OtherBranch(current));
        }
        let head = self.repo.resolve("HEAD")?.unwrap_or_default();
        if head != check_hash(expected_head)? {
            return Err(MergeRefusal::CurrentMoved(current));
        }
        Ok(current)
    }

    /// Fail unless the local branch `branch` is still at `expected`.
    fn branch_at(&self, branch: &str, expected: &str) -> Result<String, MergeRefusal> {
        check_existing_branch(branch)?;
        let full = format!("refs/heads/{branch}");
        let now = self
            .repo
            .resolve(&full)?
            .ok_or_else(|| format!("There is no branch named {branch} here."))?;
        if now != check_hash(expected)? {
            return Err(MergeRefusal::BranchMoved(branch.to_string()));
        }
        Ok(now)
    }

    /// What a write that failed left behind: the conflicts of the
    /// operation it stopped in. git's own error when it stopped with no
    /// file in conflict, as when signing fails, or stopped in no operation.
    pub(crate) fn stopped_or(&self, error: String) -> Result<IntegrateOutcome, String> {
        let Some(operation) = self.repo.status()?.operation else {
            return Err(error);
        };
        let (conflicts, _) = self.repo.conflict_files()?;
        if conflicts.is_empty() {
            return Err(error);
        }
        Ok(IntegrateOutcome::Stopped {
            operation,
            conflicts: conflicts.into_iter().map(|c| c.path).collect(),
        })
    }

    /// Record a finished operation for Undo, and pass it on. One that
    /// left its branch where it was, as a Skip that ends a sequence, is not
    /// recorded: it would hide the real last action.
    pub(crate) fn recorded(&self, outcome: IntegrateOutcome, summary: String) -> IntegrateOutcome {
        if let IntegrateOutcome::Done { operation, branch, before, after, .. } = &outcome {
            if before == after {
                return outcome;
            }
            let moved = Recorded::BranchMoved {
                action: MoveAction::for_operation(*operation),
                branch: branch.clone(),
                before: Some(before.clone()),
                after: after.clone(),
            };
            self.record(moved, summary);
        }
        outcome
    }

    /// Remember where `branch` was before an operation the Git area
    /// started that stopped on conflicts, so Continue can record it for
    /// Undo ([`PendingStart`]). Any other outcome clears what was
    /// remembered.
    pub(crate) fn remember_start(&self, outcome: &IntegrateOutcome, branch: &str, before: &str) {
        let Some(log) = &self.undo else { return };
        let pending = match outcome {
            IntegrateOutcome::Stopped { operation, .. } => self.start_key(*operation).map(|key| PendingStart {
                operation: *operation,
                branch: branch.to_string(),
                before: before.to_string(),
                key,
            }),
            _ => None,
        };
        if let Err(e) = log.set_pending(pending) {
            eprintln!("[automatic] git: could not record the operation's start for Undo: {}", e);
        }
    }

    /// What the operation in progress brings in, which ties a
    /// [`PendingStart`] to it: a merge's or pick's incoming commit, or a
    /// rebase's new base. `None` when it cannot be read.
    pub(crate) fn start_key(&self, operation: Operation) -> Option<String> {
        let state = self.repo.operation_state().ok()??;
        if state.operation != operation {
            return None;
        }
        let commit = if operation == Operation::Rebase { state.onto } else { state.incoming };
        commit.map(|c| c.hash)
    }

    /// Merge the local branch `branch`, still at `branch_head`, into the
    /// current branch, still at `current_head`. A fast-forward when the
    /// user's config allows one, else a merge commit with the message
    /// "Merge branch '<branch>' into <current>". Stops on a conflict.
    pub fn merge_branch(&self, branch: &str, branch_head: &str, current_head: &str) -> Result<IntegrateOutcome, String> {
        Ok(self.merge_from(branch, branch_head, None, current_head)?.outcome)
    }

    /// [`WriteRepo::merge_branch`] into `into`, for a caller that runs
    /// unattended: refused unless `into` is the current branch, and with the
    /// kind of each refusal. It returns [`IntegrateOutcome::Stopped`] only
    /// for its own merge. A stop in one that somebody else started is
    /// refused as [`IntegrateBlock::OperationInProgress`].
    pub fn try_merge_branch(
        &self,
        branch: &str,
        branch_head: &str,
        into: &str,
        current_head: &str,
    ) -> Result<IntegrateOutcome, MergeRefusal> {
        let merge = self.merge_from(branch, branch_head, Some(into), current_head)?;
        if matches!(merge.outcome, IntegrateOutcome::Stopped { .. }) && !merge.own {
            return Err(MergeRefusal::Blocked(IntegrateBlock::OperationInProgress));
        }
        Ok(merge.outcome)
    }

    /// Check that the merge can start, then run it.
    fn merge_from(
        &self,
        branch: &str,
        branch_head: &str,
        into: Option<&str>,
        current_head: &str,
    ) -> Result<BranchMerge, MergeRefusal> {
        let current = self.ready_to_integrate(into, current_head)?;
        let theirs = self.branch_at(branch, branch_head)?;
        let before = check_hash(current_head)?;
        if self.repo.ahead_behind(&before, &theirs)?.1 == 0 {
            return Ok(BranchMerge { outcome: IntegrateOutcome::UpToDate, own: true });
        }
        // Unattended only: git moves the branch last, so a lock on it stops
        // a merge after its files have changed.
        if let Some(lock) = into.and_then(|into| self.branch_lock(into)) {
            return Err(MergeRefusal::Locked { reason: lock.clone(), lock });
        }
        self.run_merge(branch, &theirs, &current, &before)
    }

    /// The message about another git command that holds the lock of local
    /// branch `branch`, or of this checkout's HEAD.
    fn branch_lock(&self, branch: &str) -> Option<String> {
        let branch_lock = self.paths.common_dir.join(format!("refs/heads/{branch}.lock"));
        [branch_lock, self.paths.git_dir.join("HEAD.lock")].iter().find(|lock| lock.exists()).map(|lock| locked_message(lock))
    }

    /// Run `git merge` of `branch`, at `theirs`, into `current`, at
    /// `before`. The caller has checked that it can start.
    pub(super) fn run_merge(&self, branch: &str, theirs: &str, current: &str, before: &str) -> Result<BranchMerge, MergeRefusal> {
        let ff = self.repo.merge_fast_forward()?;
        let message = MessageFile::new(&format!("Merge branch '{branch}' into {current}"))?;
        let mut a = args(["merge", "--no-edit", ff.arg()]);
        a.push(message.arg());
        a.extend(args(["--end-of-options", theirs]));
        let already_merging = self.start_key(Operation::Merge).is_some();
        let (outcome, own) = match self.run_with(&a, "merge", Kind::Tree, Editor::Refuse) {
            Ok(_) => (self.finished(Operation::Merge, current, before.to_string())?, true),
            Err(failure) => self.after_failed_merge(failure, already_merging, theirs)?,
        };
        self.remember_start(&outcome, current, before);
        Ok(BranchMerge { outcome: self.recorded(outcome, format!("Merge {branch} into {current}")), own })
    }

    /// What a `git merge` of `theirs` that ended in `failure` left: the stop
    /// it is in, and whether that is its own, or why it did not merge.
    /// `already_merging`: a merge was in progress right before it.
    ///
    /// Only [`MERGE_STOPPED`] proves that the merge in progress is git's
    /// own. Git dies with another code both when it finds a merge that began
    /// a moment before, and when its own fails, as when signing fails.
    pub(super) fn after_failed_merge(
        &self,
        failure: RunFailure,
        already_merging: bool,
        theirs: &str,
    ) -> Result<(IntegrateOutcome, bool), MergeRefusal> {
        let RunFailure { message, locked, started, code } = failure;
        let maybe_own = started && !already_merging && self.start_key(Operation::Merge).as_deref() == Some(theirs);
        let own = maybe_own && code == Some(MERGE_STOPPED);
        let reason = match self.stopped_or(message) {
            Ok(stopped) => return Ok((stopped, own)),
            Err(reason) => reason,
        };
        if own {
            return Err(MergeRefusal::Unfinished(reason));
        }
        if maybe_own {
            return Err(MergeRefusal::UnfinishedInDoubt(reason));
        }
        if started {
            match self.changes_left(theirs, locked.is_some()) {
                Ok(Some((staged, unstaged))) => return Err(MergeRefusal::LeftChanges { reason, staged, unstaged }),
                Ok(None) => {}
                Err(e) => return Err(MergeRefusal::Failed(format!("{reason}\n\n{e}"))),
            }
        }
        Err(match locked {
            Some(lock) => MergeRefusal::Locked { reason, lock },
            None => MergeRefusal::Failed(reason),
        })
    }

    /// How many staged and unstaged files a merge of `theirs` that failed
    /// left in the checkout, which was clean before it. `None` for none. When
    /// a lock stopped it, the changes can be those of the command that holds
    /// the lock, so they count only when the index is exactly at `theirs`.
    fn changes_left(&self, theirs: &str, locked: bool) -> Result<Option<(usize, usize)>, String> {
        let status = self.repo.status()?;
        let (staged, unstaged) = (status.staged.len(), status.unstaged.len());
        if status.operation.is_some() || staged + unstaged == 0 || (locked && !self.repo.index_is_at(theirs)?) {
            return Ok(None);
        }
        Ok(Some((staged, unstaged)))
    }

    /// Rebase the local branch `branch`, still at `branch_head`, onto the
    /// current branch, still at `current_head`: git switches to `branch`
    /// and replays its own commits on top. `branch` stays checked out
    /// after. A branch checked out in another worktree is refused. Stops
    /// on a conflict.
    pub fn rebase_branch(&self, branch: &str, branch_head: &str, current_head: &str) -> Result<IntegrateOutcome, String> {
        let current = self.ready_to_integrate(None, current_head)?;
        if current == branch {
            return Err(format!("{branch} is the current branch."));
        }
        let before = self.branch_at(branch, branch_head)?;
        if let Some(worktree) = self.repo.branch_worktree(branch)? {
            return Err(format!(
                "{branch} is checked out in the worktree at {worktree}, so it cannot be rebased here."
            ));
        }
        let onto = check_hash(current_head)?;
        if self.repo.ahead_behind(&before, &onto)?.1 == 0 {
            return Ok(IntegrateOutcome::UpToDate);
        }
        let mut a = rebase_args();
        a.extend(args(["--end-of-options", &onto, branch]));
        let outcome = match self.run(&a, "rebase", Kind::Tree) {
            Ok(_) => self.finished(Operation::Rebase, branch, before.clone())?,
            Err(e) => self.stopped_or(e)?,
        };
        self.remember_start(&outcome, branch, &before);
        Ok(self.recorded(outcome, format!("Rebase {branch} onto {current}")))
    }

    /// Cherry-pick or revert the commit `hash` on the current branch,
    /// still at `current_head`. A merge commit needs `mainline`, the
    /// parent (from 1) its change is taken against. A pick whose change is
    /// already here is undone at once, so nothing is left half done.
    pub fn pick(&self, action: PickAction, hash: &str, mainline: Option<u32>, current_head: &str) -> Result<IntegrateOutcome, String> {
        let current = self.ready_to_integrate(None, current_head)?;
        let found = self.repo.commit_parents(&check_hash(hash)?)?;
        let (commit, parents) = (found.hash, found.parents);
        let short = &commit[..commit.len().min(7)];
        let mut a = args([action.verb()]);
        match (parents.len(), mainline) {
            (0, _) => return Err(format!("{short} is the first commit, so it has no change to {} on its own.", action.verb())),
            (1, None) => {}
            (1, Some(_)) => return Err(format!("{short} has one parent, so there is no parent to choose.")),
            (n, None) => {
                return Err(format!(
                    "{short} is a merge commit with {n} parents. Choose which parent its change is measured against."
                ))
            }
            (n, Some(m)) if m == 0 || m as usize > n => {
                return Err(format!("{short} has {n} parents, so choose a parent from 1 to {n}."))
            }
            (_, Some(m)) => a.extend(args([format!("--mainline={m}")])),
        }
        if action == PickAction::Revert {
            a.extend(args(["--no-edit"]));
        }
        a.extend(args(["--end-of-options", &commit]));
        let before = check_hash(current_head)?;
        let outcome = match self.run(&a, action.verb(), Kind::Tree) {
            Ok(_) => self.finished(action.operation(), &current, before.clone())?,
            Err(e) => {
                if self.repo.status()?.operation == Some(action.operation()) && self.repo.is_empty_pick()? {
                    // git stopped with nothing in conflict and nothing to
                    // commit: the change is already here.
                    let abort = args([action.verb(), "--abort"]);
                    self.run(&abort, action.verb(), Kind::Tree)?;
                    return Err(format!(
                        "The change in {short} is already on {current}, so there is nothing to {}. Nothing changed.",
                        action.verb()
                    ));
                }
                self.stopped_or(e)?
            }
        };
        self.remember_start(&outcome, &current, &before);
        let verb = if action == PickAction::Revert { "Revert" } else { "Cherry-pick" };
        Ok(self.recorded(outcome, format!("{verb} {short} onto {current}")))
    }

    /// The outcome of an operation that finished: `branch` moved from
    /// `before` to where it is now.
    pub(crate) fn finished(&self, operation: Operation, branch: &str, before: String) -> Result<IntegrateOutcome, String> {
        let full = format!("refs/heads/{branch}");
        let after = self
            .repo
            .resolve(&full)?
            .ok_or_else(|| format!("{branch} is gone after the {}.", operation_word(operation)))?;
        Ok(IntegrateOutcome::Done {
            operation,
            branch: branch.to_string(),
            before,
            after,
            not_undoable: None,
        })
    }
}

/// `git rebase` and its options, without the commits: the merge backend
/// (`--merge`), so a `rebase.backend = apply` setting never starts the
/// older mode the conflict view cannot drive; no autosquash or autostash;
/// and no other branch moved with it. `rebase.updateRefs` is set off as
/// config, not with `--no-update-refs`, which git before 2.38 lacks.
pub(crate) fn rebase_args() -> Vec<std::ffi::OsString> {
    args([
        "-c",
        "rebase.updateRefs=false",
        "rebase",
        "--merge",
        "--no-autosquash",
        "--no-autostash",
    ])
}

/// An operation as one word for a message.
pub(crate) fn operation_word(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "merge",
        Operation::Rebase => "rebase",
        Operation::CherryPick => "cherry-pick",
        Operation::Revert => "revert",
    }
}
