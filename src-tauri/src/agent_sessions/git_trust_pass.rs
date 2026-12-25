//! The one-time pass that gives folders trusted before reviews covered git
//! their git trust.
//!
//! It runs once per trust list, at an app launch, off the UI thread. After
//! it, git trust comes only from a review the user accepts. A folder it
//! declines shows the usual notice once and is never tried again.
//!
//! A folder is adopted only when it has no git record, is its repository's
//! main checkout, can be scanned, and its repository shows no pull request
//! worktree: that worktree's agent could have written hooks or settings to
//! the git folder both share.
//!
//! The list of folders is fixed before anything newer is trusted
//! ([`GitPass`]), and saved, so a pass that git's absence puts off still
//! covers only those.
//!
//! [`GitPass`]: super::trust::GitPass

use std::path::Path;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::session_git::is_main_checkout;
use super::trust::TrustStore;
use crate::core::git_guard::{check_git_writes, git_install};
use crate::core::git_ops::GitRepo;

/// How long after the pass started git trust checks wait for it. Each git command has a
/// limit of its own, but many folders on a dead disk could add up. After
/// this the check shows the usual notice.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// Says whether the pass is running, so git trust checks can wait for it.
struct Gate {
    /// When the running pass started.
    running: Mutex<Option<Instant>>,
    ended: Condvar,
}

