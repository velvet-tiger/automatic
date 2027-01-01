//! Read-only git in one folder, for the agent session features that read a
//! session's repository: the Next Step bar and the Changes view.
//!
//! Every call goes through [`git_guard`], because the repository can be one
//! the user downloaded: its filters are blanked and external diff drivers
//! and textconv are turned off. Each call is time-limited.
//!
//! [`git_guard`]: crate::core::git_guard

use std::collections::HashSet;
use std::path::Path;
use std::process::Output;
use std::time::Duration;

use chrono::{DateTime, Utc};

use crate::core::git_guard::{
    check_git_reads_repo_config, check_git_supports, git_command, parse_repo_config, GitInstall, RepoConfig,
    REPO_CONFIG_ARGS,
};
use crate::core::git_ops::branches::{pick_merge_branch, single_config_value, MergeBranch, MergeHints, START_BRANCH_KEY};
use crate::core::remote_sources::run_git_limited;

/// A local read. A repository slower than this is reported as unreadable.
const GIT_READ_LIMIT: Duration = Duration::from_secs(20);
/// The start of each `git status` read. Submodules are left out, as the
/// project Summary leaves them out.
pub(crate) const STATUS_ARGS: [&str; 4] = ["status", "--porcelain=v2", "-z", "--ignore-submodules=all"];
/// The options every diff read shares. No external diff program, no
/// textconv, no colour, no rename pairing (each side is listed as its own
/// path), and submodules left out. `--relative` limits the diff to this
/// folder and prints paths relative to it, as pathspecs are.
const DIFF_ARGS: [&str; 6] =
    ["--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--ignore-submodules=all", "--relative"];

/// Git in one folder, with the repository's filters blanked.
pub(crate) struct GuardedGit<'a> {
    install: &'a GitInstall,
    dir: &'a Path,
    config: RepoConfig,
}

impl<'a> GuardedGit<'a> {
    /// Read the repository's config and refuse a git or config that could
    /// run another program. `purpose` ends the "Update git to ..." sentence
    /// when git is too old.
    pub(crate) fn open(install: &'a GitInstall, dir: &'a Path, purpose: &str) -> Result<Self, String> {
        check_git_reads_repo_config(install.version, purpose)?;
        let unchecked = Self { install, dir, config: RepoConfig::default() };
        let output = unchecked.run(&REPO_CONFIG_ARGS, "config")?;
        // `git config --get-regexp` exits 1 when nothing matches.
        if !output.status.success() && output.status.code() != Some(1) {
            return Err(unchecked.failure("config", &output));
        }
        let config = parse_repo_config(&output.stdout);
        check_git_supports(&config, install.version, purpose)?;
        Ok(Self { config, ..unchecked })
    }

    fn run(&self, args: &[&str], what: &str) -> Result<Output, String> {
        let mut command = git_command(self.install, self.dir, &self.config)?;
        command.args(args);
        run_git_limited(&mut command, GIT_READ_LIMIT, what, &self.dir.display().to_string())
    }

    fn run_ok(&self, args: &[&str], what: &str) -> Result<Output, String> {
        let output = self.run(args, what)?;
        if !output.status.success() {
            return Err(self.failure(what, &output));
        }
        Ok(output)
    }

