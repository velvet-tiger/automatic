//! Git actions the user starts in the Git area: stage, unstage, discard,
//! commit, branches, stashes and tags, which stay local, and fetch, pull,
//! push and remote changes ([`network`], [`remotes`]).
//!
//! A write runs only in a folder the user trusted for git actions, and only
//! while the repository still matches the fingerprint they saw
//! ([`super::fingerprint`]). [`GitRepo::for_writes`] checks that on every
//! call, so the GUI's own state never decides it. In a trusted folder git
//! runs as it would in the user's terminal, with their config, hooks and
//! signing on, through [`git_guard::trusted_write_command`]. Reads stay on
//! the read builder.
//!
//! Every value from a caller is checked in [`super::validate`] and passed
//! after `--end-of-options` or `--`. Messages go to git in a file, never as
//! an argument. A write that finds another git command's `index.lock`
//! fails with a clear message and is not retried. A write can be cancelled,
//! which stops git and every process it started, hooks included.
//!
//! Local writes run with every transport refused, so they never reach the
//! network, not even a partial clone's lazy fetch. Only the network actions
//! run through [`WriteRepo::run_network`], which allows the plain
//! transports, never asks for a password and reports git's progress.
//!
//! Each action is a query (a read) and an apply (a write), kept apart.

pub mod branches;
pub mod changes;
pub mod clean;
pub mod conflicts;
pub mod ignore;
pub mod integrate;
pub mod network;
pub mod progress;
pub mod remotes;
pub mod stash;
pub mod tags;
pub mod undo;

#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod phase4_tests;
#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use super::fingerprint::{GitTrustScan, WritePaths};
use super::GitRepo;
use crate::core::git_guard::{
    check_git_commits, check_git_writes, trusted_network_command, trusted_network_command_without_hooks,
    trusted_write_command, trusted_write_command_without_hooks,
};
use crate::core::remote_sources::{run_git_capped_watched, run_git_network, CappedOutput, StderrTap};
use progress::{hide_url_credentials, ProgressReader, ProgressSink};

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "use git actions in the Git area";
/// A write that takes longer is stopped. Hooks can run tests, so this is
/// long, and the user can cancel sooner.
pub(crate) const WRITE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Bytes of output one write may print. Hook output past this is dropped.
pub(crate) const MAX_WRITE_OUTPUT: usize = 1024 * 1024;
/// A network action that takes longer is stopped. A first fetch of a large
/// repository on a slow link can take this long; the user can cancel
/// sooner.
pub(crate) const NETWORK_LIMIT: Duration = Duration::from_secs(60 * 60);

/// The refusal for a folder that is not trusted for git actions, or whose
/// git settings changed since it was trusted.
pub const UNTRUSTED: &str = "This folder is not trusted for git actions, or its git settings or \
     hooks changed since you trusted it. Review and trust it in the Git area first.";

/// Set to stop a running write. Cloning shares the flag.
#[derive(Debug, Clone, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What a write printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteOutput {
    pub stdout: String,
    pub stderr: String,
}

/// A repository opened for writes, after its trust was checked.
pub struct WriteRepo<'a> {
    repo: &'a GitRepo,
    paths: WritePaths,
    cancel: CancelFlag,
    /// `GIT_CONFIG_*` entries every write gets. See [`submodule_guards`].
    extra: Vec<(String, String)>,
    /// The trust scan that matched the user's trust, right before this
    /// write. A remote change compares it with the scan after.
    scan: GitTrustScan,
    /// Where actions that Undo can reverse are recorded. `None` records
    /// nothing.
    undo: Option<undo::UndoLog>,
}

/// Settings that keep a submodule's own programs from running during a
/// write, for a repository with submodules. Their config and hooks are in
/// the fingerprint the user trusted, so this is a second guard: git runs
/// inside each submodule for `add`, `stash` and `status`, and these
/// entries pass down to it. `core.fsmonitor` is turned off everywhere,
/// which costs only speed, and each filter that only a submodule defines
/// is blanked. Filters the user or the repository defines, such as Git LFS,
/// keep working.
pub(crate) fn submodule_guards(
    submodules: usize,
    submodule_only_filters: &[String],
) -> Vec<(String, String)> {
    if submodules == 0 {
        return Vec::new();
    }
    let mut extra = vec![("core.fsmonitor".to_string(), String::new())];
    for name in submodule_only_filters {
        for variable in ["clean", "smudge", "process"] {
            extra.push((format!("filter.{name}.{variable}"), String::new()));
        }
        extra.push((format!("filter.{name}.required"), "false".to_string()));
    }
    extra
}

