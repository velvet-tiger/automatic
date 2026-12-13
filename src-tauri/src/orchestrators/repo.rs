//! Git for review and merge, in a project's main checkout or a worker's
//! worktree.
//!
//! Every call goes through [`git_guard`]: the repository's filters are
//! blanked, and commands that make commits (merge, rebase) run with hooks
//! and signing off. Nothing here pushes, force-updates or deletes a branch.
//! Branches are always named by their full `refs/heads/` ref, so a name can
//! never be read as an option.
//!
//! [`git_guard`]: crate::core::git_guard

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use crate::core::git_guard::{
    check_git_merge_tree, check_git_merges, git_install, isolated_git_command, merge_command, read_checked_repo_config,
    GitInstall, RepoConfig,
};
use crate::core::remote_sources::run_git_limited;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "let an orchestrator review and merge work";
/// The limit on one local git command.
const GIT_LIMIT: Duration = Duration::from_secs(120);

/// One repository folder, with its config checked once.
pub struct Repo {
    install: &'static GitInstall,
    dir: PathBuf,
    config: RepoConfig,
}

/// What a rebase did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rebased {
    /// The branch now sits on the target. Its new head.
    Done { head: String },
    /// It conflicted and was aborted, so the branch is as it was.
    Conflict,
}

/// A branch name safe to put in a ref: no leading `-`, no spaces, no `..`,
/// no control characters.
pub fn check_branch(name: &str) -> Result<(), String> {
    let bad = name.is_empty()
        || name.starts_with('-')
        || name.contains("..")
        || name.chars().any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c));
    if bad {
        return Err(format!("'{}' is not a branch name Automatic will use", name));
    }
    Ok(())
}

/// A full commit hash, SHA-1 or SHA-256, in lower case.
fn check_commit(hash: &str) -> Result<(), String> {
    let hex = hash.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    if !hex || (hash.len() != 40 && hash.len() != 64) {
        return Err(format!("'{}' is not a full commit hash", hash));
    }
    Ok(())
}

fn branch_ref(name: &str) -> Result<String, String> {
    check_branch(name)?;
    Ok(format!("refs/heads/{}", name))
}