    fn failure(&self, what: &str, output: &Output) -> String {
        format!(
            "git {} failed in {}: {}",
            what,
            self.dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
    }

    /// The branch the branch checked out here merges into. See
    /// [`pick_merge_branch`].
    pub(crate) fn merge_branch(&self, hints: MergeHints) -> Result<MergeBranch, String> {
        let origin = self.run(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"], "symbolic-ref")?;
        let origin_head = origin.status.success().then(|| String::from_utf8_lossy(&origin.stdout).trim().to_string());
        let start_branch = match self.current_branch()? {
            Some(branch) => self.start_branch_of(&branch)?,
            None => None,
        };
        let local = self.run_ok(&["for-each-ref", "--format=%(refname)", "refs/heads"], "for-each-ref")?;
        let local = String::from_utf8_lossy(&local.stdout).into_owned();
        let names: Vec<&str> = local.lines().filter_map(|line| line.strip_prefix("refs/heads/")).collect();
        Ok(pick_merge_branch(hints, start_branch.as_deref(), origin_head.as_deref(), &names))
    }

    /// The branch recorded, in the repository config, as the one local
    /// branch `branch` was started from. Unchecked: the repository may
    /// have been downloaded with any value there. See
    /// [`single_config_value`].
    pub(crate) fn start_branch_of(&self, branch: &str) -> Result<Option<String>, String> {
        let key = format!("branch.{branch}.{START_BRANCH_KEY}");
        let output = self.run(&["config", "--local", "--get-all", &key], "config")?;
        // `git config --get-all` exits 1 when the key is not set.
        match output.status.code() {
            Some(0) => Ok(single_config_value(&output.stdout)),
            Some(1) => Ok(None),
            _ => Err(self.failure("config", &output)),
        }
    }

    /// The files in this folder a commit would pick up as the session's
    /// work, relative to the folder, sorted. Untracked files at
    /// `agent_config` paths are left out: they are the agent config
    /// Automatic writes into every checkout, and a project that does not
    /// ignore them always has them. Tracked changes there still count, since
    /// a commit would include them. Untracked files are listed one by one,
    /// so a folder holding only agent config adds nothing.
    pub(crate) fn uncommitted_paths(&self, agent_config: &[String]) -> Result<Vec<String>, String> {
        let excluded = exclude_pathspecs(agent_config);
        let mut outside = STATUS_ARGS.to_vec();
        // Without rename pairing, a staged rename names both of its
        // paths, as the Changes list does.
        outside.extend(["--no-renames", "--untracked-files=all", "--", "."]);
        outside.extend(excluded.iter().map(String::as_str));
        let mut paths = parse_status_paths(&self.run_ok(&outside, "status")?.stdout);
        if !agent_config.is_empty() {
            let included: Vec<String> = agent_config.iter().map(|p| format!(":(literal){p}")).collect();
            let mut tracked = STATUS_ARGS.to_vec();
            tracked.extend(["--no-renames", "--untracked-files=no", "--"]);
            tracked.extend(included.iter().map(String::as_str));
            paths.extend(parse_status_paths(&self.run_ok(&tracked, "status")?.stdout));
        }
        // `git status` names paths from the top of the repository. The
        // other reads name them from this folder, as the diff's
        // `--relative` does.
        let prefix = self.folder_prefix()?;
        let mut relative: Vec<String> = paths
            .into_iter()
            .map(|path| path.strip_prefix(prefix.as_str()).map(str::to_string).unwrap_or(path))
            .collect();
        relative.sort();
        relative.dedup();
        Ok(relative)
    }

    /// This folder's path inside the repository, with a trailing `/`.
    /// Empty at the top of the repository.
    fn folder_prefix(&self) -> Result<String, String> {
        let output = self.run_ok(&["rev-parse", "--show-prefix"], "rev-parse")?;
        Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches(['\n', '\r']).to_string())
    }

    /// The git blob hash of each file in `paths`, relative to this folder,
    /// in order. The repository's filters are not applied, so the hash is
    /// of the bytes on disk. Each path must be a regular file.
    pub(crate) fn hash_files(&self, paths: &[&str]) -> Result<Vec<String>, String> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut args = vec!["hash-object", "--no-filters", "--"];
        args.extend(paths);
        let output = self.run_ok(&args, "hash-object")?;
        let hashes: Vec<String> = String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect();
        if hashes.len() != paths.len() {
            return Err(format!(
                "git hash-object in {} returned {} hashes for {} files",
                self.dir.display(),
                hashes.len(),
                paths.len()
            ));
        }
        Ok(hashes)
    }

