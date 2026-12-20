//! Undo the last action the Git area made.
//!
//! Only actions the Git area made itself can be undone. Each one it makes
//! is recorded in a machine-local log ([`UndoLog`]) with the refs and
//! hashes before and after. Undo is offered only while the repository is
//! still in the recorded after-state, and the preview says exactly what it
//! will do ([`GitRepo::undo_preview`]). A push is never undone: it changed
//! the remote, which Undo never touches.
//!
//! Undo moves refs with a compare-and-swap where git has one
//! (`update-ref <ref> <new> <old>`), so a ref that moved after the check
//! is left alone. Undoing a merge, rebase, cherry-pick or revert resets
//! the branch with `reset --keep`, which needs a tree without changes.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{args, Kind, WriteRepo};
use crate::core::git_ops::status::Operation;
use crate::core::git_ops::validate::{check_hash, check_tag};
use crate::core::git_ops::write::branches::check_existing_branch;
use crate::core::git_ops::GitRepo;

/// Actions the log keeps per checkout, newest last.
pub const MAX_LOGGED: usize = 20;

/// What moved a branch HEAD is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveAction {
    Commit,
    Amend,
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl MoveAction {
    /// The action for an operation that finished.
    pub fn for_operation(operation: Operation) -> Self {
        match operation {
            Operation::Merge => Self::Merge,
            Operation::Rebase => Self::Rebase,
            Operation::CherryPick => Self::CherryPick,
            Operation::Revert => Self::Revert,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Amend => "change to the last commit",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

/// One action the Git area made, with what Undo needs to reverse it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Recorded {
    /// The branch HEAD is on moved from `before` to `after`. `before` is
    /// `None` for a repository's first commit.
    #[serde(rename_all = "camelCase")]
    BranchMoved {
        action: MoveAction,
        branch: String,
        before: Option<String>,
        after: String,
    },
    BranchCreated { name: String, at: String },
    BranchDeleted { name: String, at: String },
    BranchRenamed { from: String, to: String, at: String },
    /// `object` is what the tag ref holds: the tag object of an annotated
    /// tag, or the commit of a lightweight one.
    TagCreated { name: String, object: String },
    TagDeleted { name: String, object: String },
    StashDropped { hash: String, message: String },
}

/// A recorded action with its time and a line naming it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoggedAction {
    pub action: Recorded,
    /// Such as `Commit "Fix the header"`.
    pub summary: String,
    /// RFC 3339.
    pub at: String,
}

impl LoggedAction {
    pub fn now(action: Recorded, summary: String) -> Self {
        Self {
            action,
            summary,
            at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct LogFile {
    actions: Vec<LoggedAction>,
    /// The operation the Git area started that stopped on conflicts, and
    /// is not finished yet. See [`PendingStart`].
    #[serde(default)]
    pending: Option<PendingStart>,
}

/// A merge, rebase, cherry-pick, revert or pull the Git area started that
/// stopped on conflicts: where its branch was before it, in the app's own
/// log. Continue and Skip take Undo's "before" only from here, never from
/// the repository's state files, which a downloaded repository controls.
/// An operation started outside the Git area has none, so Undo cannot
/// reverse it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingStart {
    pub operation: Operation,
    pub branch: String,
    pub before: String,
    /// What the operation brings in, as its state named it when it
    /// stopped: the merged or picked commit, or a rebase's new base. Ties
    /// this entry to that one operation.
    pub key: String,
}

/// The machine-local log of one checkout's actions: a JSON file under
/// Automatic's own folder, named from the checkout's path. Never inside
/// the repository.
#[derive(Debug, Clone)]
pub struct UndoLog {
    path: PathBuf,
}

/// Changes to any log file, so two writes never interleave.
static LOG_CHANGES: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl UndoLog {
    /// The log for the checkout whose top is `top`, in `folder`.
    pub fn for_checkout(folder: &Path, top: &Path) -> Self {
        let top = std::fs::canonicalize(top).unwrap_or_else(|_| top.to_path_buf());
        let key = hex::encode(Sha256::digest(top.to_string_lossy().as_bytes()));
        Self {
            path: folder.join(format!("{key}.json")),
        }
    }

    fn load(&self) -> Result<LogFile, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| format!("The Git area's undo log at {} is damaged: {}", self.path.display(), e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(LogFile::default()),
            Err(e) => Err(format!("Could not read {}: {}", self.path.display(), e)),
        }
    }

    fn save(&self, file: &LogFile) -> Result<(), String> {
        let folder = self
            .path
            .parent()
            .ok_or_else(|| format!("{} has no folder", self.path.display()))?;
        std::fs::create_dir_all(folder).map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
        let text = serde_json::to_string_pretty(file).map_err(|e| format!("Could not encode the undo log: {}", e))?;
        crate::core::replace_via_temp(&self.path, &text)
    }

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        // A panic while holding it left no half-written file: the save is
        // a rename.
        LOG_CHANGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The newest action, if any.
    pub fn last(&self) -> Result<Option<LoggedAction>, String> {
        Ok(self.load()?.actions.pop())
    }

    /// Add `action` as the newest. Keeps [`MAX_LOGGED`].
    pub fn record(&self, action: LoggedAction) -> Result<(), String> {
        let _changing = Self::lock();
        let mut file = self.load()?;
        file.actions.push(action);
        let extra = file.actions.len().saturating_sub(MAX_LOGGED);
        file.actions.drain(..extra);
        self.save(&file)
    }

    /// The operation the Git area started and has not finished, if any.
    pub fn pending(&self) -> Result<Option<PendingStart>, String> {
        Ok(self.load()?.pending)
    }

    /// Set or clear the pending start.
    pub fn set_pending(&self, pending: Option<PendingStart>) -> Result<(), String> {
        let _changing = Self::lock();
        let mut file = self.load()?;
        if file.pending != pending {
            file.pending = pending;
            self.save(&file)?;
        }
        Ok(())
    }

    /// Remove the newest action when it is `action`, after an undo.
    pub fn remove_last(&self, action: &LoggedAction) -> Result<(), String> {
        let _changing = Self::lock();
        let mut file = self.load()?;
        if file.actions.last() == Some(action) {
            file.actions.pop();
            self.save(&file)?;
        }
        Ok(())
    }
}

/// What Undo would do for the newest action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoPreview {
    pub action: LoggedAction,
    /// What undo will do, one sentence each. Empty when it cannot.
    pub steps: Vec<String>,
    /// Why it cannot be undone now, or `None` when it can.
    pub refused: Option<String>,
    /// Remote branches that already have the commit undo takes off the
    /// branch. Undo never changes them.
    pub on_remote: Vec<String>,
}

fn short(hash: &str) -> &str {
    &hash[..hash.len().min(7)]
}

impl GitRepo {
    /// The full hash `reference` holds, or `None`.
    fn ref_value(&self, reference: &str) -> Result<Option<String>, String> {
        self.resolve(reference)
    }

    /// Whether git has the object `hash`.
    fn has_object(&self, hash: &str) -> Result<bool, String> {
        let hash = check_hash(hash)?;
        Ok(self.resolve(&format!("{hash}^{{object}}"))?.is_some())
    }

    /// Remote branches that have `commit`.
    fn remotes_with(&self, commit: &str) -> Result<Vec<String>, String> {
        let contains = format!("--contains={commit}");
        let out = self.output(
            &["for-each-ref", &contains, "--format=%(refname:short)%00%(symref)", "refs/remotes"],
            "for-each-ref",
        )?;
        Ok(String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| l.split_once('\0'))
            .filter(|(_, symref)| symref.is_empty())
            .map(|(name, _)| name.to_string())
            .take(3)
            .collect())
    }

    /// What undoing `action` would do now, or why it cannot. Reads only.
    pub fn undo_preview(&self, action: &LoggedAction) -> Result<UndoPreview, String> {
        let mut preview = UndoPreview {
            action: action.clone(),
            steps: Vec::new(),
            refused: None,
            on_remote: Vec::new(),
        };
        match self.undo_check(&action.action)? {
            Ok(steps) => preview.steps = steps,
            Err(reason) => preview.refused = Some(reason),
        }
        if let Recorded::BranchMoved { after, .. } = &action.action {
            if preview.refused.is_none() {
                preview.on_remote = self.remotes_with(after)?;
            }
        }
        Ok(preview)
    }

    /// `Ok(Ok(steps))` when `action` can be undone now, `Ok(Err(why))`
    /// when the repository is no longer in its after-state.
    fn undo_check(&self, action: &Recorded) -> Result<Check, String> {
        match action {
            Recorded::BranchMoved { action, branch, before, after } => self.check_moved(*action, branch, before.as_deref(), after),
            Recorded::BranchCreated { name, at } => self.check_created(name, at),
            Recorded::BranchDeleted { name, at } => self.check_deleted(name, at),
            Recorded::BranchRenamed { from, to, at } => self.check_renamed(from, to, at),
            Recorded::TagCreated { name, object } => self.check_tag_created(name, object),
            Recorded::TagDeleted { name, object } => self.check_tag_deleted(name, object),
            Recorded::StashDropped { hash, message } => self.check_stash_dropped(hash, message),
        }
    }

    fn check_moved(&self, action: MoveAction, branch: &str, before: Option<&str>, after: &str) -> Result<Check, String> {
        let Some(before) = before else {
            return Ok(Err("This was the repository's first commit, so there is nothing to go back to.".into()));
        };
        if self.head_branch()?.as_deref() != Some(branch) || self.ref_value(&format!("refs/heads/{branch}"))?.as_deref() != Some(after) {
            return Ok(Err(moved()));
        }
        let status = self.status()?;
        if status.operation.is_some() {
            return Ok(Err("A merge, rebase, cherry-pick or revert is in progress. Finish or abort it first.".into()));
        }
        Ok(match action {
            MoveAction::Commit => Ok(vec![
                format!("Move {branch} back to {}, the commit before.", short(before)),
                "The commit's changes stay staged, so you can commit them again.".into(),
            ]),
            MoveAction::Amend => Ok(vec![
                format!("Move {branch} back to {}, the commit as it was before you changed it.", short(before)),
                "What the change added stays staged.".into(),
            ]),
            _ => {
                if let Some(reason) = self.config_includes_refusal()? {
                    return Ok(Err(reason));
                }
                if !status.staged.is_empty() || !status.unstaged.is_empty() || !status.conflicted.is_empty() {
                    return Ok(Err("You have changes that are not committed. Commit or stash them first.".into()));
                }
                let mut steps = vec![
                    format!("Move {branch} back to {}, where it was before the {}.", short(before), action.word()),
                    "The working tree is set to match. New files you made stay.".into(),
                ];
                if action == MoveAction::Rebase {
                    steps.push(format!("{branch} stays checked out."));
                }
                Ok(steps)
            }
        })
    }

    fn check_created(&self, name: &str, at: &str) -> Result<Check, String> {
        Ok(if self.ref_value(&format!("refs/heads/{name}"))?.as_deref() != Some(at) {
            Err(moved())
        } else if self.head_branch()?.as_deref() == Some(name) {
            Err(format!("{name} is the current branch. Switch to another branch first."))
        } else if let Some(worktree) = self.branch_worktree(name)? {
            Err(format!("{name} is checked out in the worktree at {worktree}."))
        } else {
            Ok(vec![format!("Delete the branch {name}, which is still at {}.", short(at))])
        })
    }

    fn check_deleted(&self, name: &str, at: &str) -> Result<Check, String> {
        Ok(if self.ref_value(&format!("refs/heads/{name}"))?.is_some() {
            Err(format!("A branch named {name} exists again."))
        } else if !self.has_object(at)? {
            Err(format!("git no longer has the commit {}.", short(at)))
        } else {
            Ok(vec![
                format!("Make the branch {name} again at {}.", short(at)),
                "Its upstream setting does not come back.".into(),
            ])
        })
    }

    fn check_renamed(&self, from: &str, to: &str, at: &str) -> Result<Check, String> {
        Ok(if self.ref_value(&format!("refs/heads/{to}"))?.as_deref() != Some(at) {
            Err(moved())
        } else if self.ref_value(&format!("refs/heads/{from}"))?.is_some() {
            Err(format!("A branch named {from} exists again."))
        } else {
            Ok(vec![format!("Rename {to} back to {from}.")])
        })
    }

    fn check_tag_created(&self, name: &str, object: &str) -> Result<Check, String> {
        Ok(if self.ref_value(&format!("refs/tags/{name}"))?.as_deref() != Some(object) {
            Err(moved())
        } else {
            Ok(vec![format!("Delete the tag {name} here. A copy you pushed stays on the remote.")])
        })
    }

    fn check_tag_deleted(&self, name: &str, object: &str) -> Result<Check, String> {
        Ok(if self.ref_value(&format!("refs/tags/{name}"))?.is_some() {
            Err(format!("A tag named {name} exists again."))
        } else if !self.has_object(object)? {
            Err(format!("git no longer has what the tag {name} pointed at."))
        } else {
            Ok(vec![format!("Make the tag {name} again, pointing where it did.")])
        })
    }

    fn check_stash_dropped(&self, hash: &str, message: &str) -> Result<Check, String> {
        Ok(if self.stash_slots()?.iter().any(|s| s.hash == hash) {
            Err("That stash is in the stash list again.".into())
        } else if !self.has_object(hash)? {
            Err("git no longer has that stash.".into())
        } else {
            Ok(vec![format!("Put the stash \"{message}\" back in the stash list.")])
        })
    }
}

