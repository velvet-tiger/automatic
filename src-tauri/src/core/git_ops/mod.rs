//! Read a project's git repository for the Git area: status, branches,
//! remotes, history, commit details, file diffs, stashes and tags.
//!
//! Read-only. The folder can be a repository the user downloaded, so its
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
pub mod log;
pub mod remotes;
pub(crate) mod run;
pub mod stash;
pub mod status;
pub mod tags;
pub mod validate;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use super::git_guard::{
    check_git_reads_repo_config, check_git_supports, git_command, git_install, parse_repo_config,
    probe_command, GitInstall, RepoConfig, REPO_CONFIG_ARGS,
};
use run::{run_command, GitRun};

pub use validate::check_branch;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "use the Git area";

/// One repository folder, with its config read and checked once. Every
/// later command runs through [`git_command`] with that config.
pub struct GitRepo {
    install: GitInstall,
    dir: PathBuf,
    config: RepoConfig,
}

impl GitRepo {
    /// Open the repository that holds `dir`, for the Git area.
    ///
    /// `Ok(None)` when git is not installed or `dir` is not inside a git
    /// repository. An error when `dir` does not exist, or when this git
    /// cannot read the repository safely.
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
        let command = probe_command(git, dir)?;
        if let GitRun::NotARepository = run_command(command, dir, &probe, "rev-parse", None)? {
            return Ok(None);
        }
        check_git_reads_repo_config(git.version, purpose)?;
        // `git config --get-regexp` exits 1 when nothing matches.
        let command = git_command(git, dir, &RepoConfig::default())?;
        let config = match run_command(command, dir, &REPO_CONFIG_ARGS, "config", Some(1))? {
            GitRun::NotARepository => return Ok(None),
            GitRun::Output(out) => parse_repo_config(&out),
        };
        check_git_supports(&config, git.version, purpose)?;
        Ok(Some(Self {
            install: git.clone(),
            dir: dir.to_path_buf(),
            config,
        }))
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

    /// Run git with `args`. `allowed_exit` is an exit code, besides 0, that
    /// still counts as success. A folder that stopped being a repository
    /// gives [`GitRun::NotARepository`].
    pub(crate) fn run(
        &self,
        args: &[&str],
        what: &str,
        allowed_exit: Option<i32>,
    ) -> Result<GitRun, String> {
        let command = git_command(&self.install, &self.dir, &self.config)?;
        run_command(command, &self.dir, args, what, allowed_exit)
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
        match self.run(args, what, allowed_exit)? {
            GitRun::Output(out) => Ok(out),
            GitRun::NotARepository => Err(format!(
                "{} is no longer in a git repository",
                self.dir.display()
            )),
        }
    }
}