/// Marks the pass running until dropped, a panic included.
struct Running(&'static Gate);

static GATE: Gate = Gate::new();

impl Gate {
    const fn new() -> Self {
        Self { running: Mutex::new(None), ended: Condvar::new() }
    }

    fn start(&'static self) -> Running {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        Running(self)
    }

    /// Wait until the pass ends, or until `longest` after it started, so
    /// checks made later do not each wait again. Returns at once when none
    /// runs.
    fn wait(&self, longest: Duration) {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(left) = running.and_then(|started| longest.checked_sub(started.elapsed())) else {
            return;
        };
        let waited = self.ended.wait_timeout_while(running, left, |running| running.is_some());
        if waited.unwrap_or_else(PoisonError::into_inner).1.timed_out() {
            eprintln!("[automatic] git trust: a check did not wait any longer for the pass over older folders");
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *self.0.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.0.ended.notify_all();
    }
}

/// Start the pass over the app's trust list on a thread of its own. Checks
/// that ask from now on wait for it. Never fails: problems are logged.
pub fn start() {
    let running = GATE.start();
    let spawned = std::thread::Builder::new().name("git-trust-pass".into()).spawn(move || {
        let _running = running;
        if let Err(e) = TrustStore::default_location().and_then(|store| run(&store, usable_git())) {
            eprintln!("[automatic] git trust: the pass over older folders stopped, and runs again at the next launch: {}", e);
        }
    });
    if let Err(e) = spawned {
        eprintln!("[automatic] git trust: could not start the pass over older folders: {}", e);
    }
}

/// Wait for a running pass before a git trust check. Blocks. Never call it
/// with the trust list's lock held: the pass needs that lock.
pub(super) fn wait() {
    GATE.wait(LONGEST_WAIT);
}

/// Refuses when git is missing or too old for git actions.
fn usable_git() -> Result<(), String> {
    let git = git_install().ok_or_else(|| "git is not installed".to_string())?;
    check_git_writes(git.version, "use git actions")
}

/// The pass over `store`. Does nothing when it is done already. When `git`
/// says git cannot be used, only the list of folders is fixed, for a later
/// launch. Runs no git with the list's lock held.
fn run(store: &TrustStore, git: Result<(), String>) -> Result<(), String> {
    let Some(folders) = store.begin_git_pass()? else {
        return Ok(());
    };
    if !folders.is_empty() {
        git?;
    }
    for (folder, trusted_at) in folders {
        let fingerprint = adoptable_fingerprint(Path::new(&folder)).unwrap_or_else(|e| {
            eprintln!("[automatic] git trust: {} keeps asking, because it could not be checked: {}", folder, e);
            None
        });
        store.settle_git_pass(&folder, &trusted_at, fingerprint.as_deref())?;
    }
    store.finish_git_pass()
}

/// The git fingerprint `folder` may be trusted with unasked, or `None` when
/// the user must review it. Runs git.
fn adoptable_fingerprint(folder: &Path) -> Result<Option<String>, String> {
    // An agent worked there, and may have put a repository of its own in
    // place of the worktree's, which then looks like a main checkout.
    if is_worktree_place(folder) {
        return Ok(None);
    }
    // The path the user trusted may lead elsewhere now.
    let canonical = std::fs::canonicalize(folder).map_err(|e| format!("could not find it: {}", e))?;
    if canonical != folder {
        return Ok(None);
    }
    // A folder inside a checkout is not one, though git finds the repository.
    if folder.join(".git").symlink_metadata().is_err() {
        return Ok(None);
    }
    let Some(repo) = GitRepo::open(folder)? else {
        return Ok(None);
    };
    if !is_main_checkout(&repo)? {
        return Ok(None);
    }
    let scan = repo.trust_scan()?;
    // After the scan, so whatever a pull request's worktree wrote before it
    // is met by a look at the worktree itself.
    if scan.untrustable.is_some() || has_pull_request_activity(&repo)? {
        return Ok(None);
    }
    Ok(Some(scan.fingerprint))
}

/// Whether `folder`'s path is one agent worktrees are made at: under
/// `.automatic/worktrees` or `.claude/worktrees`, or with the folder name of
/// a pull request's.
fn is_worktree_place(folder: &Path) -> bool {
    let parts: Vec<_> = folder.components().map(|part| part.as_os_str()).collect();
    let is = |part: &std::ffi::OsStr, name: &str| part.eq_ignore_ascii_case(name);
    parts.windows(2).any(|pair| (is(pair[0], ".automatic") || is(pair[0], ".claude")) && is(pair[1], "worktrees"))
        || crate::sync::has_pull_request_folder_name(folder)
}

/// Whether `repo` has a branch, a worktree or refs Automatic makes for a
/// pull request's review or fix.
fn has_pull_request_activity(repo: &GitRepo) -> Result<bool, String> {
    let places = ["refs/heads/review", "refs/heads/fix", "refs/automatic/review", "refs/automatic/fix"];
    let mut args = vec!["for-each-ref", "--format=%(refname)"];
    args.extend(places);
    let refs = repo.output(&args, "for-each-ref")?;
    if String::from_utf8_lossy(&refs).lines().any(is_pull_request_ref) {
        return Ok(true);
    }
    let common = repo.write_paths()?.common_dir;
    let records = common.join("worktrees");
    let unreadable = |path: &Path, e: std::io::Error| format!("could not read {}: {}", path.display(), e);
    let mut heads = vec![common.join("HEAD")];
    match std::fs::read_dir(&records) {
        Ok(found) => {
            for record in found {
                let record = record.map_err(|e| unreadable(&records, e))?.path();
                // Such as a `.DS_Store`. Every worktree's record is a folder.
                if record.is_file() {
                    continue;
                }
                let git_file = record.join("gitdir");
                let git_file = std::fs::read_to_string(&git_file).map_err(|e| unreadable(&git_file, e))?;
                if Path::new(git_file.trim()).parent().is_some_and(crate::sync::has_pull_request_folder_name) {
                    return Ok(true);
                }
                heads.push(record.join("HEAD"));
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(unreadable(&records, e)),
    }
    for head in heads {
        let text = std::fs::read_to_string(&head).map_err(|e| unreadable(&head, e))?;
        if text.trim().strip_prefix("ref: ").is_some_and(is_pull_request_ref) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the full ref name `name` is a pull request's: its branch, or a
/// ref kept under `refs/automatic/<purpose>/pr-<number>`.
fn is_pull_request_ref(name: &str) -> bool {
    if let Some(branch) = name.strip_prefix("refs/heads/") {
        return crate::sync::is_pull_request_branch(branch);
    }
    let Some(kept) = name.strip_prefix("refs/automatic/") else {
        return false;
    };
    let parts: Vec<&str> = kept.splitn(3, '/').collect();
    matches!(parts.as_slice(), [purpose, number, ..] if crate::sync::is_pull_request_branch(&format!("{purpose}/{number}")))
}

#[cfg(test)]
#[path = "git_trust_pass_tests.rs"]
pub(crate) mod tests;