/// What undo would do, one sentence per step, or why it cannot.
type Check = Result<Vec<String>, String>;

/// The refusal for an action whose after-state is gone.
fn moved() -> String {
    "The repository changed since then, so this can no longer be undone here.".to_string()
}

impl WriteRepo<'_> {
    /// Undo `action`, after checking again that the repository is still
    /// in its after-state.
    pub fn undo(&self, action: &LoggedAction) -> Result<(), String> {
        // The outer error is a failed read, the inner one a refusal.
        self.repo.undo_check(&action.action)??;
        let reason = format!("Automatic: undo {}", action.summary.replace(['\n', '\r'], " "));
        match &action.action {
            Recorded::BranchMoved { action: kind, branch, before, after } => self.undo_moved(*kind, branch, before.as_deref(), after, &reason),
            Recorded::BranchCreated { name, .. } => {
                check_existing_branch(name)?;
                let a = args(["branch", "--delete", "--force", "--end-of-options", name]);
                self.run(&a, "branch", Kind::Refs).map(|_| ())
            }
            Recorded::BranchDeleted { name, at } => {
                check_existing_branch(name)?;
                let at = check_hash(at)?;
                let a = args(["branch", "--end-of-options", name, &at]);
                self.run(&a, "branch", Kind::Refs).map(|_| ())
            }
            Recorded::BranchRenamed { from, to, .. } => {
                check_existing_branch(from)?;
                check_existing_branch(to)?;
                let a = args(["branch", "--move", "--end-of-options", to, from]);
                self.run(&a, "branch", Kind::Refs).map(|_| ())
            }
            Recorded::TagCreated { name, object } => self.undo_tag(name, object, &reason, true),
            Recorded::TagDeleted { name, object } => self.undo_tag(name, object, &reason, false),
            Recorded::StashDropped { hash, message } => {
                let hash = check_hash(hash)?;
                // `stash store` reads `--end-of-options` as its commit. The
                // hash is checked hex, so it is no option.
                let a = args(["stash".to_string(), "store".into(), format!("--message={message}"), hash]);
                self.run(&a, "stash store", Kind::Tree).map(|_| ())
            }
        }
    }

    /// Move `branch` back to `before`. A commit or amend moves only the
    /// ref, with a compare-and-swap, so the index keeps the changes. A
    /// merge, rebase, cherry-pick or revert resets with `reset --keep`.
    fn undo_moved(&self, kind: MoveAction, branch: &str, before: Option<&str>, after: &str, reason: &str) -> Result<(), String> {
        check_existing_branch(branch)?;
        let before = check_hash(before.unwrap_or_default())?;
        let after = check_hash(after)?;
        let a = match kind {
            MoveAction::Commit | MoveAction::Amend => {
                let a = args(["update-ref", "-m", reason, "--end-of-options", &format!("refs/heads/{branch}"), &before, &after]);
                return self.run(&a, "update-ref", Kind::Refs).map(|_| ());
            }
            _ => args(["reset", "--keep", "--end-of-options", &before]),
        };
        self.run(&a, "reset", Kind::Tree).map(|_| ())
    }

    /// Delete the tag `name` again (`created`), or make it again, both
    /// with a compare-and-swap on `object`.
    fn undo_tag(&self, name: &str, object: &str, reason: &str, created: bool) -> Result<(), String> {
        check_tag(name)?;
        let object = check_hash(object)?;
        let full = format!("refs/tags/{name}");
        let a = if created {
            args(["update-ref", "-m", reason, "-d", "--end-of-options", &full, &object])
        } else {
            // An empty old value: the tag must not exist.
            args(["update-ref", "-m", reason, "--end-of-options", &full, &object, ""])
        };
        self.run(&a, "update-ref", Kind::Refs).map(|_| ())
    }
}

