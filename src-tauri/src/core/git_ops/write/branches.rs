//! Creating, switching to, renaming and deleting branches.
//!
//! The queries are the reads the Branches tab already makes: whether the
//! tree has changes ([`GitRepo::status`]) and where each branch is checked
//! out ([`GitRepo::branches`]).

use serde::Deserialize;

use super::undo::Recorded;
use super::{args, Kind, WriteRepo};
use crate::core::git_ops::validate::{check_branch_ref, check_hash, check_new_branch, check_tag};
use crate::core::git_ops::GitRepo;

/// Where a new branch or tag starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartPoint {
    /// The current commit.
    Head,
    /// A commit, by hash.
    Commit(String),
    /// A full branch ref, local or remote, or a full tag ref.
    Ref(String),
}

impl StartPoint {
    /// Read a start point: `None` for the current commit, a hash, or a full
    /// `refs/heads/`, `refs/remotes/` or `refs/tags/` ref.
    pub fn parse(value: Option<&str>) -> Result<Self, String> {
        let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
            return Ok(Self::Head);
        };
        if let Some(tag) = value.strip_prefix("refs/tags/") {
            check_tag(tag)?;
            return Ok(Self::Ref(value.to_string()));
        }
        if value.starts_with("refs/") {
            check_branch_ref(value)?;
            return Ok(Self::Ref(value.to_string()));
        }
        Ok(Self::Commit(check_hash(value)?))
    }

    /// The argument for git, after `--end-of-options`. `None` for HEAD.
    pub(crate) fn arg(&self) -> Option<&str> {
        match self {
            Self::Head => None,
            Self::Commit(hash) => Some(hash),
            Self::Ref(reference) => Some(reference),
        }
    }
}

/// What to do with uncommitted changes when switching branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SwitchChanges {
    /// Carry them to the other branch. git refuses when they would be
    /// overwritten.
    Bring,
    /// Stash them first, untracked files included.
    Stash,
}

impl SwitchChanges {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "bring" => Ok(Self::Bring),
            "stash" => Ok(Self::Stash),
            other => Err(format!("'{}' is not a way to switch branch", other)),
        }
    }
}

/// The name of a local branch that exists: one [`check_branch_ref`] takes
/// as `refs/heads/<name>`. Looser than [`check_new_branch`], so a branch
/// made elsewhere with an unusual name can still be used.
pub(crate) fn check_existing_branch(name: &str) -> Result<(), String> {
    check_branch_ref(&format!("refs/heads/{name}"))
        .map_err(|_| format!("'{}' is not a branch name Automatic will use", name))
}

impl GitRepo {
    /// The worktree `branch` is checked out in, when it is not this folder.
    pub(crate) fn branch_worktree(&self, branch: &str) -> Result<Option<String>, String> {
        Ok(self
            .branches()?
            .local
            .into_iter()
            .find(|b| b.name == branch)
            .and_then(|b| b.worktree))
    }

    /// Whether the working tree has tracked changes, staged or not.
    pub(crate) fn has_tracked_changes(&self) -> Result<bool, String> {
        let status = self.status()?;
        Ok(!status.staged.is_empty()
            || !status.unstaged.is_empty()
            || !status.conflicted.is_empty())
    }
}

/// The outcome of a plain branch delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeleteOutcome {
    Deleted,
    /// The branch has commits that neither the current branch nor its
    /// upstream has, so nothing was deleted. Deleting it needs force.
    NotMerged,
}

impl GitRepo {
    /// Whether every commit of the local branch `name` is in the current
    /// commit or in the branch's upstream: what `git branch -d` checks.
    fn branch_is_merged(&self, name: &str) -> Result<bool, String> {
        let reference = format!("refs/heads/{name}");
        let missing_from = |base: &str| -> Option<bool> {
            let not_base = format!("^{base}");
            self.output(
                &[
                    "rev-list",
                    "--count",
                    "--end-of-options",
                    &reference,
                    &not_base,
                    "--",
                ],
                "rev-list",
            )
            .ok()
            .map(|out| String::from_utf8_lossy(&out).trim() == "0")
        };
        if missing_from("HEAD") == Some(true) {
            return Ok(true);
        }
        // No upstream makes the read fail, which counts as not merged.
        Ok(missing_from(&format!("{reference}@{{upstream}}")) == Some(true))
    }
}

