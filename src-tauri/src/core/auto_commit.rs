//! Committing the files a sync changed, when the user turned it on.
//!
//! The setting is per checkout: `Project::local_auto_commit`, stored only in
//! the registry pointer, or `Settings::auto_commit_default` when the project
//! does not choose. Only a persistent sync of a registered project commits
//! (`sync::sync_project_without_autodetect`).
//!
//! The user's own work is never committed. [`before_sync`] reads `git status`
//! for the project folder before the sync writes anything, and a file that
//! was already changed, staged or untracked then is left out. The exception
//! is `.automatic.json`, which Automatic owns whole. [`after_sync`] reads the
//! status again and commits the files the sync changed: the files it wrote,
//! `.automatic.json`, `.gitignore`, and files it deleted under the paths it
//! owns. The commit names those paths, so changes the user staged for other
//! files stay staged and stay out of it.
//!
//! Every git call goes through [`git_guard`]. The writes use
//! [`git_guard::commit_command`], which runs no hook and signs nothing. A
//! commit that fails never fails the sync: it is logged to the project's
//! activity.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::git_activity::{agent_config_paths, relative_slash_path};
use super::git_guard::{self, GitInstall, RepoConfig};
use super::remote_sources::run_git_limited;
use super::Project;

/// Ends the "Update git to ..." sentence of a refusal.
const PURPOSE: &str = "let Automatic commit its changes";
/// A local read. A repository slower than this is skipped, not waited on.
const READ_LIMIT: Duration = Duration::from_secs(20);
/// Commit messages list the paths when there are at most this many.
const MAX_LISTED_PATHS: usize = 3;
/// Files sync writes outside `written_files`, relative to the project.
const CONFIG_FILE: &str = ".automatic.json";
const GITIGNORE_FILE: &str = ".gitignore";
/// Files in the git folder that mean an operation is part way through.
const IN_PROGRESS: [(&str, &str); 6] = [
    ("MERGE_HEAD", "a merge"),
    ("CHERRY_PICK_HEAD", "a cherry-pick"),
    ("REVERT_HEAD", "a revert"),
    ("BISECT_LOG", "a bisect"),
    ("rebase-merge", "a rebase"),
    ("rebase-apply", "a rebase or patch apply"),
];

/// The commit message for `paths`, repository-relative. Lists them when
/// there are three or fewer.
pub fn commit_message(paths: &[String]) -> String {
    if paths.len() <= MAX_LISTED_PATHS {
        format!("chore(automatic): {}", paths.join(", "))
    } else {
        "chore(automatic): multiple files updated".to_string()
    }
}

// ── Plan ──────────────────────────────────────────────────────────────────────

/// What [`before_sync`] found, for [`after_sync`].
pub(crate) enum Before {
    /// Committing is off for this project, or its folder is not in a git
    /// working tree.
    Off,
    /// Committing is on but cannot run. The reason is reported after the sync.
    Skip(String),
    /// Ready to commit after the sync.
    Ready(Box<Pending>),
}

/// The repository and its state before the sync.
pub(crate) struct Pending {
    git: RepoGit,
    /// The project folder relative to the repository root, `""` or ending
    /// in `/`.
    prefix: String,
    git_dir: PathBuf,
    dirty: Dirty,
}

/// What [`after_sync`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Committing is off, or the sync changed nothing to commit.
    Nothing,
    /// A commit was made with this message.
    Committed(String),
    /// Nothing was committed, for this reason.
    Skipped(String),
    /// The commit failed with this error.
    Failed(String),
}

/// One `git status --porcelain --no-renames -z` record.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StatusEntry {
    /// Relative to the repository root. A folder ends in `/`.
    path: String,
    deleted: bool,
}

/// Paths that had changes before the sync, relative to the repository root.
#[derive(Debug, Default)]
struct Dirty {
    paths: HashSet<String>,
    /// Untracked folders, each ending in `/`, which cover every path below.
    folders: Vec<String>,
}

