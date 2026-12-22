//! Making, applying and dropping stashes.
//!
//! Every worktree and session shares one stash list, and another one can
//! push a stash at any moment, which moves every `stash@{n}` along. So a
//! stash is always named by its commit hash. Apply passes the hash to git.
//! Drop needs a position: it is found from the hash right before the drop,
//! and the drop is checked afterwards. If the list moved in between and git
//! dropped another stash, that stash is stored again and the drop fails,
//! so nothing is lost.

use super::undo::Recorded;
use super::{args, printed_nothing, Kind, WriteRepo};
use crate::core::git_ops::operation::ConflictFile;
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
}

/// The stash hash in `git stash drop`'s report, `Dropped stash@{n} (<hash>)`:
/// the last parenthesised run of hex. The words around it may be
/// translated, so only the hash is read.
pub(crate) fn dropped_hash(stdout: &str) -> Option<String> {
    let open = stdout.rfind('(')?;
    let close = open + stdout[open..].find(')')?;
    let hash = stdout[open + 1..close].trim();
    ((hash.len() == 40 || hash.len() == 64) && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
}

/// The stashes in `after` that are not in `before`.
fn added<'a>(before: &[StashSlot], after: &'a [StashSlot]) -> Vec<&'a StashSlot> {
    after
        .iter()
        .filter(|a| !before.iter().any(|b| b.hash == a.hash))
        .collect()
}

/// Conflicting files a message names before it only counts the rest.
const NAMED_CONFLICTS: usize = 10;

/// What to tell the user when applying a stash left conflicts in `files`.
fn conflict_message(files: &[ConflictFile]) -> String {
    let mut lines: Vec<String> = files.iter().take(NAMED_CONFLICTS).map(|f| f.path.clone()).collect();
    if files.len() > NAMED_CONFLICTS {
        lines.push(format!("and {} more", files.len() - NAMED_CONFLICTS));
    }
    format!(
        "The stash was applied with conflicts in:\n{}\n\nResolve them in the Changes tab. The stash is still in the Stashes tab.",
        lines.join("\n")
    )
}

