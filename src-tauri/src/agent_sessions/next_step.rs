//! The Next Step bar: what a session's work needs next, read from git.
//!
//! When a turn ends, the panel asks for the state of the folder the work
//! is in. That is the worktree Automatic made for the session, else a
//! worktree the agent made during the session, else the session folder.
//! The state picks the bar's buttons: commit, merge, delete the worktree,
//! or archive the chat. A worktree whose branch never moved gets a quiet
//! note instead, since the work in it has not started. A session whose
//! worktree and branch have both been removed is finished, and gets a
//! quiet note that offers to archive the chat.
//!
//! Read-only. Every git call goes through [`git_guard`], because the
//! repository can be one the user downloaded. Deciding the state is pure
//! ([`classify`], [`new_worktrees`]), so tests reach it without git.
//!
//! [`git_guard`]: crate::core::git_guard

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use serde::Serialize;

use crate::agent_sessions::transcript::SessionRecord;
use crate::core::git_activity::{count_status_entries, read_git_activity, GitActivity};
use crate::core::git_guard::{
    check_git_reads_repo_config, check_git_supports, git_command, git_install, parse_repo_config, GitInstall,
    RepoConfig, REPO_CONFIG_ARGS,
};
use crate::core::remote_sources::run_git_limited;
use crate::core::Project;

/// A local read. A repository slower than this shows no bar.
const GIT_READ_LIMIT: Duration = Duration::from_secs(20);
/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "see what a session needs next";
/// Branches taken as the merge target, in order, after `origin/HEAD`.
const MAIN_NAMES: [&str; 2] = ["main", "master"];
/// Characters of the commit hash the bar shows.
const SHORT_HASH: usize = 8;
/// The start of each `git status` read. Submodules are left out, as the
/// project Summary leaves them out.
const STATUS_ARGS: [&str; 4] = ["status", "--porcelain=v2", "-z", "--ignore-submodules=all"];

/// Where the session's work stands. Picks the bar's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NextStepState {
    /// Files changed and not committed.
    Uncommitted,
    /// Committed on a branch, with commits main does not have.
    Unmerged,
    /// On a branch in a worktree that had commits of its own, and main
    /// already has every one.
    Merged,
    /// On a branch in a worktree that has not moved since it was made.
    /// Read from the branch's reflog, so a branch with no reflog counts.
    Untouched,
    /// The worktree Automatic made for the session, and its branch, have
    /// both been removed. The chat can be archived.
    Finished,
    /// Nothing to commit or merge.
    Clean,
    /// No bar: not a repository, no commits, a detached HEAD, or no main
    /// branch to compare with.
    None,
}

/// The state, and what the bar's header and messages name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextStep {
    pub state: NextStepState,
    /// The folder the state was read in.
    pub folder: String,
    /// `folder` is a worktree, not the session folder.
    pub in_worktree: bool,
    pub branch: Option<String>,
    /// The branch work merges into. `None` when there is none to find.
    pub main_branch: Option<String>,
    pub uncommitted_files: usize,
    /// Commits on `branch` that `main_branch` does not have.
    pub ahead_of_main: Option<u64>,
    /// The start of the HEAD commit's hash.
    pub head: Option<String>,
}

impl NextStep {
    fn none(folder: &Path, in_worktree: bool) -> Self {
        Self {
            state: NextStepState::None,
            folder: folder.to_string_lossy().into_owned(),
            in_worktree,
            branch: None,
            main_branch: None,
            uncommitted_files: 0,
            ahead_of_main: None,
            head: None,
        }
    }
}

/// What [`classify`] decides from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts<'a> {
    pub has_commits: bool,
    pub uncommitted_files: usize,
    pub branch: Option<&'a str>,
    pub main_branch: Option<&'a str>,
    pub ahead_of_main: Option<u64>,
    pub in_worktree: bool,
    /// The branch moved after it was made: its reflog has more than the
    /// creation entry.
    pub branch_moved: bool,
}

/// The state for `facts`. Uncommitted files come first, so a branch with
/// both uncommitted files and unmerged commits asks for a commit.
pub fn classify(facts: &Facts) -> NextStepState {
    if facts.uncommitted_files > 0 {
        return NextStepState::Uncommitted;
    }
    if !facts.has_commits {
        return NextStepState::None;
    }
    let (Some(branch), Some(main)) = (facts.branch, facts.main_branch) else {
        return NextStepState::None;
    };
    if branch == main {
        return NextStepState::Clean;
    }
    match facts.ahead_of_main {
        Some(0) if facts.in_worktree && facts.branch_moved => NextStepState::Merged,
        Some(0) if facts.in_worktree => NextStepState::Untouched,
        Some(0) => NextStepState::Clean,
        Some(_) => NextStepState::Unmerged,
        None => NextStepState::None,
    }
}

