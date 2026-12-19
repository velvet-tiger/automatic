//! Making, applying and dropping stashes.
//!
//! Every worktree and session shares one stash list, and another one can
//! push a stash at any moment, which moves every `stash@{n}` along. So a
//! stash is always named by its commit hash. Apply passes the hash to git.
//! Drop needs a position: it is found from the hash right before the drop,
//! and the drop is checked afterwards. If the list moved in between and git
//! dropped another stash, that stash is stored again and the drop fails,
//! so nothing is lost.

use super::{args, Index, WriteRepo};
use crate::core::git_ops::stash::parse_stashes;
use crate::core::git_ops::validate::{check_hash, check_stash_message};
use crate::core::git_ops::GitRepo;

/// A stash as the reflog lists it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StashSlot {
    /// Its position, as in `stash@{n}`.
    pub(crate) index: usize,
    pub(crate) hash: String,
    /// The reflog subject, kept to store the stash again if needed.
    pub(crate) subject: String,
}

impl GitRepo {
    /// Every stash with its current position, newest first.
    pub(crate) fn stash_slots(&self) -> Result<Vec<StashSlot>, String> {
        let exists = self.output(
            &["for-each-ref", "--format=%(objectname)", "refs/stash"],
            "for-each-ref",
        )?;
        if exists.is_empty() {
            return Ok(Vec::new());
        }
        let out = self.output(
            &[
                "log",
                "-g",
                "-z",
                "--no-color",
                "--no-show-signature",
                "--format=%H%x00%P%x00%cI%x00%gs",
                "refs/stash",
                "--",
            ],
            "log",
        )?;
        Ok(parse_stashes(&out)
            .into_iter()
            .enumerate()
            .map(|(index, s)| StashSlot {
                index,
                hash: s.hash,
                subject: s.subject,
            })
            .collect())
    }

    /// The stash with commit `hash` as the list stands now. Fails when it
    /// is gone, as when another session dropped it.
    pub(crate) fn find_stash(&self, hash: &str) -> Result<StashSlot, String> {
        let hash = check_hash(hash)?;
        self.stash_slots()?
            .into_iter()
            .find(|s| s.hash == hash)
            .ok_or_else(|| {
                format!(
                    "The stash {} is no longer in the stash list.",
                    &hash[..hash.len().min(10)]
                )
            })
    }

    /// The newest stash's hash, if any.
    fn top_stash(&self) -> Result<Option<String>, String> {
        let out = self.output(
            &["for-each-ref", "--format=%(objectname)", "refs/stash"],
            "for-each-ref",
        )?;
        let hash = String::from_utf8_lossy(&out).trim().to_string();
        Ok((!hash.is_empty()).then_some(hash))
    }
}

impl WriteRepo<'_> {
    /// Stash the working tree's changes, with `message` when given, and
    /// untracked files when `include_untracked`. Returns the new stash's
    /// hash. Fails when there was nothing to stash.
    pub fn stash_push(
        &self,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<String, String> {
        let message = match message {
            Some(m) => check_stash_message(m)?,
            None => None,
        };
        let before = self.repo.top_stash()?;
        let mut a = args(["stash", "push"]);
        if include_untracked {
            a.extend(args(["--include-untracked"]));
        }
        if let Some(message) = &message {
            a.extend(args([format!("--message={message}")]));
        }
        self.run(&a, "stash", Index::Locks)?;
        match self.repo.top_stash()? {
            Some(after) if Some(&after) != before.as_ref() => Ok(after),
            _ => Err("There are no changes to stash.".into()),
        }
    }

    /// Apply the stash with commit `hash` to the working tree and keep it.
    pub fn stash_apply(&self, hash: &str) -> Result<(), String> {
        let slot = self.repo.find_stash(hash)?;
        let a = args(["stash", "apply", "--end-of-options", &slot.hash]);
        self.run(&a, "stash apply", Index::Locks).map(|_| ())
    }

    /// Apply the stash with commit `hash`, then drop it. When the apply
    /// fails, as on a conflict, the stash is kept.
    pub fn stash_pop(&self, hash: &str) -> Result<(), String> {
        self.stash_apply(hash)?;
        self.stash_drop(hash)
    }

    /// Drop the stash with commit `hash`.
    pub fn stash_drop(&self, hash: &str) -> Result<(), String> {
        let slot = self.repo.find_stash(hash)?;
        let before = self.repo.stash_slots()?;
        let a = args([
            "stash",
            "drop",
            "--quiet",
            "--end-of-options",
            &format!("stash@{{{}}}", slot.index),
        ]);
        self.run(&a, "stash drop", Index::Untouched)?;
        let after = self.repo.stash_slots()?;
        if !after.iter().any(|s| s.hash == slot.hash) {
            return Ok(());
        }
        // The list moved between the lookup and the drop, so git dropped
        // another stash. Store each one that went missing again.
        let missing: Vec<&StashSlot> = before
            .iter()
            .filter(|b| b.hash != slot.hash && !after.iter().any(|a| a.hash == b.hash))
            .collect();
        for lost in missing {
            // `stash store` reads `--end-of-options` as its commit. The hash
            // came from git's own list and is hex, so it is no option.
            let restore = args([
                "stash",
                "store",
                &format!("--message={}", lost.subject),
                &lost.hash,
            ]);
            self.run(&restore, "stash store", Index::Untouched)?;
        }
        Err("The stash list changed while Automatic was dropping the stash, so it dropped nothing. Try again.".into())
    }
}