impl GitRepo {
    /// The repository, ready for writes, when `trusted` says yes for its
    /// current fingerprint. `trusted` gets that fingerprint and answers
    /// whether the folder is trusted with exactly it. Called for every
    /// write, right before it runs.
    pub fn for_writes(
        &self,
        trusted: impl FnOnce(&str) -> Result<bool, String>,
        cancel: CancelFlag,
    ) -> Result<WriteRepo<'_>, String> {
        self.for_writes_scanned(|scan| trusted(&scan.fingerprint), cancel)
    }

    /// [`GitRepo::for_writes`], where `trusted` gets the whole scan, such
    /// as a session worktree that may use its main checkout's trust
    /// ([`GitTrustScan::main_checkout_fingerprint`]).
    pub fn for_writes_scanned(
        &self,
        trusted: impl FnOnce(&GitTrustScan) -> Result<bool, String>,
        cancel: CancelFlag,
    ) -> Result<WriteRepo<'_>, String> {
        check_git_writes(self.install.version, PURPOSE)?;
        // Tree writes turn hooks off by name, which needs every name to be
        // valid config.
        check_git_commits(&self.config, self.install.version, PURPOSE)?;
        let scan = self.trust_scan()?;
        if let Some(reason) = &scan.untrustable {
            return Err(reason.clone());
        }
        if !trusted(&scan)? {
            return Err(UNTRUSTED.to_string());
        }
        let extra = submodule_guards(scan.submodules.max(scan.gitlinks), &scan.submodule_only_filters);
        Ok(WriteRepo {
            repo: self,
            paths: self.write_paths()?,
            cancel,
            extra,
            scan,
            undo: None,
        })
    }
}

/// What a write touches, which decides the lock check and the hooks.
///
/// Hooks run for [`Kind::Index`] and [`Kind::Refs`], as in the user's
/// terminal: a commit runs `pre-commit` and `commit-msg` from the hooks the
/// user trusted, and the trust check before every write found them
/// unchanged.
///
/// A [`Kind::Tree`] write rewrites files in the working tree (switch,
/// checkout, stash, restore). When the hooks folder is in the tree, as with
/// a tracked `core.hooksPath = .githooks`, that write can replace a hook
/// file with one the user never saw, and git would then run it as
/// `post-checkout` in the same command. So every hook is off for these
/// writes, wherever the hooks live. This keeps the normal `.git/hooks`
/// commit hooks working and costs only checkout-time hooks such as
/// `post-checkout`. Any hook file a tree write changed alters the
/// fingerprint, so the next write asks for trust again.
///
/// Merge, rebase, cherry-pick and revert, their `--continue` and
/// `--abort`, and the conflict actions are tree writes too, and so is the
/// merge or rebase step of a pull. So `pre-merge-commit`, `commit-msg`,
/// `prepare-commit-msg`, `pre-rebase`, `post-merge` and `post-rewrite` do
/// not run from the Git area. Commit signing still does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Writes the index only: stage, unstage, commit.
    Index,
    /// Rewrites files in the working tree. Hooks off.
    Tree,
    /// Writes refs only: branches and tags. No index lock is taken.
    Refs,
}

/// What git may do when it wants a message from an editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Editor {
    /// The editor fails, so git stops. Every write but `--continue`.
    Refuse,
    /// git keeps the message it prepared. See [`WriteRepo::run_continue`].
    KeepMessage,
}

/// The message for a write that met another git command's lock.
fn locked_message(lock: &std::path::Path) -> String {
    format!(
        "Another git command is changing this repository, so Automatic did not run this one. \
         Wait for it to finish, then try again. If none is running, a git command stopped part \
         way and left {} behind: remove that file in a terminal.",
        lock.display()
    )
}

/// Whether git's error output says it could not take a lock.
fn is_lock_error(output: &str) -> bool {
    output.contains("index.lock") || (output.contains(".lock") && output.contains("File exists"))
}

/// A git write that did not succeed.
#[derive(Debug)]
struct RunFailure {
    /// What the user reads.
    message: String,
    /// Another git command held a lock this one needed, with the message
    /// that names its file.
    locked: Option<String>,
    /// git was started, so it may have changed something.
    started: bool,
    /// git's exit code. `None` when git did not run, or was stopped.
    code: Option<i32>,
}

impl From<String> for RunFailure {
    fn from(message: String) -> Self {
        Self { message, locked: None, started: false, code: None }
    }
}