/// The worktrees in `now` that were not in `at_start`. Both hold canonical
/// paths, as `linked_worktrees` returns them.
pub fn new_worktrees(at_start: &[String], now: &[PathBuf]) -> Vec<PathBuf> {
    now.iter()
        .filter(|path| !at_start.iter().any(|start| Path::new(start) == path.as_path()))
        .cloned()
        .collect()
}

/// The linked worktrees of the session folder, as strings for the record.
/// Empty when the folder is not a main checkout.
pub fn worktrees_now(folder: &Path) -> Vec<String> {
    crate::sync::linked_worktrees(folder)
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

/// What `record`'s session needs next. Blocks on git.
pub fn session_next_step(record: &SessionRecord) -> Result<NextStep, String> {
    let ident = crate::core::canonical_project_ident(&record.project)?;
    let project = crate::agent_sessions::rail::read_project(&ident)?;
    let session_folder = PathBuf::from(&record.folder);
    if let Some(branch) = &record.worktree_branch {
        if !session_folder.exists() {
            return removed_worktree_step(&session_folder, branch, &project);
        }
        return read_next_step(&session_folder, true, &project);
    }
    match newest_new_worktree(record, &session_folder, &project)? {
        Some(worktree) => read_next_step(&worktree, true, &project),
        None => read_next_step(&session_folder, false, &project),
    }
}

/// The worktree made since the session started with the latest HEAD
/// commit. `None` for a record saved before the snapshot existed, since
/// every worktree would look new.
fn newest_new_worktree(
    record: &SessionRecord,
    session_folder: &Path,
    project: &Project,
) -> Result<Option<PathBuf>, String> {
    let Some(at_start) = &record.worktrees_at_start else {
        return Ok(None);
    };
    let found = new_worktrees(at_start, &crate::sync::linked_worktrees(session_folder));
    if found.len() <= 1 {
        return Ok(found.into_iter().next());
    }
    let mut newest: Option<(Option<chrono::DateTime<chrono::FixedOffset>>, PathBuf)> = None;
    for worktree in found {
        let at = read_git_activity(&worktree, project)?
            .and_then(|a| a.commits.first().map(|c| c.timestamp.clone()))
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok());
        if newest.as_ref().is_none_or(|(best, _)| at >= *best) {
            newest = Some((at, worktree));
        }
    }
    Ok(newest.map(|(_, path)| path))
}

/// The state of a session whose worktree `folder` is gone. Finished when
/// `branch` is gone from the project's repository too. Otherwise no bar,
/// since the branch may still hold work that is not merged.
fn removed_worktree_step(folder: &Path, branch: &str, project: &Project) -> Result<NextStep, String> {
    let mut step = NextStep::none(folder, true);
    step.branch = Some(branch.to_string());
    let repo = Path::new(&project.directory);
    if !repo.is_dir() {
        return Ok(step);
    }
    let Some(install) = git_install() else {
        return Ok(step);
    };
    let git = GuardedGit::open(install, repo)?;
    if !git.has_local_branch(branch)? {
        step.state = NextStepState::Finished;
    }
    Ok(step)
}

/// The paths Automatic's managed `.gitignore` block ignores in `folder`,
/// relative to it. Read from the patterns the block is written from, which
/// are literal paths anchored at the root, so they hold no globs. The list
/// applies whether or not the project keeps the block.
fn agent_config_paths(folder: &Path, project: &Project) -> Vec<String> {
    crate::core::gitignore::project_patterns(folder, project)
        .iter()
        .map(|pattern| pattern.trim_start_matches('/').trim_end_matches('/').to_string())
        .filter(|path| !path.is_empty())
        .collect()
}