    /// The commits HEAD has that commit `start` does not, when `start` is
    /// still in HEAD's history. `None` when the repository no longer has
    /// `start`, or HEAD moved somewhere `start` is not an ancestor of, such
    /// as another branch.
    pub(crate) fn commits_since(&self, start: &str) -> Result<Option<u64>, String> {
        if !self.has_commit(start)? {
            return Ok(None);
        }
        let output = self.run(&["merge-base", "--is-ancestor", start, "HEAD"], "merge-base")?;
        // Exit 1 means "not an ancestor"; anything else is a failure.
        match output.status.code() {
            Some(0) => {}
            Some(1) => return Ok(None),
            _ => return Err(self.failure("merge-base", &output)),
        }
        let range = format!("{start}..HEAD");
        let output = self.run_ok(&["rev-list", "--count", &range], "rev-list")?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().parse().ok())
    }

    /// Whether the repository has local branch `name`, matched exactly:
    /// `rev-parse` would also take another ref whose name ends that way,
    /// such as the tag `refs/tags/refs/heads/<name>`.
    pub(crate) fn has_local_branch(&self, name: &str) -> Result<bool, String> {
        let local = format!("refs/heads/{}", name);
        let output = self.run_ok(&["for-each-ref", "--format=%(refname)", &local], "for-each-ref")?;
        // The pattern also matches refs below `local`, which git allows only
        // when `local` itself does not exist.
        Ok(String::from_utf8_lossy(&output.stdout).lines().any(|line| line == local))
    }

    /// Whether local branch `into` has every commit of local branch `branch`.
    pub(crate) fn is_merged_into(&self, branch: &str, into: &str) -> Result<bool, String> {
        let (branch, into) = (format!("refs/heads/{}", branch), format!("refs/heads/{}", into));
        let output = self.run(&["merge-base", "--is-ancestor", &branch, &into], "merge-base")?;
        // Exit 1 means "not an ancestor"; anything else is a failure.
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(self.failure("merge-base", &output)),
        }
    }

    /// Whether local branch `into` has `commit`, a full hash, in its
    /// history. False when the repository no longer has the commit.
    pub(crate) fn has_in_history(&self, commit: &str, into: &str) -> Result<bool, String> {
        if !self.has_commit(commit)? {
            return Ok(false);
        }
        let output = self.run(&["merge-base", "--is-ancestor", commit, &format!("refs/heads/{}", into)], "merge-base")?;
        // Exit 1 means "not an ancestor"; anything else is a failure.
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(self.failure("merge-base", &output)),
        }
    }

    /// Whether local branch `branch` had `commit`, a full hash, just before
    /// the second `at`, whatever became of its history since. `None` when the
    /// commit it was at then is gone. Its reflog must go back that far. Asks
    /// git by date, because [`Self::reflog`] leaves out commits that are gone.
    pub(crate) fn had_before(&self, branch: &str, commit: &str, at: DateTime<Utc>) -> Result<Option<bool>, String> {
        let name = format!("refs/heads/{}@{{{}}}", branch, at.timestamp() - 1);
        let output = self.run_ok(&["rev-parse", "--verify", &name], "rev-parse")?;
        let then = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !self.has_commit(&then)? {
            return Ok(None);
        }
        let output = self.run(&["merge-base", "--is-ancestor", checked_hash(commit)?, &then], "merge-base")?;
        // Exit 1 means "not an ancestor"; anything else is a failure.
        match output.status.code() {
            Some(0) => Ok(Some(true)),
            Some(1) => Ok(Some(false)),
            _ => Err(self.failure("merge-base", &output)),
        }
    }

    /// The commits HEAD has that local branch `main` does not.
    pub(crate) fn ahead_of(&self, main: &str) -> Result<Option<u64>, String> {
        let range = format!("refs/heads/{}..HEAD", main);
        let output = self.run_ok(&["rev-list", "--count", &range], "rev-list")?;
        Ok(String::from_utf8_lossy(&output.stdout).trim().parse().ok())
    }

    /// The entries in local branch `branch`'s reflog. A branch made by
    /// `git worktree add -b` has one; each commit, reset or rebase adds
    /// one. 0 when reflogs are off.
    pub(crate) fn reflog_entries(&self, branch: &str) -> Result<usize, String> {
        let reference = format!("refs/heads/{}", branch);
        let output = self.run_ok(&["log", "--walk-reflogs", "--format=%H", &reference, "--"], "log")?;
        Ok(String::from_utf8_lossy(&output.stdout).lines().filter(|l| !l.is_empty()).count())
    }

    /// Whether local branch `into` lacks any of `commits`, full hashes. An
    /// error when the repository no longer has one of them.
    pub(crate) fn has_commits_outside(&self, commits: &HashSet<&str>, into: &str) -> Result<bool, String> {
        let without = format!("^refs/heads/{}", into);
        let mut args = vec!["rev-list", "--max-count=1", &without];
        for commit in commits {
            args.push(checked_hash(commit)?);
        }
        args.push("--");
        Ok(!self.run_ok(&args, "rev-list")?.stdout.is_empty())
    }

    /// Local branch `branch`'s reflog, newest first. Empty when reflogs are
    /// off. Git drops entries after 90 days by default.
    pub(crate) fn reflog(&self, branch: &str) -> Result<Vec<ReflogEntry>, String> {
        let reference = format!("refs/heads/{}", branch);
        let args = [
            "log",
            "--walk-reflogs",
            "--no-show-signature",
            "--no-color",
            "--date=unix",
            "--format=%H%x00%gd%x00%gs%x00%s",
            &reference,
            "--",
        ];
        let output = self.run_ok(&args, "log")?;
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| ReflogEntry::parse(line).ok_or_else(|| format!("git log in {} gave a reflog entry Automatic cannot read", self.dir.display())))
            .collect()
    }

    /// `commit`, a full hash, and the commits of local branch `into` that
    /// have it in their history: each of them has all the work up to it.
    pub(crate) fn commits_on_the_way(&self, commit: &str, into: &str) -> Result<HashSet<String>, String> {
        let range = format!("{}..refs/heads/{}", checked_hash(commit)?, into);
        let after = self.run_ok(&["rev-list", "--ancestry-path", &range], "rev-list")?;
        let after = String::from_utf8_lossy(&after.stdout).into_owned();
        Ok(after.lines().chain([commit]).map(str::to_string).collect())
    }

    /// The branch checked out in this folder. `None` when HEAD is detached.
    /// Any other failure, such as a folder that is not a repository, is an
    /// error.
    pub(crate) fn current_branch(&self) -> Result<Option<String>, String> {
        let output = self.run(&["symbolic-ref", "--quiet", "--short", "HEAD"], "symbolic-ref")?;
        match output.status.code() {
            Some(0) => {
                let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
                Ok(Some(name).filter(|name| !name.is_empty()))
            }
            // `--quiet` exits 1 without a message when HEAD is detached.
            Some(1) => Ok(None),
            _ => Err(self.failure("symbolic-ref", &output)),
        }
    }

    /// Whether this folder is inside a git working tree.
    pub(crate) fn is_work_tree(&self) -> Result<bool, String> {
        let output = self.run(&["rev-parse", "--is-inside-work-tree"], "rev-parse")?;
        Ok(output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "true")
    }

    /// The commit HEAD points at. `None` in a repository with no commits.
    pub(crate) fn head_commit(&self) -> Result<Option<String>, String> {
        let output = self.run(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"], "rev-parse")?;
        Ok(output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|hash| is_commit_hash(hash)))
    }

    /// When the commit HEAD points at was made. `None` in a repository with
    /// no commits.
    pub(crate) fn head_commit_time(&self) -> Result<Option<chrono::DateTime<chrono::FixedOffset>>, String> {
        if self.head_commit()?.is_none() {
            return Ok(None);
        }
        let output = self.run_ok(&["log", "-1", "--no-show-signature", "--format=%cI", "HEAD", "--"], "log")?;
        Ok(chrono::DateTime::parse_from_rfc3339(String::from_utf8_lossy(&output.stdout).trim()).ok())
    }

    /// Whether `hash` names a commit this repository still has. `hash` must
    /// already be a full hash, so it cannot be read as an option.
    pub(crate) fn has_commit(&self, hash: &str) -> Result<bool, String> {
        if !is_commit_hash(hash) {
            return Ok(false);
        }
        let object = format!("{hash}^{{commit}}");
        Ok(self.run(&["cat-file", "-e", &object], "cat-file")?.status.success())
    }

    /// The newest commit both HEAD and local branch `main` have. `None`
    /// when they share no history.
    pub(crate) fn merge_base_with(&self, main: &str) -> Result<Option<String>, String> {
        let local = format!("refs/heads/{}", main);
        let output = self.run(&["merge-base", &local, "HEAD"], "merge-base")?;
        // `git merge-base` exits 1 when there is no common ancestor.
        if output.status.code() == Some(1) {
            return Ok(None);
        }
        if !output.status.success() {
            return Err(self.failure("merge-base", &output));
        }
        Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|hash| is_commit_hash(hash)))
    }

    /// `git diff --numstat -z` from commit `base` to the working tree, for
    /// tracked files. Untracked files are not included.
    pub(crate) fn diff_numstat(&self, base: &str) -> Result<Vec<u8>, String> {
        let base = checked_hash(base)?;
        let mut args = vec!["diff", "--numstat", "-z"];
        args.extend(DIFF_ARGS);
        args.extend([base, "--"]);
        Ok(self.run_ok(&args, "diff")?.stdout)
    }

    /// `git diff --name-status -z` from commit `base` to the working tree.
    pub(crate) fn diff_name_status(&self, base: &str) -> Result<Vec<u8>, String> {
        let base = checked_hash(base)?;
        let mut args = vec!["diff", "--name-status", "-z"];
        args.extend(DIFF_ARGS);
        args.extend([base, "--"]);
        Ok(self.run_ok(&args, "diff")?.stdout)
    }

    /// `git diff --name-only -z` from commit `base` to the working tree:
    /// the tracked files with changes not in `base`, staged or not.
    pub(crate) fn diff_name_only(&self, base: &str) -> Result<Vec<u8>, String> {
        let base = checked_hash(base)?;
        let mut args = vec!["diff", "--name-only", "-z"];
        args.extend(DIFF_ARGS);
        args.extend([base, "--"]);
        Ok(self.run_ok(&args, "diff")?.stdout)
    }

    /// The unified patch for one tracked `path`, from commit `base` to the
    /// working tree. `path` is matched literally, never as a pattern.
    pub(crate) fn diff_patch(&self, base: &str, path: &str) -> Result<Vec<u8>, String> {
        let base = checked_hash(base)?;
        let literal = format!(":(literal){path}");
        let mut args = vec!["diff", "-U3"];
        args.extend(DIFF_ARGS);
        args.extend([base, "--", literal.as_str()]);
        Ok(self.run_ok(&args, "diff")?.stdout)
    }

    /// The untracked files in this folder, one by one, leaving out paths
    /// under `excluded` (the agent config Automatic writes). Ignored files
    /// are not listed.
    pub(crate) fn untracked_files(&self, excluded: &[String]) -> Result<Vec<u8>, String> {
        let excluded = exclude_pathspecs(excluded);
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--", "."];
        args.extend(excluded.iter().map(String::as_str));
        Ok(self.run_ok(&args, "ls-files")?.stdout)
    }
}