/// One line naming a commit by its subject, for a summary.
pub fn commit_summary(kind: MoveAction, subject: &str) -> String {
    let subject = subject.lines().next().unwrap_or("").trim();
    let subject = if subject.chars().count() > 72 {
        format!("{}…", subject.chars().take(71).collect::<String>())
    } else {
        subject.to_string()
    };
    match kind {
        MoveAction::Commit => format!("Commit \"{subject}\""),
        MoveAction::Amend => format!("Change to the last commit \"{subject}\""),
        _ => subject,
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn the_log_keeps_the_newest_and_removes_only_the_last() {
        let dir = tempfile::tempdir().unwrap();
        let log = UndoLog::for_checkout(dir.path(), Path::new("/no/such/checkout"));
        assert_eq!(log.last().unwrap(), None);
        let entry = |n: usize| {
            LoggedAction::now(
                Recorded::TagCreated {
                    name: format!("v{n}"),
                    object: "a".repeat(40),
                },
                format!("Tag v{n}"),
            )
        };
        for n in 0..MAX_LOGGED + 3 {
            log.record(entry(n)).unwrap();
        }
        let last = log.last().unwrap().unwrap();
        assert_eq!(last.summary, format!("Tag v{}", MAX_LOGGED + 2));
        log.remove_last(&entry(0)).unwrap();
        assert_eq!(log.last().unwrap().unwrap(), last, "only the newest is removed");
        log.remove_last(&last).unwrap();
        assert_eq!(log.last().unwrap().unwrap().summary, format!("Tag v{}", MAX_LOGGED + 1));
    }

    #[test]
    fn summaries_are_one_short_line() {
        assert_eq!(commit_summary(MoveAction::Commit, "Fix it\n\nbody"), "Commit \"Fix it\"");
        let long = "x".repeat(100);
        assert!(commit_summary(MoveAction::Amend, &long).chars().count() < 110);
    }
}