/// The state of `folder`.
fn read_next_step(folder: &Path, in_worktree: bool, project: &Project) -> Result<NextStep, String> {
    let Some(activity) = read_git_activity(folder, project)? else {
        return Ok(NextStep::none(folder, in_worktree));
    };
    let Some(install) = git_install() else {
        return Ok(NextStep::none(folder, in_worktree));
    };
    let git = GuardedGit::open(install, folder)?;
    let uncommitted_files = git.uncommitted_work(&agent_config_paths(folder, project))?;
    let main_branch = git.main_branch()?;
    let ahead_of_main = match (&main_branch, activity.repo.has_commits) {
        (Some(main), true) => git.ahead_of(main)?,
        _ => None,
    };
    // Only a worktree with nothing to merge needs to know whether its
    // branch ever moved, so the other states skip the extra git call.
    let branch_moved = match (&activity.repo.branch, ahead_of_main) {
        (Some(branch), Some(0)) if in_worktree => git.reflog_entries(branch)? > 1,
        _ => false,
    };
    Ok(next_step_from(
        folder,
        in_worktree,
        &activity,
        uncommitted_files,
        main_branch,
        ahead_of_main,
        branch_moved,
    ))
}

/// Combine what git reported into the reply.
fn next_step_from(
    folder: &Path,
    in_worktree: bool,
    activity: &GitActivity,
    uncommitted_files: usize,
    main_branch: Option<String>,
    ahead_of_main: Option<u64>,
    branch_moved: bool,
) -> NextStep {
    let repo = &activity.repo;
    let state = classify(&Facts {
        has_commits: repo.has_commits,
        uncommitted_files,
        branch: repo.branch.as_deref(),
        main_branch: main_branch.as_deref(),
        ahead_of_main,
        in_worktree,
        branch_moved,
    });
    NextStep {
        state,
        folder: folder.to_string_lossy().into_owned(),
        in_worktree,
        branch: repo.branch.clone(),
        main_branch,
        uncommitted_files,
        ahead_of_main,
        head: activity.commits.first().map(|c| c.hash.chars().take(SHORT_HASH).collect()),
    }
}

/// Git in one folder, with the repository's filters blanked.
struct GuardedGit<'a> {
    install: &'a GitInstall,
    dir: &'a Path,
    config: RepoConfig,
}

impl<'a> GuardedGit<'a> {
    /// Read the repository's config and refuse a git or config that could
    /// run another program.
    fn open(install: &'a GitInstall, dir: &'a Path) -> Result<Self, String> {
        check_git_reads_repo_config(install.version, PURPOSE)?;
        let unchecked = Self { install, dir, config: RepoConfig::default() };
        let output = unchecked.run(&REPO_CONFIG_ARGS, "config")?;
        // `git config --get-regexp` exits 1 when nothing matches.
        if !output.status.success() && output.status.code() != Some(1) {
            return Err(unchecked.failure("config", &output));
        }
        let config = parse_repo_config(&output.stdout);
        check_git_supports(&config, install.version, PURPOSE)?;
        Ok(Self { config, ..unchecked })
    }

    fn run(&self, args: &[&str], what: &str) -> Result<Output, String> {
        let mut command = git_command(self.install, self.dir, &self.config)?;
        command.args(args);
        run_git_limited(&mut command, GIT_READ_LIMIT, what, &self.dir.display().to_string())
    }

