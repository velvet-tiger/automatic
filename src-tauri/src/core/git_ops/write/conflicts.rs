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
use crate::core::git_ops::operation::{ConflictFile, OperationState};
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
    /// The state of `expected`, which must be the operation in progress
    /// now and one Automatic can drive: its
    /// [`OperationState::unsupported`] is `None`. That covers a config
    /// that includes another file, a `git am`, a rebase of the old kind,
    /// and a sequence that would run more than plain picks.
    fn check_operation(&self, expected: Operation) -> Result<OperationState, String> {
        let state = self.repo.operation_state()?.ok_or_else(|| {
            format!(
                "No {} is in progress any more. It finished or was stopped elsewhere.",
                operation_word(expected)
            )
        })?;
        if state.operation != expected {
            return Err(format!(
                "A {} is in progress now, not the {} you saw. Look again before you go on.",
                operation_word(state.operation),
                operation_word(expected)
            ));
        }
        if let Some(reason) = &state.unsupported {
            return Err(reason.clone());
        }
        Ok(state)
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
        self.run(&a, verb, Kind::Tree)?;
        self.forget_start();
        Ok(())
    }

    /// Continue `operation` once no file is left in conflict: make its
    /// commit with the message git prepared, and for a rebase go on to the
    /// next commit, which may stop on new conflicts.
    pub fn continue_operation(&self, operation: Operation) -> Result<IntegrateOutcome, String> {
        let state = self.check_operation(operation)?;
        let files = &state.conflicts;
        if !files.is_empty() {
            return Err(format!(
                "{} still in conflict. Resolve {} first.",
                if files.len() == 1 { "1 file is".to_string() } else { format!("{} files are", files.len()) },
                if files.len() == 1 { "it" } else { "them" }
            ));
        }
        if state.empty {
            return Err(format!(
                "The {} has nothing left to commit: its change is already here. Skip this commit or abort the {}.",
                operation_word(operation),
                operation_word(operation)
            ));
        }
        self.step_on(operation, state.branch.clone(), "--continue")
    }

    /// Skip the commit a cherry-pick or revert stopped on with nothing to
    /// commit, and go on to the next one in its sequence, if any.
    pub fn skip_operation(&self, operation: Operation) -> Result<IntegrateOutcome, String> {
        if !matches!(operation, Operation::CherryPick | Operation::Revert) {
            return Err(format!("Automatic skips only in a cherry-pick or revert, not a {}.", operation_word(operation)));
        }
        let state = self.check_operation(operation)?;
        if !state.empty {
            return Err("This commit still has changes to commit, so Automatic does not skip it. Continue or abort instead.".into());
        }
        self.step_on(operation, state.branch.clone(), "--skip")
    }

    /// Run `<operation> <flag>` (`--continue` or `--skip`) and report
    /// where it ended: finished, recorded for Undo, or stopped again on
    /// conflicts.
    fn step_on(&self, operation: Operation, branch: Option<String>, flag: &str) -> Result<IntegrateOutcome, String> {
        // Where the branch was before the operation, for Undo: only from
        // the app's own record of starting it, never from the repository's
        // state files.
        let started = self.started_here(operation, branch.as_deref());
        let verb = verb(operation);
        let a = args([verb, flag]);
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
        self.forget_start();
        let Some(branch) = branch else {
            // Detached HEAD: no branch moved, and nothing Undo can use.
            return Ok(IntegrateOutcome::Detached { operation });
        };
        match started {
            Some(before) => {
                let outcome = self.finished(operation, &branch, before)?;
                let summary = format!("Finish the {} on {branch}", operation_word(operation));
                Ok(self.recorded(outcome, summary))
            }
            None => {
                let mut outcome = self.finished(operation, &branch, String::new())?;
                if let IntegrateOutcome::Done { not_undoable, before, after, .. } = &mut outcome {
                    before.clone_from(after);
                    *not_undoable = Some(format!(
                        "The {} was started outside the Git area, so Undo cannot reverse it.",
                        operation_word(operation)
                    ));
                }
                Ok(outcome)
            }
        }
    }

    /// Where `branch` was before `operation`, when the Git area started
    /// that operation itself and its log still says so
    /// ([`super::undo::PendingStart`]). `None` for one started elsewhere.
    fn started_here(&self, operation: Operation, branch: Option<&str>) -> Option<String> {
        let pending = self.undo.as_ref()?.pending().ok()??;
        let key = self.start_key(operation)?;
        (pending.operation == operation && Some(pending.branch.as_str()) == branch && pending.key == key).then_some(pending.before)
    }

    /// Clear the pending start once its operation finished or stopped.
    fn forget_start(&self) {
        if let Some(log) = &self.undo {
            if let Err(e) = log.set_pending(None) {
                eprintln!("[automatic] git: could not clear the operation's start for Undo: {}", e);
            }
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