impl WriteRepo<'_> {
    /// Record every action Undo can reverse in `log` from now on: commits,
    /// branch and tag changes, stash drops, and finished merges, rebases,
    /// cherry-picks, reverts and pulls that merged or rebased.
    pub fn with_undo_log(mut self, log: undo::UndoLog) -> Self {
        self.undo = Some(log);
        self
    }

    /// Record `action`, which already ran, in the undo log, if there is
    /// one. A log that cannot be written must not turn the action into a
    /// failure: the only loss is that Undo cannot reverse it, and the
    /// console says why.
    pub(crate) fn record(&self, action: undo::Recorded, summary: String) {
        let Some(log) = &self.undo else { return };
        if let Err(e) = log.record(undo::LoggedAction::now(action, summary)) {
            eprintln!("[automatic] git: could not record the action for Undo: {}", e);
        }
    }

    /// This writer with `cancel` in place of its flag, for clean-up that
    /// must still run after the user stopped the write it cleans up.
    pub(crate) fn with_cancel(mut self, cancel: CancelFlag) -> Self {
        self.cancel = cancel;
        self
    }

    /// The repository, for reads.
    pub fn repo(&self) -> &GitRepo {
        self.repo
    }

    /// The top of the work tree.
    pub(crate) fn top(&self) -> &std::path::Path {
        &self.paths.top
    }

    /// Run one write: git with `args`, through the trusted write builder.
    /// `what` names it in errors. Fails when another git command holds the
    /// index lock, when git fails (with what git and any hook printed),
    /// and when the user cancels.
    pub(crate) fn run(
        &self,
        args: &[OsString],
        what: &str,
        kind: Kind,
    ) -> Result<WriteOutput, String> {
        self.run_with(args, what, kind, Editor::Refuse).map_err(|failure| failure.message)
    }

    /// [`WriteRepo::run`] for `--continue` of a merge, rebase, cherry-pick
    /// or revert, a [`Kind::Tree`] write. git asks an editor for the commit
    /// message there, and `--continue` has no option to skip it. So
    /// `GIT_EDITOR` is `:`, which git reads as "use the message as it is"
    /// and runs nothing for: the message git prepared (`MERGE_MSG`, or the
    /// commit's own) is used, its comment lines removed. No editor program
    /// starts, `core.editor` included, and `sequence.editor` still fails.
    pub(crate) fn run_continue(&self, args: &[OsString], what: &str) -> Result<WriteOutput, String> {
        self.run_with(args, what, Kind::Tree, Editor::KeepMessage).map_err(|failure| failure.message)
    }

    /// [`WriteRepo::run`], with how git failed.
    fn run_with(
        &self,
        args: &[OsString],
        what: &str,
        kind: Kind,
        editor: Editor,
    ) -> Result<WriteOutput, RunFailure> {
        let lock = self.paths.git_dir.join("index.lock");
        if kind != Kind::Refs && lock.exists() {
            let message = locked_message(&lock);
            return Err(RunFailure { locked: Some(message.clone()), message, started: false, code: None });
        }
        if self.cancel.is_cancelled() {
            return Err(cancelled(what).into());
        }
        let mut command = match kind {
            Kind::Tree => trusted_write_command_without_hooks(
                &self.repo.install,
                &self.repo.dir,
                &self.repo.config,
                &self.extra,
            )?,
            Kind::Index | Kind::Refs => {
                trusted_write_command(&self.repo.install, &self.repo.dir, &self.extra)
            }
        };
        if editor == Editor::KeepMessage {
            command.env("GIT_EDITOR", ":");
        }
        command.args(args);
        let label = self.repo.dir.display().to_string();
        let cancel = self.cancel.clone();
        let mut watch = || cancel.is_cancelled().then(|| cancelled(what));
        let stopped = |message| RunFailure { message, locked: None, started: true, code: None };
        let output = match run_git_capped_watched(
            &mut command,
            WRITE_LIMIT,
            MAX_WRITE_OUTPUT,
            what,
            &label,
            &mut watch,
        )
        .map_err(stopped)?
        {
            CappedOutput::Output(output) => output,
            CappedOutput::TooLarge => {
                return Err(stopped(format!(
                    "git {} printed more than {} MB, so Automatic stopped it. Run it in a terminal.",
                    what,
                    MAX_WRITE_OUTPUT / (1024 * 1024)
                )))
            }
        };
        let out = WriteOutput {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        };
        if output.status.success() {
            return Ok(out);
        }
        let printed = [out.stderr.trim(), out.stdout.trim()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let locked = is_lock_error(&printed);
        let message = if locked {
            format!("{}\n\n{}", locked_message(&lock), printed)
        } else if printed.is_empty() {
            printed_nothing(what)
        } else {
            format!("git {} failed:\n{}", what, printed)
        };
        Err(RunFailure { message, locked: locked.then_some(printed), started: true, code: output.status.code() })
    }
}