/// One move of a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReflogEntry {
    /// The commit the branch moved to.
    pub commit: String,
    pub at: DateTime<Utc>,
    /// What moved it, such as `merge session/x: Fast-forward`.
    pub subject: String,
    /// The first line of `commit`'s message.
    pub commit_subject: String,
}

impl ReflogEntry {
    /// A line of [`GuardedGit::reflog`]'s format. The second field is the
    /// entry's name, `main@{<seconds>}`.
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.splitn(4, '\0');
        let (commit, name, subject, commit_subject) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        let seconds = name.rsplit_once("@{")?.1.strip_suffix('}')?.parse().ok()?;
        Some(Self {
            commit: commit.to_string(),
            at: DateTime::from_timestamp(seconds, 0)?,
            subject: subject.to_string(),
            commit_subject: commit_subject.to_string(),
        })
    }
}

/// The paths in `git status --porcelain=v2 -z` output: changed, staged,
/// conflicted and untracked entries. A rename or copy gives its new path.
/// Paths are as git prints them, from the top of the repository.
fn parse_status_paths(output: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(output);
    let mut records = text.split('\0').filter(|r| !r.is_empty());
    let mut paths = Vec::new();
    while let Some(record) = records.next() {
        // Fields before the path: `1` has 8, `2` has 9, `u` has 10.
        let path = match record.as_bytes().first() {
            Some(b'1') => record.splitn(9, ' ').nth(8),
            Some(b'2') => {
                let path = record.splitn(10, ' ').nth(9);
                // The original path follows as its own record.
                records.next();
                path
            }
            Some(b'u') => record.splitn(11, ' ').nth(10),
            Some(b'?') => record.strip_prefix("? "),
            // Headers, and `!` (ignored), which is not a change.
            _ => None,
        };
        if let Some(path) = path.filter(|p| !p.is_empty()) {
            paths.push(path.to_string());
        }
    }
    paths
}

