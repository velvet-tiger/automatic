//! Read a project's git repository for the Git area: status, branches,
//! remotes, history, commit details, file diffs, stashes and tags. The
//! git actions the user starts there are in [`write`], and run only in a
//! folder trusted for them ([`fingerprint`]).
//!
//! Reads. The folder can be a repository the user downloaded, so its
//! `.git/config` is not trusted. Every call goes through
//! [`git_guard`](super::git_guard)'s read builder, which turns off the
//! settings that make a read run another program, and passes
//! `--no-optional-locks`, so a read never races the user's own git. Diff and
//! log reads also turn off external diff drivers, textconv and signature
//! display. Each call has a time limit.
//!
//! Any hash, ref or path that comes from a caller is checked in
//! [`validate`] and passed after `--end-of-options` or `--`, so it can never
//! be read as an option. Paths are matched with `:(top,literal)` pathspecs,
//! so they are never read as patterns and always name a path from the top
//! of the repository.
//!
//! Parsing is pure and kept apart from the subprocess calls, so it is tested
//! without git. Uses `std` and `serde` only, so the same module serves the
//! desktop app and the CLI.

pub mod branches;
pub mod diff;
pub mod fingerprint;
pub mod log;
pub mod operation;
pub mod remotes;
pub(crate) mod run;
pub mod stash;
pub mod status;
pub mod tags;
pub mod validate;
pub mod write;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use super::git_guard::{
    check_git_merge_tree, check_git_merges, check_git_reads_repo_config, check_git_supports, git_install,
    isolated_git_command, isolated_probe_command, merge_command, parse_repo_config, GitInstall, RepoConfig,
    REPO_CONFIG_ARGS,
};
use run::{run_command, run_command_capped, too_large_message, GitRun, MAX_READ_BYTES};

pub use validate::check_branch;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "use the Git area";

/// One repository folder, with its config read and checked once. Every
/// later command runs through [`isolated_git_command`] with that config.
/// Isolated, so an inherited `GIT_DIR` or `GIT_WORK_TREE` cannot point a
/// read, or the trust scan, at another repository than the one a write
/// changes: the write builder removes the same variables.
pub struct GitRepo {
    install: GitInstall,
    dir: PathBuf,
    config: RepoConfig,
}

impl GitRepo {
    /// Open the repository that holds `dir`, for the Git area.
    ///
    /// `Ok(None)` when git is not installed or `dir` is not inside a git
    /// repository. An error when `dir` does not exist, when this git cannot
    /// read the repository safely, or when the repository's work tree is
    /// not `dir` or a folder that holds it.
    pub fn open(dir: &Path) -> Result<Option<Self>, String> {
        Self::open_with(dir, git_install(), PURPOSE)
    }

    /// [`GitRepo::open`] with `git`, the install to run, where `None` means
    /// there is no usable git. `purpose` ends the "Update git to ..."
    /// sentence of a refusal.
    pub(crate) fn open_with(
        dir: &Path,
        git: Option<&GitInstall>,
        purpose: &str,
    ) -> Result<Option<Self>, String> {
        if !dir.is_dir() {
            return Err(format!("Project folder {} does not exist", dir.display()));
        }
        let Some(git) = git else {
            return Ok(None);
        };
        // Outside a repository there is nothing to show, whatever git is
        // installed, so this comes before any refusal. `rev-parse` reads no
        // file content.
        let probe = ["rev-parse", "--git-dir"];
        let command = isolated_probe_command(git, dir)?;
        match run_command(command, dir, &probe, "rev-parse", None)? {
            GitRun::NotARepository => return Ok(None),
            GitRun::TooLarge => return Err(too_large_message("rev-parse", dir)),
            GitRun::Output(_) => {}
        }
        check_git_reads_repo_config(git.version, purpose)?;
        // `git config --get-regexp` exits 1 when nothing matches.
        let command = isolated_git_command(git, dir, &RepoConfig::default())?;
        let config = match run_command(command, dir, &REPO_CONFIG_ARGS, "config", Some(1))? {
            GitRun::NotARepository => return Ok(None),
            GitRun::TooLarge => return Err(too_large_message("config", dir)),
            GitRun::Output(out) => parse_repo_config(&out),
        };
        check_git_supports(&config, git.version, purpose)?;
        let repo = Self {
            install: git.clone(),
            dir: dir.to_path_buf(),
            config,
        };
        repo.check_work_tree()?;
        Ok(Some(repo))
    }

    /// Refuse a repository whose work tree is not the folder git found it
    /// in: the nearest folder, this one or one that holds it, with a `.git`
    /// entry. A downloaded repository can set `core.worktree` to point git
    /// at files outside the project (a sibling, or a folder further up),
    /// and every read would then list and show them.
    fn check_work_tree(&self) -> Result<(), String> {
        let out = self.output(&["rev-parse", "--show-toplevel"], "rev-parse")?;
        let top = String::from_utf8_lossy(&out)
            .trim_end_matches(['\n', '\r'])
            .to_string();
        let canonical = |p: &Path| {
            std::fs::canonicalize(p).map_err(|e| format!("Could not find {}: {}", p.display(), e))
        };
        let top_path = PathBuf::from(&top);
        let top_path = if top_path.is_absolute() {
            top_path
        } else {
            self.dir.join(top_path)
        };
        let dir = canonical(&self.dir)?;
        if work_tree_holds(&canonical(&top_path)?, &dir, |p| p.join(".git").exists()) {
            return Ok(());
        }
        Err(format!(
            "This repository's work tree is {}, which is outside the project folder {}. Automatic will not read it. \
             Check the repository's core.worktree setting.",
            top,
            self.dir.display()
        ))
    }