impl Repo {
    /// Open the repository at `dir` and check git can protect it.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let install = git_install().ok_or("Git is not installed")?;
        let config = read_checked_repo_config(install, dir, PURPOSE)?;
        Ok(Self { install, dir: dir.to_path_buf(), config })
    }

    fn run(&self, args: &[&str], what: &str) -> Result<Output, String> {
        let mut command = isolated_git_command(self.install, &self.dir, &self.config)?;
        command.args(args);
        run_git_limited(&mut command, GIT_LIMIT, what, &self.dir.display().to_string())
    }

    /// Run a command that merges: hooks, signing, signature checks and
    /// custom merge drivers off.
    fn run_merging(&self, args: &[&str], what: &str) -> Result<Output, String> {
        check_git_merges(&self.config, self.install.version, PURPOSE)?;
        let mut command = merge_command(self.install, &self.dir, &self.config)?;
        command.args(args);
        run_git_limited(&mut command, GIT_LIMIT, what, &self.dir.display().to_string())
    }

    fn checked(&self, output: Output, what: &str) -> Result<String, String> {
        if !output.status.success() {
            return Err(format!(
                "git {} failed in {}: {}",
                what,
                self.dir.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// The repository's common git folder (the main checkout's `.git`),
    /// as an absolute, canonical path, read from git itself.
    pub fn common_dir(&self) -> Result<PathBuf, String> {
        let output = self.run(&["rev-parse", "--path-format=absolute", "--git-common-dir"], "rev-parse")?;
        let text = self.checked(output, "rev-parse")?;
        std::fs::canonicalize(&text).map_err(|e| format!("Could not find {}: {}", text, e))
    }

    /// The full hash of `HEAD`.
    pub fn head(&self) -> Result<String, String> {
        let output = self.run(&["rev-parse", "--verify", "HEAD"], "rev-parse")?;
        self.checked(output, "rev-parse")
    }

    /// The full hash of branch `name`.
    pub fn branch_head(&self, name: &str) -> Result<String, String> {
        let reference = branch_ref(name)?;
        let output = self.run(&["rev-parse", "--verify", &reference], "rev-parse")?;
        self.checked(output, "rev-parse")
    }

    /// The branch checked out here, or `None` for a detached `HEAD`.
    pub fn current_branch(&self) -> Result<Option<String>, String> {
        let output = self.run(&["symbolic-ref", "--quiet", "--short", "HEAD"], "symbolic-ref")?;
        Ok(output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string()))
    }

    /// Whether commit `ancestor` is in branch `branch`'s history.
    pub fn contains(&self, branch: &str, ancestor: &str) -> Result<bool, String> {
        let reference = branch_ref(branch)?;
        let output = self.run(&["merge-base", "--is-ancestor", ancestor, &reference], "merge-base")?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(format!("git merge-base failed in {}: {}", self.dir.display(), String::from_utf8_lossy(&output.stderr).trim())),
        }
    }

    /// Changed tracked files. Untracked files do not count: the agent config
    /// Automatic writes into every checkout is often untracked.
    pub fn tracked_changes(&self) -> Result<usize, String> {
        let output = self.run(&["status", "--porcelain", "-z", "--untracked-files=no", "--ignore-submodules=all"], "status")?;
        let text = self.checked(output, "status")?;
        Ok(text.split('\0').filter(|e| !e.trim().is_empty()).count())
    }

    /// The files merging `branch` into `target` would conflict in. Empty
    /// when it merges cleanly. Touches no checkout.
    pub fn conflicts(&self, target: &str, branch: &str) -> Result<Vec<String>, String> {
        check_git_merge_tree(self.install.version, PURPOSE)?;
        let (target, branch) = (branch_ref(target)?, branch_ref(branch)?);
        let output = self.run_merging(&["merge-tree", "--write-tree", "--name-only", "--no-messages", &target, &branch], "merge-tree")?;
        self.conflict_files(output)
    }

    /// The files merging `commit` (a full hash) into `target` would
    /// conflict in. Empty when it merges cleanly. Touches no checkout.
    pub fn conflicts_with_commit(&self, target: &str, commit: &str) -> Result<Vec<String>, String> {
        check_commit(commit)?;
        check_git_merge_tree(self.install.version, PURPOSE)?;
        let target = branch_ref(target)?;
        let output = self.run_merging(&["merge-tree", "--write-tree", "--name-only", "--no-messages", &target, commit], "merge-tree")?;
        self.conflict_files(output)
    }

    fn conflict_files(&self, output: Output) -> Result<Vec<String>, String> {
        match output.status.code() {
            Some(0) => Ok(Vec::new()),
            // The first line is the tree; the rest name the conflicted files.
            Some(1) => Ok(String::from_utf8_lossy(&output.stdout).lines().skip(1).filter(|l| !l.is_empty()).map(str::to_string).collect()),
            _ => Err(format!("git merge-tree failed in {}: {}", self.dir.display(), String::from_utf8_lossy(&output.stderr).trim())),
        }
    }

    /// Merge exactly `commit` (a full hash, the one the checks and review
    /// saw) into the branch checked out here, with a merge commit and
    /// `message`. Merging the hash, not the branch name, means a commit
    /// that lands on the branch after the checks is never merged with it.
    /// A failed merge is aborted, so the checkout is left as it was.
    /// Returns the new head, after checking its second parent is `commit`.
    pub fn merge_commit(&self, commit: &str, message: &str) -> Result<String, String> {
        check_commit(commit)?;
        let output = self.run_merging(&["merge", "--no-ff", "--no-edit", "-m", message, commit], "merge")?;
        if !output.status.success() {
            // Best effort: a merge that stopped before changing anything has
            // nothing to abort.
            let _ = self.run_merging(&["merge", "--abort"], "merge --abort");
            return Err(format!("git merge failed in {}: {}", self.dir.display(), String::from_utf8_lossy(&output.stderr).trim()));
        }
        let parent = self.run(&["rev-parse", "--verify", "HEAD^2"], "rev-parse")?;
        let parent = self.checked(parent, "rev-parse")?;
        if parent != commit {
            return Err(format!(
                "The merge in {} did not merge the checked commit. Look at the main checkout before merging again.",
                self.dir.display()
            ));
        }
        self.head()
    }

    /// The commit where `a` and `b` last shared history.
    pub fn merge_base(&self, a: &str, b: &str) -> Result<String, String> {
        let output = self.run(&["merge-base", a, b], "merge-base")?;
        self.checked(output, "merge-base")
    }

    /// An identity for the change from `base` to `head` that ignores where
    /// it sits: the diff with its `index` lines and hunk headers left out,
    /// hashed. A clean rebase keeps it; any changed line changes it. Like
    /// `git patch-id`, without a second process.
    pub fn change_id(&self, base: &str, head: &str) -> Result<String, String> {
        let output = self.run(&["diff", "--no-ext-diff", "--no-textconv", "--no-color", base, head], "diff")?;
        if !output.status.success() {
            return Err(format!("git diff failed in {}: {}", self.dir.display(), String::from_utf8_lossy(&output.stderr).trim()));
        }
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        for line in output.stdout.split(|b| *b == b'\n') {
            if line.starts_with(b"index ") || line.starts_with(b"@@") {
                continue;
            }
            hash.update(line);
            hash.update(b"\n");
        }
        Ok(hex::encode(hash.finalize()))
    }

    /// Rebase the branch checked out here onto `onto`. A conflict is
    /// aborted, so the branch is left as it was.
    pub fn rebase(&self, onto: &str) -> Result<Rebased, String> {
        let reference = branch_ref(onto)?;
        let output = self.run_merging(&["rebase", &reference], "rebase")?;
        if output.status.success() {
            return Ok(Rebased::Done { head: self.head()? });
        }
        let aborted = self.run_merging(&["rebase", "--abort"], "rebase --abort")?;
        if !aborted.status.success() {
            return Err(format!(
                "A rebase in {} stopped and could not be undone: {}",
                self.dir.display(),
                String::from_utf8_lossy(&aborted.stderr).trim()
            ));
        }
        Ok(Rebased::Conflict)
    }

    /// The change `branch` makes against `target`: a summary of files, then
    /// the diff, cut at `limit` bytes.
    pub fn diff(&self, target: &str, branch: &str, limit: usize) -> Result<String, String> {
        let range = format!("{}...{}", branch_ref(target)?, branch_ref(branch)?);
        let stat = self.run(&["diff", "--no-ext-diff", "--no-textconv", "--stat", &range], "diff --stat")?;
        let stat = self.checked(stat, "diff --stat")?;
        let diff = self.run(&["diff", "--no-ext-diff", "--no-textconv", &range], "diff")?;
        let mut diff = self.checked(diff, "diff")?;
        if diff.len() > limit {
            let mut cut = limit;
            while !diff.is_char_boundary(cut) {
                cut -= 1;
            }
            diff.truncate(cut);
            diff.push_str(&format!("\n… (cut at {} bytes; read the files in the worktree for the rest)", limit));
        }
        Ok(format!("{}\n\n{}", stat, diff))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("git");
        assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// A main checkout on `main` with one commit, and a worktree on branch
    /// `work` beside it. Returns (temp dir, main checkout, worktree).
    pub fn repo_with_worktree() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        let main = root.join("app");
        std::fs::create_dir_all(&main).unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        std::fs::write(main.join("a.txt"), "one\n").unwrap();
        git(&main, &["add", "a.txt"]);
        git(&main, &["commit", "-q", "-m", "init"]);
        git(&main, &["worktree", "add", "-q", "-b", "work", "../wt"]);
        (tmp, main, root.join("wt"))
    }

    pub fn commit(dir: &Path, file: &str, text: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        git(dir, &["add", file]);
        git(dir, &["commit", "-q", "-m", file]);
    }

    #[test]
    fn branch_names_that_could_be_options_are_refused() {
        for bad in ["-x", "a b", "a..b", "a:b", ""] {
            assert!(check_branch(bad).is_err(), "{}", bad);
        }
        assert!(check_branch("session/20261212-ab12").is_ok());
    }

    #[test]
    fn merges_diffs_and_finds_conflicts_without_touching_the_checkout() {
        if git_install().is_none() {
            return;
        }
        let (_tmp, main, wt) = repo_with_worktree();
        commit(&wt, "b.txt", "two\n");
        let repo = Repo::open(&main).unwrap();
        assert_eq!(repo.current_branch().unwrap().as_deref(), Some("main"));
        assert!(repo.conflicts("main", "work").unwrap().is_empty());
        let diff = repo.diff("main", "work", 10_000).unwrap();
        assert!(diff.contains("b.txt"), "{}", diff);
        let cut = repo.diff("main", "work", 10).unwrap();
        assert!(cut.contains("cut at 10 bytes"), "{}", cut);

        let head = repo.branch_head("work").unwrap();
        assert!(!repo.contains("main", &head).unwrap());
        // A commit that lands after the checks is not merged with them.
        commit(&wt, "late.txt", "late\n");
        // Conflicts are worked out for the hash, not the branch's tip.
        commit(&main, "late.txt", "main\n");
        assert_eq!(repo.conflicts("main", "work").unwrap(), vec!["late.txt".to_string()]);
        assert!(repo.conflicts_with_commit("main", &head).unwrap().is_empty());
        git(&main, &["reset", "-q", "--hard", "HEAD~1"]);
        repo.merge_commit(&head, "Merge work").unwrap();
        assert!(repo.contains("main", &head).unwrap());
        assert!(!main.join("late.txt").exists(), "only the checked commit was merged");
        assert!(repo.merge_commit("work", "x").is_err(), "a branch name is not a commit hash");
        assert_eq!(repo.tracked_changes().unwrap(), 0);
    }

    #[test]
    fn a_malicious_merge_driver_never_runs() {
        if git_install().is_none() {
            return;
        }
        let (tmp, main, wt) = repo_with_worktree();
        let marker = tmp.path().join("pwned");
        git(&main, &["config", "merge.evil.driver", &format!("touch {}", marker.display())]);
        std::fs::write(main.join(".gitattributes"), "*.txt merge=evil\n").unwrap();
        git(&main, &["add", ".gitattributes"]);
        git(&main, &["commit", "-q", "-m", "attributes"]);
        commit(&main, "a.txt", "main\n");
        commit(&wt, "a.txt", "work\n");
        let repo = Repo::open(&main).unwrap();
        // The driver is made to fail, so git reports a conflict.
        assert_eq!(repo.conflicts("main", "work").unwrap(), vec!["a.txt".to_string()]);
        let head = repo.branch_head("work").unwrap();
        assert!(repo.merge_commit(&head, "Merge work").is_err());
        assert!(Repo::open(&wt).unwrap().rebase("main").is_ok());
        assert!(!marker.exists(), "the repository's merge driver ran");
        assert_eq!(repo.tracked_changes().unwrap(), 0, "the failed merge was aborted");
    }

    #[test]
    fn a_clean_rebase_keeps_the_change_id_and_an_edit_changes_it() {
        if git_install().is_none() {
            return;
        }
        let (_tmp, main, wt) = repo_with_worktree();
        commit(&wt, "b.txt", "work\n");
        let worktree = Repo::open(&wt).unwrap();
        let before = worktree.change_id(&worktree.merge_base("HEAD", "refs/heads/main").unwrap(), "HEAD").unwrap();
        commit(&main, "c.txt", "elsewhere\n");
        assert!(matches!(worktree.rebase("main").unwrap(), Rebased::Done { .. }));
        let after = worktree.change_id("refs/heads/main", "HEAD").unwrap();
        assert_eq!(before, after);
        commit(&wt, "b.txt", "changed\n");
        assert_ne!(worktree.change_id("refs/heads/main", "HEAD").unwrap(), before);
    }

    #[test]
    fn a_conflicting_rebase_is_aborted() {
        if git_install().is_none() {
            return;
        }
        let (_tmp, main, wt) = repo_with_worktree();
        commit(&main, "a.txt", "main\n");
        commit(&wt, "a.txt", "work\n");
        let repo = Repo::open(&main).unwrap();
        assert_eq!(repo.conflicts("main", "work").unwrap(), vec!["a.txt".to_string()]);
        let worktree = Repo::open(&wt).unwrap();
        let before = worktree.head().unwrap();
        assert_eq!(worktree.rebase("main").unwrap(), Rebased::Conflict);
        assert_eq!(worktree.head().unwrap(), before, "the branch is as it was");
        assert_eq!(worktree.tracked_changes().unwrap(), 0);
    }
}