    fn failure(&self, what: &str, output: &Output) -> String {
        format!(
            "git {} failed in {}: {}",
            what,
            self.dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
    }

    /// The branch work merges into: the one `origin/HEAD` names, else
    /// `main`, else `master`, whichever exists locally first.
    fn main_branch(&self) -> Result<Option<String>, String> {
        let origin = self.run(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"], "symbolic-ref")?;
        let from_origin = origin
            .status
            .success()
            .then(|| String::from_utf8_lossy(&origin.stdout).trim().to_string())
            .and_then(|name| name.strip_prefix("origin/").map(str::to_string))
            .filter(|name| !name.is_empty());
        for name in from_origin.iter().map(String::as_str).chain(MAIN_NAMES) {
            if self.has_local_branch(name)? {
                return Ok(Some(name.to_string()));
            }
        }
        Ok(None)
    }

    /// The files in this folder a commit would pick up as the session's
    /// work. Untracked files at `agent_config` paths are left out: they are
    /// the agent config Automatic writes into every checkout, and a project
    /// that does not ignore them always has them. Tracked changes there
    /// still count, since a commit would include them. Untracked files are
    /// counted one by one, so a folder holding only agent config adds
    /// nothing.
    fn uncommitted_work(&self, agent_config: &[String]) -> Result<usize, String> {
        let excluded: Vec<String> = agent_config.iter().map(|p| format!(":(exclude,literal){p}")).collect();
        let mut outside = STATUS_ARGS.to_vec();
        outside.extend(["--untracked-files=all", "--", "."]);
        outside.extend(excluded.iter().map(String::as_str));
        let mut count = self.status_entries(&outside)?;
        if agent_config.is_empty() {
            return Ok(count);
        }
        let included: Vec<String> = agent_config.iter().map(|p| format!(":(literal){p}")).collect();
        let mut tracked = STATUS_ARGS.to_vec();
        tracked.extend(["--untracked-files=no", "--"]);
        tracked.extend(included.iter().map(String::as_str));
        count += self.status_entries(&tracked)?;
        Ok(count)
    }

    fn status_entries(&self, args: &[&str]) -> Result<usize, String> {
        let output = self.run(args, "status")?;
        if !output.status.success() {
            return Err(self.failure("status", &output));
        }
        Ok(count_status_entries(&output.stdout))
    }

    /// Whether the repository has local branch `name`.
    fn has_local_branch(&self, name: &str) -> Result<bool, String> {
        let local = format!("refs/heads/{}", name);
        Ok(self.run(&["rev-parse", "--verify", "--quiet", &local], "rev-parse")?.status.success())
    }

    /// The commits HEAD has that local branch `main` does not.
    fn ahead_of(&self, main: &str) -> Result<Option<u64>, String> {
        let range = format!("refs/heads/{}..HEAD", main);
        let output = self.run(&["rev-list", "--count", &range], "rev-list")?;
        if !output.status.success() {
            return Err(self.failure("rev-list", &output));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().parse().ok())
    }

    /// The entries in local branch `branch`'s reflog. A branch made by
    /// `git worktree add -b` has one; each commit, reset or rebase adds
    /// one. 0 when reflogs are off.
    fn reflog_entries(&self, branch: &str) -> Result<usize, String> {
        let reference = format!("refs/heads/{}", branch);
        let output = self.run(&["log", "--walk-reflogs", "--format=%H", &reference, "--"], "log")?;
        if !output.status.success() {
            return Err(self.failure("log", &output));
        }
        Ok(String::from_utf8_lossy(&output.stdout).lines().filter(|l| !l.is_empty()).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn facts() -> Facts<'static> {
        Facts {
            has_commits: true,
            uncommitted_files: 0,
            branch: Some("fix/scroll"),
            main_branch: Some("main"),
            ahead_of_main: Some(1),
            in_worktree: true,
            branch_moved: true,
        }
    }

    #[test]
    fn uncommitted_files_come_first() {
        let f = Facts { uncommitted_files: 3, ..facts() };
        assert_eq!(classify(&f), NextStepState::Uncommitted);
        let fresh = Facts { has_commits: false, uncommitted_files: 1, ..facts() };
        assert_eq!(classify(&fresh), NextStepState::Uncommitted);
    }

    #[test]
    fn a_branch_ahead_of_main_is_unmerged() {
        assert_eq!(classify(&facts()), NextStepState::Unmerged);
    }

    #[test]
    fn a_branch_main_already_has_is_merged_only_in_a_worktree() {
        assert_eq!(classify(&Facts { ahead_of_main: Some(0), ..facts() }), NextStepState::Merged);
        let in_folder = Facts { ahead_of_main: Some(0), in_worktree: false, ..facts() };
        assert_eq!(classify(&in_folder), NextStepState::Clean);
    }

    #[test]
    fn a_worktree_branch_that_never_moved_is_untouched() {
        let f = Facts { ahead_of_main: Some(0), branch_moved: false, ..facts() };
        assert_eq!(classify(&f), NextStepState::Untouched);
        // Outside a worktree there is nothing to delete, so it is clean.
        assert_eq!(classify(&Facts { in_worktree: false, ..f }), NextStepState::Clean);
    }

    #[test]
    fn main_itself_is_clean() {
        let f = Facts { branch: Some("main"), ahead_of_main: Some(0), in_worktree: false, ..facts() };
        assert_eq!(classify(&f), NextStepState::Clean);
    }

    #[test]
    fn no_bar_without_commits_branch_or_main() {
        assert_eq!(classify(&Facts { has_commits: false, ..facts() }), NextStepState::None);
        assert_eq!(classify(&Facts { branch: None, ..facts() }), NextStepState::None);
        assert_eq!(classify(&Facts { main_branch: None, ..facts() }), NextStepState::None);
        assert_eq!(classify(&Facts { ahead_of_main: None, ..facts() }), NextStepState::None);
    }

    #[test]
    fn only_worktrees_missing_from_the_snapshot_are_new() {
        let at_start = vec!["/repo/.claude/worktrees/old".to_string()];
        let now = vec![PathBuf::from("/repo/.claude/worktrees/old"), PathBuf::from("/repo/.claude/worktrees/new")];
        assert_eq!(new_worktrees(&at_start, &now), vec![PathBuf::from("/repo/.claude/worktrees/new")]);
        assert!(new_worktrees(&at_start, &now[..1]).is_empty());
    }

    // ── Against real repositories ──

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    }

    fn project(dir: &Path) -> Project {
        Project { name: "demo".into(), directory: dir.to_string_lossy().into_owned(), ..Default::default() }
    }

    /// A repository on `main` with one commit, as a canonical path.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap().join("app");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "a").unwrap();
        // Worktrees sit inside the checkout, as Claude Code puts them, and
        // the project ignores them, as Automatic's managed block does.
        std::fs::write(root.join(".gitignore"), ".claude/\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "init"]);
        (tmp, root)
    }

    fn worktree(root: &Path, branch: &str) -> PathBuf {
        let folder = root.join(".claude/worktrees").join(branch.replace('/', "-"));
        git(root, &["worktree", "add", "-q", "-b", branch, &folder.to_string_lossy()]);
        std::fs::canonicalize(folder).unwrap()
    }

    fn record(folder: &Path, at_start: Option<Vec<String>>) -> SessionRecord {
        let mut record = SessionRecord::new(
            "00000000-0000-4000-8000-000000000000",
            crate::agent_sessions::AgentKind::Claude,
            "demo",
            &folder.to_string_lossy(),
            &Default::default(),
            Default::default(),
            "2026-12-11T00:00:00Z",
        );
        record.worktrees_at_start = at_start;
        record
    }

    #[test]
    fn reads_each_state_in_a_worktree() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let wt = worktree(&root, "fix/scroll");

        let step = read_next_step(&wt, true, &p).unwrap();
        assert_eq!(step.state, NextStepState::Untouched);
        assert_eq!(step.main_branch.as_deref(), Some("main"));


        std::fs::write(wt.join("b.txt"), "b").unwrap();
        let step = read_next_step(&wt, true, &p).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 1));