/// `:(exclude,literal)` pathspecs for `paths`.
fn exclude_pathspecs(paths: &[String]) -> Vec<String> {
    paths.iter().map(|p| format!(":(exclude,literal){p}")).collect()
}

/// A full SHA-1 or SHA-256 commit hash in lower-case hex. Anything else is
/// refused before it reaches git, so a stored value cannot be read as an
/// option or a revision expression.
pub(crate) fn is_commit_hash(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn checked_hash(value: &str) -> Result<&str, String> {
    if is_commit_hash(value) {
        Ok(value)
    } else {
        Err(format!("'{}' is not a commit hash", value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_full_lower_case_hashes_are_commit_hashes() {
        assert!(is_commit_hash(&"a".repeat(40)));
        assert!(is_commit_hash(&"0123456789abcdef".repeat(4)));
        assert!(!is_commit_hash(&"A".repeat(40)));
        assert!(!is_commit_hash("HEAD"));
        assert!(!is_commit_hash("--output=/tmp/x"));
        assert!(!is_commit_hash(&"a".repeat(39)));
        assert!(checked_hash("main").is_err());
    }

    #[test]
    fn status_paths_name_each_entry_once() {
        let h = "a".repeat(40);
        let output = format!(
            "# branch.oid {h}\0\
1 .M N... 100644 100644 100644 {h} {h} src/a b.rs\0\
2 R. N... 100644 100644 100644 {h} {h} R100 new.rs\0old.rs\0\
u UU N... 100644 100644 100644 100644 {h} {h} {h} both.rs\0\
? notes/new file.md\0\
! ignored.log\0"
        );
        assert_eq!(
            parse_status_paths(output.as_bytes()),
            vec!["src/a b.rs", "new.rs", "both.rs", "notes/new file.md"]
        );
        assert!(parse_status_paths(b"").is_empty());
    }

    fn git(dir: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    }

    const PURPOSE: &str = "test the branch read";

    #[test]
    fn current_branch_names_the_branch_and_none_when_detached() {
        let Some(install) = crate::core::git_guard::git_install() else { return };
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        git(&root, &["init", "-q", "-b", "trunk"]);
        std::fs::write(root.join("a.txt"), "a\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "first"]);
        let repo = GuardedGit::open(install, &root, PURPOSE).unwrap();
        assert_eq!(repo.current_branch().unwrap().as_deref(), Some("trunk"));
        git(&root, &["checkout", "-q", "--detach"]);
        assert_eq!(repo.current_branch().unwrap(), None, "a detached HEAD has no branch");
    }

    #[test]
    fn current_branch_fails_outside_a_repository() {
        let Some(install) = crate::core::git_guard::git_install() else { return };
        let dir = tempfile::tempdir().unwrap();
        let folder = std::fs::canonicalize(dir.path()).unwrap();
        git(&folder, &["init", "-q", "-b", "trunk"]);
        let opened = GuardedGit::open(install, &folder, PURPOSE).unwrap();
        // The folder stops being a repository after it was opened.
        std::fs::remove_dir_all(folder.join(".git")).unwrap();
        let err = opened.current_branch().unwrap_err();
        assert!(err.contains("symbolic-ref"), "{}", err);
    }
}
