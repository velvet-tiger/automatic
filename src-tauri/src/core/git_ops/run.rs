//! Running one git read with a time limit, and reading its failure.
//! Shared by the Git area and the project Summary (`git_activity`).

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::core::git_guard::unsafe_ownership_message;
use crate::core::remote_sources::{run_git_capped, CappedOutput};

/// A local read. A repository that takes longer than this is reported as
/// unavailable rather than holding a worker.
pub(crate) const GIT_READ_LIMIT: Duration = Duration::from_secs(20);
/// Bytes one read may print. A repository can make git print without end
/// (a huge commit message, a file of one long line), so a read past this is
/// stopped rather than filling memory.
pub(crate) const MAX_READ_BYTES: usize = 32 * 1024 * 1024;

/// Outcome of a git call that may find no repository.
pub(crate) enum GitRun {
    Output(Vec<u8>),
    NotARepository,
    /// git printed more than the read's byte cap and was stopped.
    TooLarge,
}

/// Run `command`, already built for `dir`, with `args`, capped at
/// [`MAX_READ_BYTES`]. `allowed_exit` is an exit code, besides 0, that still
/// counts as success.
pub(crate) fn run_command(
    command: Command,
    dir: &Path,
    args: &[&str],
    what: &str,
    allowed_exit: Option<i32>,
) -> Result<GitRun, String> {
    run_command_capped(command, dir, args, what, allowed_exit, MAX_READ_BYTES)
}

/// [`run_command`] with `max_stdout`, the most bytes git may print.
pub(crate) fn run_command_capped(
    mut command: Command,
    dir: &Path,
    args: &[&str],
    what: &str,
    allowed_exit: Option<i32>,
    max_stdout: usize,
) -> Result<GitRun, String> {
    command.args(args);
    let label = dir.display().to_string();
    let output = match run_git_capped(&mut command, GIT_READ_LIMIT, max_stdout, what, &label)? {
        CappedOutput::Output(output) => output,
        CappedOutput::TooLarge => return Ok(GitRun::TooLarge),
    };
    if output.status.success() || (allowed_exit.is_some() && output.status.code() == allowed_exit) {
        return Ok(GitRun::Output(output.stdout));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if is_not_a_repository(&stderr) {
        return Ok(GitRun::NotARepository);
    }
    if let Some(message) = unsafe_ownership_message(&stderr, dir) {
        return Err(message);
    }
    Err(format!(
        "git {} failed in {}: {}",
        what,
        label,
        stderr.trim()
    ))
}

/// The error for a read that printed more than its cap.
pub(crate) fn too_large_message(what: &str, dir: &Path) -> String {
    format!(
        "git {} in {} printed too much to show, so Automatic stopped it",
        what,
        dir.display()
    )
}

/// Whether git's error text says there is no repository. Older git wrote
/// "Not a git repository".
pub(crate) fn is_not_a_repository(stderr: &str) -> bool {
    stderr.to_ascii_lowercase().contains("not a git repository")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_repository_is_found_in_either_case() {
        assert!(is_not_a_repository(
            "fatal: not a git repository (or any of the parent directories): .git"
        ));
        assert!(is_not_a_repository(
            "fatal: Not a git repository: '/x/.git'"
        ));
        assert!(!is_not_a_repository("fatal: bad config line 1"));
    }
}