/// The error of a write that failed without a word from git.
fn printed_nothing(what: &str) -> String {
    format!("git {what} failed and printed nothing.")
}

/// What a network action printed, and whether git succeeded. Every URL
/// in it has lost its user name and password.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NetRun {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    /// git's error output without its progress lines.
    pub(crate) stderr: String,
}

impl NetRun {
    /// Both outputs, error output first, trimmed, for an error message.
    pub(crate) fn printed(&self) -> String {
        [self.stderr.trim(), self.stdout.trim()]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl WriteRepo<'_> {
    /// Run one network action: git with `args` through the trusted network
    /// builder, with no controlling terminal, reporting `--progress` lines
    /// to `progress`. `kind` decides hooks and the lock check as for
    /// [`WriteRepo::run`]: [`Kind::Refs`] keeps hooks such as `pre-push`,
    /// and [`Kind::Tree`] turns them off for the step of a pull that
    /// updates the working tree.
    ///
    /// Fails when git cannot start, when the user cancels, at
    /// [`NETWORK_LIMIT`] and when git prints too much. A git failure is
    /// returned as a [`NetRun`] for the caller to read.
    pub(crate) fn run_network(
        &self,
        args: &[OsString],
        what: &str,
        kind: Kind,
        progress: &Arc<dyn ProgressSink>,
    ) -> Result<NetRun, String> {
        let lock = self.paths.git_dir.join("index.lock");
        if kind != Kind::Refs && lock.exists() {
            return Err(locked_message(&lock));
        }
        if self.cancel.is_cancelled() {
            return Err(cancelled(what));
        }
        let mut command = match kind {
            Kind::Tree => trusted_network_command_without_hooks(
                &self.repo.install,
                &self.repo.dir,
                &self.repo.config,
                &self.extra,
            )?,
            Kind::Index | Kind::Refs => {
                trusted_network_command(&self.repo.install, &self.repo.dir, &self.extra)
            }
        };
        command.args(args);
        let reader = Arc::new(std::sync::Mutex::new(ProgressReader::new(Arc::clone(progress))));
        let fed = Arc::clone(&reader);
        let tap: StderrTap = Box::new(move |bytes: &[u8]| {
            fed.lock().unwrap_or_else(|e| e.into_inner()).feed(bytes);
        });
        let label = self.repo.dir.display().to_string();
        let cancel = self.cancel.clone();
        let mut watch = || cancel.is_cancelled().then(|| cancelled(what));
        let output = match run_git_network(
            &mut command,
            NETWORK_LIMIT,
            MAX_WRITE_OUTPUT,
            what,
            &label,
            &mut watch,
            tap,
        )? {
            CappedOutput::Output(output) => output,
            CappedOutput::TooLarge => {
                return Err(format!(
                    "git {} printed more than {} MB, so Automatic stopped it. Run it in a terminal.",
                    what,
                    MAX_WRITE_OUTPUT / (1024 * 1024)
                ))
            }
        };
        let stderr = reader.lock().unwrap_or_else(|e| e.into_inner()).finish();
        Ok(NetRun {
            success: output.status.success(),
            stdout: hide_url_credentials(&String::from_utf8_lossy(&output.stdout)),
            stderr: hide_url_credentials(&stderr),
        })
    }
}

fn cancelled(what: &str) -> String {
    format!("You stopped git {}.", what)
}

/// `parts` as git arguments.
pub(crate) fn args<I, S>(parts: I) -> Vec<OsString>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    parts
        .into_iter()
        .map(|p| p.as_ref().to_os_string())
        .collect()
}

/// A message in a temporary file for `git commit --file` or
/// `git tag --file`, deleted when dropped.
pub(crate) struct MessageFile {
    file: tempfile::NamedTempFile,
}

impl MessageFile {
    pub(crate) fn new(message: &str) -> Result<Self, String> {
        use std::io::Write;
        let mut file = tempfile::Builder::new()
            .prefix("automatic-git-message-")
            .tempfile()
            .map_err(|e| format!("Could not write the message to a temporary file: {}", e))?;
        file.write_all(message.as_bytes())
            .and_then(|_| file.flush())
            .map_err(|e| format!("Could not write the message to a temporary file: {}", e))?;
        Ok(Self { file })
    }

    /// `--file=<path>`, one argument, so the path is never read as another
    /// option.
    pub(crate) fn arg(&self) -> OsString {
        let mut arg = OsString::from("--file=");
        arg.push(self.file.path());
        arg
    }
}