impl Dirty {
    fn of(entries: Vec<StatusEntry>) -> Self {
        let mut dirty = Dirty::default();
        for entry in entries {
            if entry.path.ends_with('/') {
                dirty.folders.push(entry.path);
            } else {
                dirty.paths.insert(entry.path);
            }
        }
        dirty
    }

    fn contains(&self, path: &str) -> bool {
        self.paths.contains(path) || self.folders.iter().any(|folder| path.starts_with(folder))
    }
}

/// The paths a commit may hold, relative to the repository root.
#[derive(Debug, Default)]
struct Wanted {
    /// `.automatic.json`, committed even when it had changes before.
    owned: String,
    /// Files and folders the sync wrote, and `.gitignore`.
    written: Vec<String>,
    /// Paths Automatic owns, whose deletions are committed.
    managed: Vec<String>,
}

/// Whether `path` is one of `roots` or below one.
fn covered(roots: &[String], path: &str) -> bool {
    roots.iter().any(|root| {
        path == root
            || (path.len() > root.len()
                && path.starts_with(root.as_str())
                && path.as_bytes()[root.len()] == b'/')
    })
}

/// The paths to commit: those the sync changed that had no change before.
/// Sorted, each once.
fn select_paths(dirty: &Dirty, after: &[StatusEntry], wanted: &Wanted) -> Vec<String> {
    let mut paths: Vec<String> = after
        .iter()
        .filter(|entry| !entry.path.ends_with('/'))
        .filter(|entry| {
            let owned = entry.path == wanted.owned;
            if !owned && dirty.contains(&entry.path) {
                return false;
            }
            owned
                || covered(&wanted.written, &entry.path)
                || (entry.deleted && covered(&wanted.managed, &entry.path))
        })
        .map(|entry| entry.path.clone())
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Parse `git status --porcelain --no-renames -z` output. A path that is not
/// UTF-8 is left out: it cannot be handed back to git on every platform.
fn parse_status(output: &[u8]) -> Vec<StatusEntry> {
    output
        .split(|b| *b == 0)
        .filter(|record| record.len() > 3)
        .filter_map(|record| {
            let path = std::str::from_utf8(&record[3..]).ok()?;
            Some(StatusEntry {
                path: path.to_string(),
                deleted: record[0] == b'D' || record[1] == b'D',
            })
        })
        .collect()
}

/// `rel` with the repository prefix in front.
fn in_repo(prefix: &str, rel: &str) -> String {
    format!("{prefix}{rel}")
}

/// The commit candidates for a sync of `project` in `project_dir` that wrote
/// `written` (absolute paths).
fn wanted_paths(project_dir: &Path, project: &Project, prefix: &str, written: &[String]) -> Wanted {
    let mut written_rel: Vec<String> = written
        .iter()
        .filter_map(|path| relative_slash_path(project_dir, Path::new(path)))
        .collect();
    written_rel.push(GITIGNORE_FILE.to_string());
    Wanted {
        owned: in_repo(prefix, CONFIG_FILE),
        written: written_rel.iter().map(|rel| in_repo(prefix, rel)).collect(),
        managed: agent_config_paths(project_dir, project)
            .iter()
            .map(|rel| in_repo(prefix, rel))
            .collect(),
    }
}

/// The top-level entries of `wanted`, relative to the project folder, as
/// pathspecs. Limits the status read after the sync to where the sync wrote.
fn status_pathspecs(prefix: &str, wanted: &Wanted) -> Vec<String> {
    let mut roots: Vec<String> = std::iter::once(&wanted.owned)
        .chain(&wanted.written)
        .chain(&wanted.managed)
        .filter_map(|path| path.strip_prefix(prefix))
        .filter_map(|rel| rel.split('/').next())
        .filter(|root| !root.is_empty())
        .map(|root| format!(":(literal){root}"))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

// ── Running git ───────────────────────────────────────────────────────────────

/// The git that reads and commits in one project folder, with the
/// repository's config already read and checked.
struct RepoGit {
    install: GitInstall,
    dir: PathBuf,
    config: RepoConfig,
}

impl RepoGit {
    /// A read through [`git_guard::isolated_git_command`], with a time limit.
    /// Returns stdout, or stderr as the error.
    fn read(&self, args: &[&str], what: &str) -> Result<Read, String> {
        let mut command = git_guard::isolated_git_command(&self.install, &self.dir, &self.config)?;
        command.args(args);
        let label = self.dir.display().to_string();
        let output = run_git_limited(&mut command, READ_LIMIT, what, &label)?;
        Ok(Read {
            success: output.status.success(),
            code: output.status.code(),
            stdout: output.stdout,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }

    /// A write through [`git_guard::commit_command`], with the NUL-separated
    /// `pathspecs` on stdin. No time limit: stopping git part way through a
    /// commit would leave the index locked.
    fn write(&self, args: &[&str], pathspecs: &[u8], what: &str) -> Result<(), String> {
        let mut command = git_guard::commit_command(&self.install, &self.dir, &self.config)?;
        command
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = run_with_input(command, pathspecs)
            .map_err(|e| format!("Cannot run git {what} in {}: {e}", self.dir.display()))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(write_error(what, stderr.trim()))
    }
}

/// A read's result.
struct Read {
    success: bool,
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
}

/// Spawn `command`, write `input` to its stdin, and wait for it.
fn run_with_input(mut command: Command, input: &[u8]) -> std::io::Result<std::process::Output> {
    let mut child = command.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // git reads the whole list before it writes anything, so writing
        // first cannot block on a full output pipe.
        stdin.write_all(input)?;
    }
    child.wait_with_output()
}

/// The text shown for a failed `git add` or `git commit`.
fn write_error(what: &str, stderr: &str) -> String {
    if stderr.contains("Please tell me who you are")
        || stderr.contains("identity unknown")
        || stderr.contains("auto-detection is disabled")
    {
        return "Git does not know who you are. Set user.name and user.email in your git \
                config, then sync again."
            .to_string();
    }
    if stderr.contains("index.lock") {
        return format!(
            "Another git process is using this repository, so git {what} could not run. \
             Sync again when it has finished. Git said: {stderr}"
        );
    }
    format!("git {what} failed: {stderr}")
}

/// `paths` as root-relative literal pathspecs, NUL-separated, for
/// `--pathspec-from-file=- --pathspec-file-nul`.
fn pathspec_input(paths: &[String]) -> Vec<u8> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(format!(":(top,literal){path}").as_bytes());
        input.push(0);
    }
    input
}

// ── Before the sync ───────────────────────────────────────────────────────────

/// Whether a sync of `project` commits its changes on this machine.
fn is_enabled(project: &Project) -> Result<bool, String> {
    if let Some(choice) = super::stored_auto_commit(project)? {
        return Ok(choice);
    }
    Ok(super::read_settings()?.auto_commit_default)
}

/// Read what a commit after the sync of `project` needs, before the sync
/// writes anything. Never fails the sync: a problem becomes [`Before::Skip`].
pub(crate) fn before_sync(project: &Project) -> Before {
    match is_enabled(project) {
        Ok(false) => Before::Off,
        Ok(true) => prepare(Path::new(&project.directory), git_guard::git_install()),
        Err(e) => Before::Skip(format!("Could not read the commit setting: {e}")),
    }
}

/// [`before_sync`] for the folder `dir` with the git `install`, once
/// committing is known to be on.
fn prepare(dir: &Path, install: Option<&GitInstall>) -> Before {
    let Some(install) = install else {
        return Before::Skip("No usable git was found.".into());
    };
    if let Err(e) = git_guard::check_git_commits(&RepoConfig::default(), install.version, PURPOSE) {
        return Before::Skip(e);
    }
    let mut git = RepoGit {
        install: install.clone(),
        dir: dir.to_path_buf(),
        config: RepoConfig::default(),
    };
    let (prefix, git_dir) = match locate(&git) {
        Ok(Some(found)) => found,
        Ok(None) => return Before::Off,
        Err(e) => return Before::Skip(e),
    };
    git.config =
        match git_guard::read_checked_repo_config(install, dir, PURPOSE).and_then(|config| {
            git_guard::check_git_commits(&config, install.version, PURPOSE).map(|_| config)
        }) {
            Ok(config) => config,
            Err(e) => return Before::Skip(e),
        };
    match status(&git, &[".".to_string()], "normal") {
        Ok(entries) => Before::Ready(Box::new(Pending {
            git,
            prefix,
            git_dir,
            dirty: Dirty::of(entries),
        })),
        Err(e) => Before::Skip(e),
    }
}

/// The project folder's prefix in its repository and the repository's git
/// folder, or `None` when the folder is not in a git working tree.
fn locate(git: &RepoGit) -> Result<Option<(String, PathBuf)>, String> {
    let args = [
        "rev-parse",
        "--is-inside-work-tree",
        "--show-prefix",
        "--absolute-git-dir",
    ];
    let read = git.read(&args, "rev-parse")?;
    if !read.success {
        if read
            .stderr
            .to_ascii_lowercase()
            .contains("not a git repository")
        {
            return Ok(None);
        }
        if let Some(message) = git_guard::unsafe_ownership_message(&read.stderr, &git.dir) {
            return Err(message);
        }
        return Err(format!(
            "git rev-parse failed in {}: {}",
            git.dir.display(),
            read.stderr
        ));
    }
    let text = String::from_utf8(read.stdout).map_err(|_| {
        format!(
            "The git folder of {} is not a UTF-8 path",
            git.dir.display()
        )
    })?;
    let mut lines = text.lines();
    if lines.next() != Some("true") {
        return Ok(None);
    }
    match (lines.next(), lines.next()) {
        (Some(prefix), Some(git_dir)) => Ok(Some((prefix.to_string(), PathBuf::from(git_dir)))),
        _ => Err(format!(
            "git rev-parse gave unexpected output in {}",
            git.dir.display()
        )),
    }
}

/// `git status` for `pathspecs`, relative to the project folder.
/// `untracked` is `normal` (one entry per untracked folder) or `all`.
fn status(
    git: &RepoGit,
    pathspecs: &[String],
    untracked: &str,
) -> Result<Vec<StatusEntry>, String> {
    let untracked = format!("--untracked-files={untracked}");
    let mut args = vec![
        "status",
        "--porcelain",
        "--no-renames",
        "-z",
        "--ignore-submodules=all",
        untracked.as_str(),
        "--",
    ];
    args.extend(pathspecs.iter().map(String::as_str));
    let read = git.read(&args, "status")?;
    if !read.success {
        return Err(format!(
            "git status failed in {}: {}",
            git.dir.display(),
            read.stderr
        ));
    }
    Ok(parse_status(&read.stdout))
}

// ── After the sync ────────────────────────────────────────────────────────────

/// Commit the files the sync of `project` changed, after a sync that wrote
/// `written`, and log what happened. Never fails the sync.
pub(crate) fn after_sync(project: &Project, before: Before, written: &[String]) {
    let outcome = commit_after_sync(project, before, written);
    report(project, &outcome);
}

/// The commit step of [`after_sync`], without the logging.
pub(crate) fn commit_after_sync(project: &Project, before: Before, written: &[String]) -> Outcome {
    match before {
        Before::Off => Outcome::Nothing,
        Before::Skip(reason) => Outcome::Skipped(reason),
        Before::Ready(pending) => commit_pending(project, &pending, written),
    }
}

fn commit_pending(project: &Project, pending: &Pending, written: &[String]) -> Outcome {
    let dir = Path::new(&project.directory);
    let wanted = wanted_paths(dir, project, &pending.prefix, written);
    let after = match status(
        &pending.git,
        &status_pathspecs(&pending.prefix, &wanted),
        "all",
    ) {
        Ok(after) => after,
        Err(e) => return Outcome::Failed(e),
    };
    let paths = select_paths(&pending.dirty, &after, &wanted);
    if paths.is_empty() {
        return Outcome::Nothing;
    }
    match blocked_reason(&pending.git, &pending.git_dir) {
        Ok(Some(reason)) => return Outcome::Skipped(reason),
        Ok(None) => {}
        Err(e) => return Outcome::Failed(e),
    }
    let message = commit_message(&paths);
    match commit_paths(&pending.git, &paths, &message) {
        Ok(()) => Outcome::Committed(message),
        Err(e) => Outcome::Failed(e),
    }
}

/// Why the repository is in no state for a commit, or `None` when it is.
fn blocked_reason(git: &RepoGit, git_dir: &Path) -> Result<Option<String>, String> {
    if let Some((_, operation)) = IN_PROGRESS
        .iter()
        .find(|(name, _)| git_dir.join(name).exists())
    {
        return Ok(Some(format!(
            "{operation} is in progress in this repository. Automatic commits nothing until it ends."
        )));
    }
    let branch = git.read(&["symbolic-ref", "-q", "HEAD"], "symbolic-ref")?;
    if branch.code == Some(1) {
        return Ok(Some(
            "HEAD is detached, so there is no branch to commit to.".into(),
        ));
    }
    if !branch.success {
        return Err(format!("git symbolic-ref failed: {}", branch.stderr));
    }
    let head = git.read(&["rev-parse", "-q", "--verify", "HEAD"], "rev-parse")?;
    if !head.success {
        return Ok(Some(
            "The repository has no commits yet. Make the first commit yourself.".into(),
        ));
    }
    Ok(None)
}

/// Stage `paths` and commit only them. The user's staged changes to other
/// paths stay staged and stay out of the commit. When the commit fails, the
/// paths are unstaged again, so the user's next commit does not take them.
fn commit_paths(git: &RepoGit, paths: &[String], message: &str) -> Result<(), String> {
    let input = pathspec_input(paths);
    let from_stdin = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    let mut add = vec!["add", "-A"];
    add.extend(from_stdin);
    git.write(&add, &input, "add")?;
    let mut commit = vec!["commit", "--quiet", "--no-verify", "--only", "-m", message];
    commit.extend(from_stdin);
    if let Err(e) = git.write(&commit, &input, "commit") {
        let mut reset = vec!["reset", "--quiet"];
        reset.extend(from_stdin);
        if let Err(reset_error) = git.write(&reset, &input, "reset") {
            return Err(format!("{e} The files stay staged, because {reset_error}"));
        }
        return Err(e);
    }
    Ok(())
}

/// Log `outcome` to the project's activity and to stderr.
fn report(project: &Project, outcome: &Outcome) {
    let (event, label, detail) = match outcome {
        Outcome::Nothing => return,
        Outcome::Committed(message) => (
            crate::activity::ActivityEvent::AutoCommitted,
            "Committed Automatic's changes",
            message,
        ),
        Outcome::Skipped(reason) => (
            crate::activity::ActivityEvent::AutoCommitSkipped,
            "Did not commit Automatic's changes",
            reason,
        ),
        Outcome::Failed(error) => (
            crate::activity::ActivityEvent::AutoCommitFailed,
            "Could not commit Automatic's changes",
            error,
        ),
    };
    eprintln!("[automatic] sync '{}': {}: {}", project.name, label, detail);
    crate::activity::log(super::project_ident(project), event, label, detail);
}

#[cfg(test)]
#[path = "auto_commit_tests.rs"]
mod tests;
