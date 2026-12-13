//! Running a project's check command in a worker's worktree.
//!
//! The command is one the user set on the orchestrator, never one the model
//! wrote. It runs in a shell in the worktree, with the API-key variables
//! agent sessions strip removed, in a process group of its own so a time
//! limit ends everything it started. The whole output goes to a log file;
//! the tool returns the exit code and the last lines.

use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a check may run.
pub const CHECK_LIMIT: Duration = Duration::from_secs(15 * 60);
/// Output lines a summary keeps.
const TAIL_LINES: usize = 30;
/// The most of the log a summary reads.
const TAIL_BYTES: u64 = 64 * 1024;

/// What one check run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRun {
    pub passed: bool,
    /// The exit code and the last lines of output.
    pub summary: String,
}

/// Run `command` in `folder`, writing its output to `log`, for at most
/// `limit`. Blocks. A command that runs out of time fails.
#[cfg(unix)]
pub fn run_check(command: &str, folder: &Path, log: &Path, limit: Duration) -> Result<CheckRun, String> {
    use std::os::unix::process::CommandExt;

    // The log folder is made inside the orchestrator's folder only while
    // that exists, so a check never brings back a deleted orchestrator.
    if let Some(parent) = log.parent() {
        crate::orchestrators::record::ensure_child_folder(parent)?;
        if !parent.is_dir() {
            std::fs::create_dir(parent).map_err(|e| format!("Could not create {}: {}", parent.display(), e))?;
        }
    }
    let out = File::create(log).map_err(|e| format!("Could not create {}: {}", log.display(), e))?;
    let err = out.try_clone().map_err(|e| format!("Could not open {}: {}", log.display(), e))?;
    let mut shell = Command::new("/bin/sh");
    shell.arg("-c").arg(command).current_dir(folder).stdin(Stdio::null()).stdout(out).stderr(err).process_group(0);
    for name in crate::agent_sessions::launch::REMOVED_ENV {
        shell.env_remove(name);
    }
    let mut child = shell.spawn().map_err(|e| format!("Could not run the check command: {}", e))?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("Could not wait for the check: {}", e))? {
            break Some(status);
        }
        if started.elapsed() >= limit {
            crate::agent_sessions::launch::terminate_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let tail = read_tail(log);
    Ok(match status {
        Some(status) => CheckRun {
            passed: status.success(),
            summary: format!("Exit code {}.\n{}", status.code().map_or("none".to_string(), |c| c.to_string()), tail),
        },
        None => CheckRun { passed: false, summary: format!("Stopped after {} minutes.\n{}", limit.as_secs() / 60, tail) },
    })
}

#[cfg(not(unix))]
pub fn run_check(_command: &str, _folder: &Path, _log: &Path, _limit: Duration) -> Result<CheckRun, String> {
    // TODO(orchestrators): checks need a Windows shell and job object. Agent
    // sessions run on macOS and Linux only today.
    Err("Running checks is not supported on this system yet".into())
}

/// The last lines of `log`.
fn read_tail(log: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = File::open(log) else { return String::new() };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)));
    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_check_passes_fails_or_runs_out_of_time() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("logs/check.log");
        let gone = dir.path().join("deleted/checks/check.log");
        assert!(run_check("true", dir.path(), &gone, Duration::from_secs(10)).is_err(), "no folder is made for a deleted orchestrator");
        assert!(!dir.path().join("deleted").exists());
        let ok = run_check("echo building; echo done", dir.path(), &log, Duration::from_secs(10)).unwrap();
        assert!(ok.passed);
        assert!(ok.summary.contains("Exit code 0") && ok.summary.contains("done"), "{}", ok.summary);
        let failed = run_check("echo broken >&2; exit 3", dir.path(), &log, Duration::from_secs(10)).unwrap();
        assert!(!failed.passed);
        assert!(failed.summary.contains("Exit code 3") && failed.summary.contains("broken"), "{}", failed.summary);
        let slow = run_check("sleep 30", dir.path(), &log, Duration::from_millis(500)).unwrap();
        assert!(!slow.passed);
        assert!(slow.summary.starts_with("Stopped"), "{}", slow.summary);
    }
}