    /// The folder the repository was opened from.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether the repository's config marks it as a partial clone, where
    /// reading old file contents would fetch them.
    pub(crate) fn partial_clone(&self) -> bool {
        self.config.partial_clone
    }

    /// Run git with `args`, capped at [`MAX_READ_BYTES`]. `allowed_exit` is
    /// an exit code, besides 0, that still counts as success. A folder that
    /// stopped being a repository gives [`GitRun::NotARepository`].
    pub(crate) fn run(
        &self,
        args: &[&str],
        what: &str,
        allowed_exit: Option<i32>,
    ) -> Result<GitRun, String> {
        self.run_capped(args, what, allowed_exit, MAX_READ_BYTES)
    }

    /// [`GitRepo::run`] that stops git once it prints `max_stdout` bytes.
    pub(crate) fn run_capped(
        &self,
        args: &[&str],
        what: &str,
        allowed_exit: Option<i32>,
        max_stdout: usize,
    ) -> Result<GitRun, String> {
        let command = isolated_git_command(&self.install, &self.dir, &self.config)?;
        run_command_capped(command, &self.dir, args, what, allowed_exit, max_stdout)
    }

    /// [`GitRepo::run`] that treats a missing repository as an error, for
    /// reads that come after the repository was opened.
    pub(crate) fn output(&self, args: &[&str], what: &str) -> Result<Vec<u8>, String> {
        self.output_allowing(args, what, None)
    }

    /// [`GitRepo::output`] with an extra exit code that counts as success.
    pub(crate) fn output_allowing(
        &self,
        args: &[&str],
        what: &str,
        allowed_exit: Option<i32>,
    ) -> Result<Vec<u8>, String> {
        match self.output_capped_allowing(args, what, allowed_exit, MAX_READ_BYTES)? {
            Some(out) => Ok(out),
            None => Err(too_large_message(what, &self.dir)),
        }
    }

    /// The output of a read capped at `max_stdout` bytes. `None` when git
    /// printed more than that.
    pub(crate) fn output_capped(
        &self,
        args: &[&str],
        what: &str,
        max_stdout: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        self.output_capped_allowing(args, what, None, max_stdout)
    }

    /// The files merging commit `theirs` into commit `ours` would leave in
    /// conflict, from `git merge-tree --write-tree`, which touches no
    /// checkout. It runs through [`merge_command`], as the orchestrators'
    /// merge check does: hooks, signing and every custom merge driver off.
    /// So a conflict a merge driver of the user's would settle shows here
    /// too. `Ok(None)` when this git is too old to predict, or a merge
    /// driver's name cannot be turned off. Both are full hashes.
    pub(crate) fn predicted_conflicts(&self, ours: &str, theirs: &str) -> Result<Option<Vec<String>>, String> {
        if check_git_merge_tree(self.install.version, PURPOSE).is_err()
            || check_git_merges(&self.config, self.install.version, PURPOSE).is_err()
        {
            return Ok(None);
        }
        let command = merge_command(&self.install, &self.dir, &self.config)?;
        let args = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            "--end-of-options",
            ours,
            theirs,
        ];
        match run_command_capped(command, &self.dir, &args, "merge-tree", Some(1), MAX_READ_BYTES)? {
            GitRun::Output(out) => {
                let mut files: Vec<String> = Vec::new();
                for name in out.split(|b| *b == 0).skip(1).filter(|n| !n.is_empty()) {
                    let name = String::from_utf8_lossy(name).into_owned();
                    if !files.contains(&name) {
                        files.push(name);
                    }
                }
                Ok(Some(files))
            }
            GitRun::TooLarge => Err(too_large_message("merge-tree", &self.dir)),
            GitRun::NotARepository => Err(format!("{} is no longer in a git repository", self.dir.display())),
        }
    }

    fn output_capped_allowing(
        &self,
        args: &[&str],
        what: &str,
        allowed_exit: Option<i32>,
        max_stdout: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        match self.run_capped(args, what, allowed_exit, max_stdout)? {
            GitRun::Output(out) => Ok(Some(out)),
            GitRun::TooLarge => Ok(None),
            GitRun::NotARepository => Err(format!(
                "{} is no longer in a git repository",
                self.dir.display()
            )),
        }
    }
}

/// Whether the work tree at `top` is where git found the repository for
/// `dir`: `dir` itself or the nearest folder holding it for which
/// `has_git` is true. Both paths are canonical.
pub(crate) fn work_tree_holds(top: &Path, dir: &Path, has_git: impl Fn(&Path) -> bool) -> bool {
    dir.ancestors().find(|p| has_git(p)) == Some(top)
}