impl WriteRepo<'_> {
    /// Stash the working tree's changes, with `message` when given, and
    /// untracked files when `include_untracked`. Returns the new stash's
    /// hash, found by comparing the list before and after, so a stash
    /// another session pushed at the same time is never taken for it.
    /// Fails when there was nothing to stash.
    pub fn stash_push(
        &self,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<String, String> {
        let message = match message {
            Some(m) => check_stash_message(m)?,
            None => None,
        };
        let before = self.repo.stash_slots()?;
        let mut a = args(["stash", "push"]);
        if include_untracked {
            a.extend(args(["--include-untracked"]));
        }
        if let Some(message) = &message {
            a.extend(args([format!("--message={message}")]));
        }
        self.run(&a, "stash", Kind::Tree)?;
        let after = self.repo.stash_slots()?;
        let new = added(&before, &after);
        match new.as_slice() {
            [] => Err("There are no changes to stash.".into()),
            [one] => Ok(one.hash.clone()),
            many => {
                // Another session stashed at the same moment. Ours is the
                // one with our message, if exactly one has it.
                let ours: Vec<&&StashSlot> = match &message {
                    Some(m) => many
                        .iter()
                        .filter(|s| s.subject.ends_with(&format!(": {m}")))
                        .collect(),
                    None => Vec::new(),
                };
                match ours.as_slice() {
                    [one] => Ok(one.hash.clone()),
                    _ => Err("Another stash was made at the same moment, so Automatic cannot tell which is yours. Your changes are in one of the newest stashes in the Stashes tab.".into()),
                }
            }
        }
    }

    /// Apply the stash with commit `hash` to the working tree and keep it.
    ///
    /// `--quiet` leaves out the status git prints at the end, which would
    /// run git inside a submodule the stash brings back before the trust
    /// scan could see it (as for [`Self::switch_branch`]). It also leaves
    /// out git's report of conflicts, so this names the files instead.
    pub fn stash_apply(&self, hash: &str) -> Result<(), String> {
        let slot = self.repo.find_stash(hash)?;
        let (before, _) = self.repo.conflict_files()?;
        let a = args(["stash", "apply", "--quiet", "--end-of-options", &slot.hash]);
        let Err(error) = self.run(&a, "stash apply", Kind::Tree) else {
            return Ok(());
        };
        if !before.is_empty() {
            return Err(error);
        }
        match self.repo.conflict_files() {
            Ok((files, _)) if !files.is_empty() => {
                let conflicts = conflict_message(&files);
                // git may also say what else went wrong, such as an untracked
                // file it left in the stash because one is in its place.
                if error == printed_nothing("stash apply") {
                    Err(conflicts)
                } else {
                    Err(format!("{conflicts}\n\n{error}"))
                }
            }
            // The first error says more than a failure to list conflicts.
            _ => Err(error),
        }
    }

    /// Apply the stash with commit `hash`, then drop it. When the apply
    /// fails, as on a conflict, the stash is kept.
    pub fn stash_pop(&self, hash: &str) -> Result<(), String> {
        self.stash_apply(hash)?;
        // Not recorded for Undo: the stash's changes are in the tree now.
        self.drop_slot(&self.repo.find_stash(hash)?)
    }

    /// Drop the stash with commit `hash`. Undo can store it again by hash.
    pub fn stash_drop(&self, hash: &str) -> Result<(), String> {
        let slot = self.repo.find_stash(hash)?;
        self.drop_slot(&slot)?;
        let summary = format!("Drop stash \"{}\"", slot.subject);
        self.record(Recorded::StashDropped { hash: slot.hash, message: slot.subject }, summary);
        Ok(())
    }

    /// Drop the stash at `slot`'s position, then check that git dropped
    /// `slot`'s stash. If another stash was pushed since `slot` was read,
    /// git dropped that one instead: it is stored again, from the hash git
    /// reports, and the drop fails, so no stash is lost.
    pub(crate) fn drop_slot(&self, slot: &StashSlot) -> Result<(), String> {
        let before = self.repo.stash_slots()?;
        let a = args([
            "stash",
            "drop",
            "--end-of-options",
            &format!("stash@{{{}}}", slot.index),
        ]);
        let out = self.run(&a, "stash drop", Kind::Tree)?;
        let lost: Vec<String> = match dropped_hash(&out.stdout) {
            Some(dropped) if dropped == slot.hash => return Ok(()),
            Some(dropped) => vec![dropped],
            None => {
                // No report to read: compare the lists instead.
                let after = self.repo.stash_slots()?;
                if !after.iter().any(|s| s.hash == slot.hash) {
                    return Ok(());
                }
                added(&after, &before)
                    .into_iter()
                    .map(|s| s.hash.clone())
                    .collect()
            }
        };
        for hash in lost {
            let subject = self.repo.output(
                &[
                    "log",
                    "-1",
                    "--no-show-signature",
                    "--format=%s",
                    "--end-of-options",
                    &hash,
                    "--",
                ],
                "log",
            )?;
            let subject = String::from_utf8_lossy(&subject).trim().to_string();
            // `stash store` reads `--end-of-options` as its commit. The hash
            // came from git and is hex, so it is no option.
            let restore = args(["stash", "store", &format!("--message={subject}"), &hash]);
            self.run(&restore, "stash store", Kind::Tree)?;
        }
        Err("The stash list changed while Automatic was dropping the stash, so it dropped nothing. Try again.".into())
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn the_dropped_hash_is_read_whatever_the_words() {
        let h = "a".repeat(40);
        assert_eq!(
            dropped_hash(&format!("Dropped stash@{{0}} ({h})\n")),
            Some(h.clone())
        );
        assert_eq!(
            dropped_hash(&format!("Verworfen refs/stash@{{1}} ({h})")),
            Some(h)
        );
        assert_eq!(dropped_hash("Dropped stash@{0} (not a hash)"), None);
        assert_eq!(dropped_hash(""), None);
    }
}
