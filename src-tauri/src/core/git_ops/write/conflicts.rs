//! Resolving a merge, rebase, cherry-pick or revert that stopped on
//! conflicts, whoever started it: keep one side of a file, mark a file
//! resolved, abort, or continue once nothing is left in conflict.
//!
//! Every action names the operation the user saw. When another one is in
//! progress now, or none, it is refused, so a stale button never aborts or
//! continues something else. All are [`Kind::Tree`] writes, with every
//! hook off. Continue never opens an editor: the commit takes the message
//! git prepared ([`WriteRepo::run_continue`]).

use std::io::Read;

use serde::{Deserialize, Serialize};

use super::integrate::{operation_word, IntegrateOutcome};
use super::{args, Kind, WriteRepo};
use crate::core::git_ops::operation::{read_state_hash, ConflictFile};
use crate::core::git_ops::status::Operation;
use crate::core::git_ops::validate::{check_repo_path, literal_pathspec};

/// The most bytes of a file read to look for conflict markers. A larger
/// file counts as one that may still hold them.
const MAX_MARKER_SCAN: u64 = 8 * 1024 * 1024;

/// Which version of a conflicted file to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    /// `--ours`: the branch HEAD was on. In a rebase, the branch being
    /// rebased onto.
    Ours,
    /// `--theirs`: what comes in. In a rebase, the commit being replayed.
    Theirs,
}

impl Side {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "ours" => Ok(Self::Ours),
            "theirs" => Ok(Self::Theirs),
            other => Err(format!("'{other}' is not ours or theirs")),
        }
    }
}

/// Parse an operation name from the window.
pub fn parse_operation(value: &str) -> Result<Operation, String> {
    match value {
        "merge" => Ok(Operation::Merge),
        "rebase" => Ok(Operation::Rebase),
        "cherryPick" => Ok(Operation::CherryPick),
        "revert" => Ok(Operation::Revert),
        other => Err(format!("'{other}' is not a merge, rebase, cherry-pick or revert")),
    }
}

/// What marking a file resolved did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum MarkOutcome {
    Resolved,
    /// The file still holds conflict markers, or is too large to check,
    /// so nothing was done. Mark it again with `confirmed` to go ahead.
    HasMarkers { lines: usize },
}

/// Lines of `text` that are conflict markers git writes: `<<<<<<< `,
/// `=======` alone, `>>>>>>> ` and the `|||||||` of the diff3 style.
pub(crate) fn marker_lines(text: &[u8]) -> usize {
    text.split(|b| *b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| {
            line.starts_with(b"<<<<<<< ")
                || line.starts_with(b">>>>>>> ")
                || line.starts_with(b"||||||| ")
                || *line == b"======="
                || *line == b"<<<<<<<"
                || *line == b">>>>>>>"
        })
        .count()
}

