//! Running one git read with a time limit, and reading its failure.
//! Shared by the Git area and the project Summary (`git_activity`).

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::core::git_guard::unsafe_ownership_message;
use crate::core::remote_sources::run_git_limited;

/// A local read. A repository that takes longer than this is reported as
/// unavailable rather than holding a worker.
pub(crate) const GIT_READ_LIMIT: Duration = Duration::from_secs(20);

/// Outcome of a git call that may find no repository.
pub(crate) enum GitRun {
    Output(Vec<u8>),
    NotARepository,
}

/// Run `command`, already built for `dir`, with `args`. `allowed_exit` is an
/// exit code, besides 0, that still counts as success.
pub(crate) fn run_command(
    mut command: Command,
    dir: &Path,
    args: &[&str],
    what: &str,
    allowed_exit: Option<i32>,
) -> Result<GitRun, String> {
    command.args(args);
    let label = dir.display().to_string();
    let output = run_git_limited(&mut command, GIT_READ_LIMIT, what, &label)?;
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