impl WriteRepo<'_> {
    /// Make branch `name` at `start`, and switch to it when `switch`. When
    /// switching, `changes` says what happens to uncommitted changes, as
    /// for [`Self::switch_branch`].
    pub fn create_branch(
        &self,
        name: &str,
        start: &StartPoint,
        switch: Option<SwitchChanges>,
    ) -> Result<(), String> {
        check_new_branch(name)?;
        match switch {
            None => {
                let mut a = args(["branch", "--end-of-options", name]);
                a.extend(args(start.arg()));
                self.run(&a, "branch", Kind::Refs)?;
            }
            Some(changes) => {
                let mut a = args([
                    "switch",
                    "--quiet",
                    "--no-guess",
                    &format!("--create={name}"),
                    "--end-of-options",
                ]);
                a.extend(args(start.arg()));
                self.switch_with(name, changes, &a)?;
            }
        }
        if let Some(at) = self.repo.resolve(&format!("refs/heads/{name}"))? {
            self.record(Recorded::BranchCreated { name: name.to_string(), at }, format!("New branch {name}"));
        }
        Ok(())
    }

    /// Switch to the local branch `name`. With [`SwitchChanges::Stash`],
    /// uncommitted changes are stashed first, and put back when the switch
    /// fails. A branch checked out in another worktree is refused.
    pub fn switch_branch(&self, name: &str, changes: SwitchChanges) -> Result<(), String> {
        check_existing_branch(name)?;
        if let Some(worktree) = self.repo.branch_worktree(name)? {
            return Err(format!(
                "{} is checked out in the worktree at {}, so it cannot be checked out here too.",
                name, worktree
            ));
        }
        let a = args(["switch", "--quiet", "--no-guess", "--end-of-options", name]);
        self.switch_with(name, changes, &a)
    }

    /// Run the switch `switch` to `target`, stashing uncommitted changes
    /// first for [`SwitchChanges::Stash`] and putting them back when the
    /// switch fails. The stash message carries a random tag, so this stash
    /// is told apart from one another session makes at the same moment.
    ///
    /// `switch` must hold `--quiet`. Without it git lists the local changes
    /// after the switch, which runs git inside each submodule of the new
    /// branch, with programs from a `.git` folder left in its checkout that
    /// the trust scan could not find while the index had no gitlink for it.
    fn switch_with(
        &self,
        target: &str,
        changes: SwitchChanges,
        switch: &[std::ffi::OsString],
    ) -> Result<(), String> {
        let message = format!(
            "Automatic: changes left before switching to {target} [{}]",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        let stashed = match changes {
            SwitchChanges::Stash if self.repo.has_tracked_changes()? || self.has_untracked()? => {
                Some(self.stash_push(Some(&message), true)?)
            }
            _ => None,
        };
        match (self.run(switch, "switch", Kind::Tree), stashed) {
            (Ok(_), _) => Ok(()),
            (Err(e), None) => Err(e),
            (Err(e), Some(hash)) => match self.stash_pop(&hash) {
                Ok(()) => Err(format!("{e}\n\nYour changes are back in the working tree.")),
                Err(back) => Err(format!(
                    "{e}\n\nYour changes are in the stash \"{message}\". Putting them back failed: {back}"
                )),
            },
        }
    }

    /// Whether the working tree has untracked files.
    fn has_untracked(&self) -> Result<bool, String> {
        Ok(!self.repo.status()?.untracked.is_empty())
    }

    /// Check out the remote branch `remote_ref` (`refs/remotes/...`) as a
    /// new local branch `local` that tracks it, and switch to it. `changes`
    /// says what happens to uncommitted changes.
    pub fn checkout_remote(
        &self,
        remote_ref: &str,
        local: &str,
        changes: SwitchChanges,
    ) -> Result<(), String> {
        if !remote_ref.starts_with("refs/remotes/") {
            return Err(format!("'{}' is not a remote branch", remote_ref));
        }
        check_branch_ref(remote_ref)?;
        check_new_branch(local)?;
        let a = args([
            "switch",
            "--quiet",
            "--no-guess",
            &format!("--create={local}"),
            "--track",
            "--end-of-options",
            remote_ref,
        ]);
        self.switch_with(local, changes, &a)
    }

    /// Rename the local branch `from` to `to`.
    pub fn rename_branch(&self, from: &str, to: &str) -> Result<(), String> {
        check_existing_branch(from)?;
        check_new_branch(to)?;
        let a = args(["branch", "--move", "--end-of-options", from, to]);
        self.run(&a, "branch", Kind::Refs)?;
        if let Some(at) = self.repo.resolve(&format!("refs/heads/{to}"))? {
            let renamed = Recorded::BranchRenamed { from: from.to_string(), to: to.to_string(), at };
            self.record(renamed, format!("Rename {from} to {to}"));
        }
        Ok(())
    }

    /// Delete the local branch `name`. Without `force`, a branch with
    /// commits that are not merged is left alone and
    /// [`DeleteOutcome::NotMerged`] says so, so the caller can ask before
    /// forcing. Any other failure is an error.
    pub fn delete_branch(&self, name: &str, force: bool) -> Result<DeleteOutcome, String> {
        check_existing_branch(name)?;
        if !force && !self.repo.branch_is_merged(name)? {
            return Ok(DeleteOutcome::NotMerged);
        }
        let mut a = args(["branch", "--delete"]);
        if force {
            a.extend(args(["--force"]));
        }
        a.extend(args(["--end-of-options", name]));
        let at = self.repo.resolve(&format!("refs/heads/{name}"))?;
        self.run(&a, "branch", Kind::Refs)?;
        if let Some(at) = at {
            self.record(Recorded::BranchDeleted { name: name.to_string(), at }, format!("Delete branch {name}"));
        }
        Ok(DeleteOutcome::Deleted)
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn start_points_are_head_a_hash_or_a_full_ref() {
        assert_eq!(StartPoint::parse(None).unwrap(), StartPoint::Head);
        assert_eq!(StartPoint::parse(Some(" ")).unwrap(), StartPoint::Head);
        assert_eq!(
            StartPoint::parse(Some("ABCD")).unwrap(),
            StartPoint::Commit("abcd".into())
        );
        assert!(matches!(
            StartPoint::parse(Some("refs/heads/main")).unwrap(),
            StartPoint::Ref(_)
        ));
        assert!(matches!(
            StartPoint::parse(Some("refs/tags/v1")).unwrap(),
            StartPoint::Ref(_)
        ));
        for bad in [
            "--orphan",
            "main",
            "HEAD~1",
            "refs/heads/-x",
            "refs/tags/-x",
        ] {
            assert!(StartPoint::parse(Some(bad)).is_err(), "{}", bad);
        }
    }
}
