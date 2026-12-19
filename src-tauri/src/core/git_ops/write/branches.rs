//! Creating, switching to, renaming and deleting branches.
//!
//! The queries are the reads the Branches tab already makes: whether the
//! tree has changes ([`GitRepo::status`]) and where each branch is checked
//! out ([`GitRepo::branches`]).

use serde::Deserialize;

use super::{args, Index, WriteRepo};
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
fn check_existing_branch(name: &str) -> Result<(), String> {
    check_branch_ref(&format!("refs/heads/{name}"))
        .map_err(|_| format!("'{}' is not a branch name Automatic will use", name))
}

impl GitRepo {
    /// The worktree `branch` is checked out in, when it is not this folder.
    fn branch_worktree(&self, branch: &str) -> Result<Option<String>, String> {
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

impl WriteRepo<'_> {
    /// Make branch `name` at `start`, and switch to it when `switch`.
    pub fn create_branch(
        &self,
        name: &str,
        start: &StartPoint,
        switch: bool,
    ) -> Result<(), String> {
        check_new_branch(name)?;
        let mut a = if switch {
            args([
                "switch",
                "--no-guess",
                &format!("--create={name}"),
                "--end-of-options",
            ])
        } else {
            args(["branch", "--end-of-options", name])
        };
        a.extend(args(start.arg()));
        let index = if switch {
            Index::Locks
        } else {
            Index::Untouched
        };
        self.run(&a, if switch { "switch" } else { "branch" }, index)
            .map(|_| ())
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
        let switch = args(["switch", "--no-guess", "--end-of-options", name]);
        let stashed = match changes {
            SwitchChanges::Stash if self.repo.has_tracked_changes()? || self.has_untracked()? => {
                let message = format!("Automatic: changes left before switching to {name}");
                Some(self.stash_push(Some(&message), true)?)
            }
            _ => None,
        };
        match (self.run(&switch, "switch", Index::Locks), stashed) {
            (Ok(_), _) => Ok(()),
            (Err(e), None) => Err(e),
            (Err(e), Some(hash)) => match self.stash_pop(&hash) {
                Ok(()) => Err(format!("{e}\n\nYour changes are back in the working tree.")),
                Err(back) => Err(format!(
                    "{e}\n\nYour changes are in the stash \"Automatic: changes left before switching to {name}\". \
                     Putting them back failed: {back}"
                )),
            },
        }
    }

    /// Whether the working tree has untracked files.
    fn has_untracked(&self) -> Result<bool, String> {
        Ok(!self.repo.status()?.untracked.is_empty())
    }

    /// Check out the remote branch `remote_ref` (`refs/remotes/...`) as a
    /// new local branch `local` that tracks it, and switch to it.
    pub fn checkout_remote(&self, remote_ref: &str, local: &str) -> Result<(), String> {
        if !remote_ref.starts_with("refs/remotes/") {
            return Err(format!("'{}' is not a remote branch", remote_ref));
        }
        check_branch_ref(remote_ref)?;
        check_new_branch(local)?;
        let a = args([
            "switch",
            "--no-guess",
            &format!("--create={local}"),
            "--track",
            "--end-of-options",
            remote_ref,
        ]);
        self.run(&a, "switch", Index::Locks).map(|_| ())
    }

    /// Rename the local branch `from` to `to`.
    pub fn rename_branch(&self, from: &str, to: &str) -> Result<(), String> {
        check_existing_branch(from)?;
        check_new_branch(to)?;
        let a = args(["branch", "--move", "--end-of-options", from, to]);
        self.run(&a, "branch", Index::Untouched).map(|_| ())
    }

    /// Delete the local branch `name`. Without `force`, git refuses a
    /// branch whose commits are not merged.
    pub fn delete_branch(&self, name: &str, force: bool) -> Result<(), String> {
        check_existing_branch(name)?;
        let mut a = args(["branch", "--delete"]);
        if force {
            a.extend(args(["--force"]));
        }
        a.extend(args(["--end-of-options", name]));
        self.run(&a, "branch", Index::Untouched).map(|_| ())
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