        git(&wt, &["add", "."]);
        git(&wt, &["commit", "-q", "-m", "b"]);
        let step = read_next_step(&wt, true, &p).unwrap();
        assert_eq!((step.state, step.ahead_of_main), (NextStepState::Unmerged, Some(1)));
        assert_eq!(step.branch.as_deref(), Some("fix/scroll"));
        assert_eq!(step.head.as_ref().map(String::len), Some(SHORT_HASH));

        git(&root, &["merge", "-q", "--ff-only", "fix/scroll"]);
        let step = read_next_step(&wt, true, &p).unwrap();
        assert_eq!(step.state, NextStepState::Merged);
        assert_eq!(read_next_step(&root, false, &p).unwrap().state, NextStepState::Clean);
    }

    /// A project with Claude Code, whose config the repository does not
    /// ignore.
    fn claude_project(dir: &Path) -> Project {
        Project { agents: vec!["claude".into()], ..project(dir) }
    }

    /// A repository on `main` with one commit that ignores nothing, like a
    /// project without Automatic's managed `.gitignore` block.
    fn unignored_repo() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap().join("app");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "a").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "init"]);
        (tmp, root)
    }

    /// A worktree beside the checkout, so its own files are all it holds.
    fn plain_worktree(root: &Path, branch: &str) -> PathBuf {
        let folder = root.parent().unwrap().join(branch.replace('/', "-"));
        git(root, &["worktree", "add", "-q", "-b", branch, &folder.to_string_lossy()]);
        std::fs::canonicalize(folder).unwrap()
    }

    fn write_agent_config(dir: &Path) {
        std::fs::create_dir_all(dir.join(".claude/rules")).unwrap();
        std::fs::write(dir.join(".claude/rules/style.md"), "rule").unwrap();
        std::fs::write(dir.join(".claude/settings.json"), "{}").unwrap();
        std::fs::write(dir.join("CLAUDE.md"), "# Agent").unwrap();
        std::fs::write(dir.join(".mcp.json"), "{}").unwrap();
    }

    #[test]
    fn untracked_agent_config_is_not_work_to_commit() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = unignored_repo();
        let p = claude_project(&root);
        let wt = plain_worktree(&root, "fix/scroll");
        write_agent_config(&wt);
        let step = read_next_step(&wt, true, &p).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Untouched, 0));

        // Files beside the config still count, one by one, as does an agent
        // file for an agent the project does not use.
        std::fs::create_dir_all(wt.join("src")).unwrap();
        std::fs::write(wt.join("src/b.txt"), "b").unwrap();
        std::fs::write(wt.join("AGENTS.md"), "# Codex").unwrap();
        let step = read_next_step(&wt, true, &p).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 2));
    }

    #[test]
    fn a_detached_worktree_with_only_agent_config_has_no_bar() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = unignored_repo();
        let folder = root.parent().unwrap().join("detached");
        git(&root, &["worktree", "add", "-q", "--detach", &folder.to_string_lossy()]);
        let wt = std::fs::canonicalize(folder).unwrap();
        write_agent_config(&wt);
        let step = read_next_step(&wt, true, &claude_project(&root)).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::None, 0));
    }

    #[test]
    fn a_tracked_agent_config_change_still_counts() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = unignored_repo();
        std::fs::write(root.join("CLAUDE.md"), "# Agent").unwrap();
        git(&root, &["add", "CLAUDE.md"]);
        git(&root, &["commit", "-q", "-m", "agent"]);
        let p = claude_project(&root);
        assert_eq!(read_next_step(&root, false, &p).unwrap().uncommitted_files, 0);
        std::fs::write(root.join("CLAUDE.md"), "# Edited").unwrap();
        let step = read_next_step(&root, false, &p).unwrap();
        assert_eq!((step.state, step.uncommitted_files), (NextStepState::Uncommitted, 1));
    }

    #[test]
    fn main_moving_on_leaves_a_new_worktree_untouched() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let wt = worktree(&root, "fix/scroll");
        std::fs::write(root.join("m.txt"), "m").unwrap();
        git(&root, &["add", "m.txt"]);
        git(&root, &["commit", "-q", "-m", "m"]);
        assert_eq!(read_next_step(&wt, true, &p).unwrap().state, NextStepState::Untouched);
    }

    #[test]
    fn a_removed_worktree_is_finished_once_its_branch_is_gone() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let wt = worktree(&root, "session/one");
        git(&root, &["worktree", "remove", &wt.to_string_lossy()]);

        // The branch may still hold work, so there is no bar yet.
        let step = removed_worktree_step(&wt, "session/one", &p).unwrap();
        assert_eq!(step.state, NextStepState::None);

        git(&root, &["branch", "-d", "session/one"]);
        let step = removed_worktree_step(&wt, "session/one", &p).unwrap();
        assert_eq!((step.state, step.branch.as_deref()), (NextStepState::Finished, Some("session/one")));
    }

    #[test]
    fn a_folder_outside_a_repository_has_no_bar() {
        let tmp = tempfile::tempdir().unwrap();
        let step = read_next_step(tmp.path(), false, &project(tmp.path())).unwrap();
        assert_eq!(step.state, NextStepState::None);
    }

    #[test]
    fn master_is_the_main_branch_when_there_is_no_main() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        git(&root, &["branch", "-m", "main", "master"]);
        let step = read_next_step(&root, false, &project(&root)).unwrap();
        assert_eq!((step.state, step.main_branch.as_deref()), (NextStepState::Clean, Some("master")));
    }

    #[test]
    fn finds_the_worktree_the_agent_made_during_the_session() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let old = worktree(&root, "old");
        let at_start = worktrees_now(&root);
        assert_eq!(at_start, vec![old.to_string_lossy().into_owned()]);
        let made = worktree(&root, "fix/scroll");

        let found = newest_new_worktree(&record(&root, Some(at_start)), &root, &p).unwrap();
        assert_eq!(found, Some(made));
        // A record saved before the snapshot existed does not guess.
        assert_eq!(newest_new_worktree(&record(&root, None), &root, &p).unwrap(), None);
    }

    #[test]
    fn of_several_new_worktrees_the_one_with_the_latest_commit_wins() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, root) = repo();
        let p = project(&root);
        let first = worktree(&root, "first");
        let second = worktree(&root, "second");
        let later = |dir: &Path, date: &str| {
            std::fs::write(dir.join("c.txt"), date).unwrap();
            git(dir, &["add", "."]);
            let output = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
                .args(["commit", "-q", "-m", "c"])
                .env("GIT_COMMITTER_DATE", date)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(output.status.success());
        };
        later(&first, "2030-01-02T00:00:00Z");
        later(&second, "2030-01-01T00:00:00Z");
        let found = newest_new_worktree(&record(&root, Some(Vec::new())), &root, &p).unwrap();
        assert_eq!(found, Some(first));
    }
}