impl WriteRepo<'_> {
    /// Fail unless `expected` is the operation in progress now, and the
    /// repository's config includes no other file
    /// ([`GitRepo::config_includes_refusal`](crate::core::git_ops::GitRepo::config_includes_refusal)).
    fn check_operation(&self, expected: Operation) -> Result<(), String> {
        if let Some(reason) = self.repo.config_includes_refusal()? {
            return Err(reason);
        }
        match self.repo.status()?.operation {
            Some(now) if now == expected => Ok(()),
            Some(now) => Err(format!(
                "A {} is in progress now, not the {} you saw. Look again before you go on.",
                operation_word(now),
                operation_word(expected)
            )),
            None => Err(format!(
                "No {} is in progress any more. It finished or was stopped elsewhere.",
                operation_word(expected)
            )),
        }
    }

    /// The conflict entry for `path`, which must still be in conflict.
    fn conflict(&self, path: &str) -> Result<ConflictFile, String> {
        check_repo_path(path)?;
        let (files, _) = self.repo.conflict_files()?;
        files
            .into_iter()
            .find(|f| f.path == path)
            .ok_or_else(|| format!("{path} is no longer in conflict."))
    }

    /// Keep `side`'s version of the conflicted file `path` and mark it
    /// resolved. When that side deleted the file, it is deleted here too.
    pub fn keep_side(&self, operation: Operation, path: &str, side: Side) -> Result<(), String> {
        self.check_operation(operation)?;
        let file = self.conflict(path)?;
        let spec = literal_pathspec(path);
        let has = match side {
            Side::Ours => file.ours,
            Side::Theirs => file.theirs,
        };
        if !has {
            let a = args(["rm", "--quiet", "--", &spec]);
            return self.run(&a, "rm", Kind::Tree).map(|_| ());
        }
        let flag = match side {
            Side::Ours => "--ours",
            Side::Theirs => "--theirs",
        };
        let a = args(["checkout", flag, "--", &spec]);
        self.run(&a, "checkout", Kind::Tree)?;
        let a = args(["add", "--", &spec]);
        self.run(&a, "add", Kind::Tree).map(|_| ())
    }

    /// Mark the conflicted file `path` resolved as it is in the working
    /// tree. While the file still holds conflict markers, or is too large
    /// to check, nothing is done and [`MarkOutcome::HasMarkers`] says so,
    /// unless `confirmed`. A deleted file is marked deleted.
    pub fn mark_resolved(&self, operation: Operation, path: &str, confirmed: bool) -> Result<MarkOutcome, String> {
        self.check_operation(operation)?;
        self.conflict(path)?;
        if !confirmed {
            let lines = self.markers_in(path)?;
            if lines > 0 {
                return Ok(MarkOutcome::HasMarkers { lines });
            }
        }
        let a = args(["add", "--all", "--", &literal_pathspec(path)]);
        self.run(&a, "add", Kind::Tree)?;
        Ok(MarkOutcome::Resolved)
    }

    /// Conflict-marker lines in the working tree file `path`. 0 for a file
    /// that is gone or is a link, which git stores as its target. A file
    /// past [`MAX_MARKER_SCAN`] counts as 1, so the user is asked.
    fn markers_in(&self, path: &str) -> Result<usize, String> {
        let top = std::fs::canonicalize(self.top())
            .map_err(|e| format!("Could not find {}: {}", self.top().display(), e))?;
        let full = super::clean::contained_entry(&top, path, false)
            .map_err(|why| format!("Automatic did not read {path}: {why}"))?;
        let meta = match std::fs::symlink_metadata(&full) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(format!("Could not read {}: {}", full.display(), e)),
        };
        if !meta.is_file() {
            return Ok(0);
        }
        let file = std::fs::File::open(&full).map_err(|e| format!("Could not read {}: {}", full.display(), e))?;
        let mut bytes = Vec::new();
        file.take(MAX_MARKER_SCAN + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Could not read {}: {}", full.display(), e))?;
        if bytes.len() as u64 > MAX_MARKER_SCAN {
            return Ok(1);
        }
        Ok(marker_lines(&bytes))
    }

    /// Stop `operation` and put the branch and the working tree back as
    /// they were before it started.
    pub fn abort_operation(&self, operation: Operation) -> Result<(), String> {
        self.check_operation(operation)?;
        let verb = verb(operation);
        let a = args([verb, "--abort"]);
        self.run(&a, verb, Kind::Tree).map(|_| ())
    }

    /// Continue `operation` once no file is left in conflict: make its
    /// commit with the message git prepared, and for a rebase go on to the
    /// next commit, which may stop on new conflicts.
    pub fn continue_operation(&self, operation: Operation) -> Result<IntegrateOutcome, String> {
        self.check_operation(operation)?;
        let (files, _) = self.repo.conflict_files()?;
        if !files.is_empty() {
            return Err(format!(
                "{} still in conflict. Resolve {} first.",
                if files.len() == 1 { "1 file is".to_string() } else { format!("{} files are", files.len()) },
                if files.len() == 1 { "it" } else { "them" }
            ));
        }
        let paths = self.repo.repo_paths()?;
        let state = self.repo.operation_state()?;
        let branch = state.as_ref().and_then(|s| s.branch.clone());
        if let Some(reason) = state.as_ref().and_then(|s| s.unsupported.clone()) {
            return Err(reason);
        }
        // Where the branch was before the operation, for Undo.
        let before = match operation {
            Operation::Rebase => paths
                .path("rebase-merge")
                .and_then(|dir| read_state_hash(&dir.join("orig-head"))),
            _ => self.repo.resolve("HEAD")?,
        };
        let verb = verb(operation);
        let a = args([verb, "--continue"]);
        if let Err(e) = self.run_continue(&a, verb) {
            return match self.repo.status()?.operation {
                Some(now) if now == operation => {
                    let (files, _) = self.repo.conflict_files()?;
                    if files.is_empty() {
                        Err(e)
                    } else {
                        Ok(IntegrateOutcome::Stopped {
                            operation,
                            conflicts: files.into_iter().map(|f| f.path).collect(),
                        })
                    }
                }
                _ => Err(e),
            };
        }
        match (branch, before) {
            (Some(branch), Some(before)) => self.finished(operation, &branch, before),
            // Detached HEAD: no branch moved, and nothing Undo can use.
            _ => Ok(IntegrateOutcome::Detached { operation }),
        }
    }
}

/// The git command for `operation`.
fn verb(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "merge",
        Operation::Rebase => "rebase",
        Operation::CherryPick => "cherry-pick",
        Operation::Revert => "revert",
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn conflict_markers_are_counted_only_at_line_starts() {
        let text = b"a\n<<<<<<< HEAD\nmine\n=======\ntheirs\n>>>>>>> feature\nb ======= not one\r\n||||||| base\n";
        assert_eq!(marker_lines(text), 4);
        assert_eq!(marker_lines(b"<<<<<<< x\r\n=======\r\n>>>>>>> y\r\n"), 3);
        assert_eq!(marker_lines(b"plain\n== heading ==\n"), 0);
    }
}
