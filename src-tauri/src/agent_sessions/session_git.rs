//! Direct git actions from an agent session: which checkout they run in,
//! whether it is trusted for git actions, and where "Merge to main" runs.
//!
//! A session in a worktree Automatic made for it acts on that worktree.
//! Any other session acts on the project folder. The worktree shares the
//! project's repository, so it may use the project folder's git trust, but
//! only while its own git fingerprint, worktree-scope settings included,
//! is exactly the one the user trusted there. Anything else needs the
//! worktree's own trust, through the usual trust notice.
//!
//! "Merge to main" runs in the folder where the main branch is checked
//! out, usually the project folder, with that folder's own git trust.
//!
//! The folders come from the saved session record and the project
//! registry, never from the page.

use std::path::{Path, PathBuf};

use crate::agent_sessions::transcript::SessionRecord;
use crate::agent_sessions::trust::TrustStore;
use crate::core::git_ops::write::integrate::{IntegrateAction, IntegrateOutcome, IntegratePreview};
use crate::core::git_ops::write::WriteRepo;
use crate::core::git_ops::GitRepo;

/// The checkout a git command acts on, and whose trust it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitCheckout {
    /// A folder that needs its own git trust: the project folder, or the
    /// folder the main branch is checked out in.
    Own(PathBuf),
    /// A worktree Automatic made for a session, in the repository of the
    /// project folder `project`.
    SessionWorktree { worktree: PathBuf, project: PathBuf },
}

impl GitCheckout {
    /// The checkout `record`'s direct git actions use. `project` is the
    /// project's folder from the registry. A session with a worktree
    /// Automatic made (its record names the worktree's branch) acts on
    /// it, as the Next Step bar reads it; any other session on `project`.
    pub fn for_session(record: &SessionRecord, project: &Path) -> Self {
        if record.worktree_branch.is_some() {
            Self::SessionWorktree {
                worktree: PathBuf::from(&record.folder),
                project: project.to_path_buf(),
            }
        } else {
            Self::Own(project.to_path_buf())
        }
    }

    /// The folder git runs in.
    pub fn dir(&self) -> &Path {
        match self {
            Self::Own(dir) => dir,
            Self::SessionWorktree { worktree, .. } => worktree,
        }
    }

    /// Whether git actions may run here when the repository's fingerprint
    /// is `fingerprint`. A folder needs its own git trust with exactly that
    /// fingerprint. A session worktree may instead use the project
    /// folder's, when that was recorded with exactly the same fingerprint
    /// and the two share one repository. Runs git only in that last case.
    pub fn git_trusted(&self, store: &TrustStore, fingerprint: &str) -> Result<bool, String> {
        match self {
            Self::Own(dir) => store.is_git_trusted(dir, fingerprint),
            Self::SessionWorktree { worktree, project } => {
                if store.is_git_trusted(worktree, fingerprint)? {
                    return Ok(true);
                }
                if !store.is_git_trusted(project, fingerprint)? {
                    return Ok(false);
                }
                shares_repository(worktree, project)
            }
        }
    }
}

/// Whether `worktree` is a linked worktree of the repository whose main
/// checkout is `project`: both use one common git folder, and the
/// worktree has a git folder of its own.
pub fn shares_repository(worktree: &Path, project: &Path) -> Result<bool, String> {
    let (Some(linked), Some(main)) = (GitRepo::open(worktree)?, GitRepo::open(project)?) else {
        return Ok(false);
    };
    let canonical = |p: &Path| std::fs::canonicalize(p).map_err(|e| format!("Could not find {}: {}", p.display(), e));
    let linked = linked.write_paths()?;
    let main = main.write_paths()?;
    let common = canonical(&linked.common_dir)?;
    Ok(common == canonical(&main.common_dir)? && canonical(&linked.git_dir)? != common)
}

/// Where merging a session's branch into the main branch runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeTarget {
    /// The session's branch.
    pub branch: String,
    /// The branch it merges into.
    pub main: String,
    /// The folder `main` is checked out in.
    pub folder: PathBuf,
}

/// Where merging the branch checked out in `session` into the main branch
/// would run: the folder the main branch is checked out in. Refused, with
/// a plain reason, when there is no branch, no main branch, nothing to
/// merge into, or no folder with the main branch checked out.
pub fn merge_target(session: &GitRepo) -> Result<MergeTarget, String> {
    let branches = session.branches()?;
    let branch = branches
        .current
        .clone()
        .ok_or_else(|| "HEAD is not on a branch here, so there is nothing to merge.".to_string())?;
    let main = branches
        .main_branch
        .clone()
        .ok_or_else(|| "This repository has no main branch to merge into.".to_string())?;
    if branch == main {
        return Err(format!("This session works on {main} itself, so there is nothing to merge."));
    }
    let folder = branches
        .local
        .iter()
        .find(|b| b.name == main)
        .and_then(|b| b.worktree.clone())
        .ok_or_else(|| {
            format!("{main} is not checked out in any folder. Switch the project folder to {main} first, or ask the agent instead.")
        })?;
    Ok(MergeTarget {
        branch,
        main,
        folder: PathBuf::from(folder),
    })
}

/// Why the main checkout `main_repo` cannot take the merge of `target`,
/// in words about that folder, or `None` when it can. Checked before the
/// engine's own checks, whose reasons speak of "your" changes.
fn main_checkout_blocked(main_repo: &GitRepo, target: &MergeTarget) -> Result<Option<String>, String> {
    let status = main_repo.status()?;
    if status.branch.as_deref() != Some(target.main.as_str()) {
        return Ok(Some(format!(
            "{} is no longer on {}. Look again before you merge.",
            target.folder.display(),
            target.main
        )));
    }
    if !status.staged.is_empty() || !status.unstaged.is_empty() || !status.conflicted.is_empty() {
        return Ok(Some(format!(
            "{} has changes that are not committed, so {} cannot take the merge. Commit or stash them there first, or ask the agent instead.",
            target.folder.display(),
            target.main
        )));
    }
    Ok(None)
}

/// What merging `target` would do, read in the main checkout `main_repo`.
/// `trusted` says whether that folder is trusted for git actions. A
/// reason it cannot run goes into the preview's `blocked`.
pub fn merge_preview(main_repo: &GitRepo, target: &MergeTarget, trusted: bool) -> Result<IntegratePreview, String> {
    let blocked = main_checkout_blocked(main_repo, target)?;
    let mut preview = main_repo.integrate_preview(IntegrateAction::Merge, &target.branch)?;
    if blocked.is_some() {
        preview.blocked = blocked;
    } else if !trusted && preview.blocked.is_none() {
        preview.blocked = Some(format!(
            "{} is not trusted for git actions. Trust it in the project's Git area first, or ask the agent instead.",
            target.folder.display()
        ));
    }
    Ok(preview)
}

/// Merge `target`'s branch, still at `branch_head`, into the main branch,
/// still at `main_head`, in the main checkout `writer` opened. Refused
/// with a plain reason when that folder is no longer on the main branch or
/// has uncommitted changes.
pub fn merge_into_main(
    writer: &WriteRepo<'_>,
    target: &MergeTarget,
    branch_head: &str,
    main_head: &str,
) -> Result<IntegrateOutcome, String> {
    if let Some(reason) = main_checkout_blocked(writer.repo(), target)? {
        return Err(reason);
    }
    writer.merge_branch(&target.branch, branch_head, main_head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::trust::settings_fingerprint;
    use crate::core::git_guard::git_available;
    use crate::core::git_ops::write::CancelFlag;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("run git");
        assert!(out.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A project folder on `main` with one commit, its own identity,
    /// signing off and worktree config on, and a session worktree under
    /// `.automatic/worktrees` on `session/one`.
    struct Fixture {
        _tmp: tempfile::TempDir,
        project: PathBuf,
        worktree: PathBuf,
        store: TrustStore,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let project = base.join("app");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgSign", "false"),
            ("extensions.worktreeConfig", "true"),
        ] {
            git(&project, &["config", key, value]);
        }
        std::fs::write(project.join(".gitignore"), ".automatic/\n").unwrap();
        std::fs::write(project.join("a.txt"), "one\n").unwrap();
        git(&project, &["add", "."]);
        git(&project, &["commit", "-q", "--no-verify", "-m", "first"]);
        let worktree = project.join(".automatic").join("worktrees").join("session-one");
        git(&project, &["worktree", "add", "-q", "-b", "session/one", worktree.to_str().unwrap()]);
        let store = TrustStore::at(base.join("trusted-folders.json"));
        Fixture {
            _tmp: tmp,
            project,
            worktree,
            store,
        }
    }

    fn open(dir: &Path) -> GitRepo {
        GitRepo::open(dir).unwrap().expect("a repository")
    }

    fn fingerprint(dir: &Path) -> String {
        open(dir).trust_scan().unwrap().fingerprint
    }

    /// Trust `dir` for agent sessions and git actions as it is now.
    fn trust(store: &TrustStore, dir: &Path) {
        store
            .trust_git(dir, Some(&settings_fingerprint(dir)), &fingerprint(dir))
            .unwrap();
    }

    fn session_worktree(f: &Fixture) -> GitCheckout {
        GitCheckout::SessionWorktree {
            worktree: f.worktree.clone(),
            project: f.project.clone(),
        }
    }

    #[test]
    fn a_session_worktree_uses_the_project_folders_trust_when_its_fingerprint_is_identical() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let checkout = session_worktree(&f);
        let fp = fingerprint(&f.worktree);
        assert!(!checkout.git_trusted(&f.store, &fp).unwrap(), "nothing is trusted yet");
        trust(&f.store, &f.project);
        assert_eq!(fp, fingerprint(&f.project), "the fixture's two checkouts match");
        assert!(checkout.git_trusted(&f.store, &fp).unwrap());
        // Nothing was written for the worktree itself.
        assert!(!f.store.is_trusted(&f.worktree).unwrap());
    }

    #[test]
    fn a_session_worktree_with_its_own_worktree_config_needs_its_own_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        git(&f.worktree, &["config", "--worktree", "core.sshCommand", "ssh -i /tmp/other"]);
        let fp = fingerprint(&f.worktree);
        assert_ne!(fp, fingerprint(&f.project));
        let checkout = session_worktree(&f);
        assert!(!checkout.git_trusted(&f.store, &fp).unwrap());
        // Trusting the worktree itself lets it write.
        trust(&f.store, &f.worktree);
        assert!(checkout.git_trusted(&f.store, &fp).unwrap());
    }

    #[test]
    fn a_folder_in_another_repository_never_uses_the_project_folders_trust() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        // A separate clone has the same settings, so the same fingerprint,
        // but it is another repository.
        let other = f.project.parent().unwrap().join(".automatic").join("worktrees").join("clone");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        git(f.project.parent().unwrap(), &["clone", "-q", f.project.to_str().unwrap(), other.to_str().unwrap()]);
        let checkout = GitCheckout::SessionWorktree {
            worktree: other.clone(),
            project: f.project.clone(),
        };
        assert!(!shares_repository(&other, &f.project).unwrap());
        assert!(!checkout.git_trusted(&f.store, &fingerprint(&other)).unwrap());
        assert!(shares_repository(&f.worktree, &f.project).unwrap());
        // The project folder is not a worktree of itself.
        assert!(!shares_repository(&f.project, &f.project).unwrap());
    }

    #[test]
    fn a_commit_in_a_session_worktree_lands_on_its_branch() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        let checkout = session_worktree(&f);
        std::fs::write(f.worktree.join("b.txt"), "new\n").unwrap();
        let repo = open(checkout.dir());
        let writer = repo
            .for_writes(|fp| checkout.git_trusted(&f.store, fp), CancelFlag::default())
            .unwrap();
        writer.stage(Some(&["b.txt".to_string()])).unwrap();
        writer.commit("add b", false).unwrap();
        assert_eq!(git(&f.worktree, &["log", "-1", "--format=%s", "session/one"]), "add b");
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "first");
        assert!(!f.project.join("b.txt").exists());
    }

    #[test]
    fn an_untrusted_session_worktree_cannot_commit() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let checkout = session_worktree(&f);
        let repo = open(checkout.dir());
        let refused = repo.for_writes(|fp| checkout.git_trusted(&f.store, fp), CancelFlag::default());
        assert!(refused.is_err());
    }

    /// A commit on the session branch, so it has something to merge.
    fn commit_in_worktree(f: &Fixture) {
        std::fs::write(f.worktree.join("b.txt"), "new\n").unwrap();
        git(&f.worktree, &["add", "b.txt"]);
        git(&f.worktree, &["commit", "-q", "--no-verify", "-m", "add b"]);
    }

    #[test]
    fn merge_to_main_runs_in_the_folder_main_is_checked_out_in() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        commit_in_worktree(&f);
        let target = merge_target(&open(&f.worktree)).unwrap();
        assert_eq!(target.branch, "session/one");
        assert_eq!(target.main, "main");
        assert_eq!(std::fs::canonicalize(&target.folder).unwrap(), f.project);

        let main_repo = open(&target.folder);
        let trusted = f.store.is_git_trusted(&target.folder, &fingerprint(&target.folder)).unwrap();
        let preview = merge_preview(&main_repo, &target, trusted).unwrap();
        assert_eq!(preview.blocked, None);
        assert_eq!(preview.total, 1);
        assert_eq!(preview.conflicts, Some(Vec::new()));

        let writer = main_repo
            .for_writes(|fp| f.store.is_git_trusted(&target.folder, fp), CancelFlag::default())
            .unwrap();
        let outcome = merge_into_main(&writer, &target, &preview.branch_head, &preview.current_head).unwrap();
        assert!(matches!(outcome, IntegrateOutcome::Done { .. }), "{outcome:?}");
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "add b");
        assert!(f.project.join("b.txt").exists(), "the merge ran in the project folder");
    }

    #[test]
    fn merge_to_main_is_refused_while_the_main_checkout_has_uncommitted_changes() {
        if !git_available() {
            return;
        }
        let f = fixture();
        trust(&f.store, &f.project);
        commit_in_worktree(&f);
        std::fs::write(f.project.join("a.txt"), "changed\n").unwrap();
        let target = merge_target(&open(&f.worktree)).unwrap();
        let main_repo = open(&target.folder);
        let preview = merge_preview(&main_repo, &target, true).unwrap();
        let reason = preview.blocked.clone().expect("blocked");
        assert!(reason.contains("has changes that are not committed"), "{reason}");

        let writer = main_repo
            .for_writes(|fp| f.store.is_git_trusted(&target.folder, fp), CancelFlag::default())
            .unwrap();
        let err = merge_into_main(&writer, &target, &preview.branch_head, &preview.current_head).unwrap_err();
        assert!(err.contains("has changes that are not committed"), "{err}");
        assert_eq!(git(&f.project, &["log", "-1", "--format=%s", "main"]), "first");
    }

    #[test]
    fn merge_to_main_says_when_the_main_checkout_is_not_trusted() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        let target = merge_target(&open(&f.worktree)).unwrap();
        let preview = merge_preview(&open(&target.folder), &target, false).unwrap();
        assert!(preview.blocked.unwrap().contains("is not trusted for git actions"));
    }

    #[test]
    fn merge_to_main_is_refused_when_main_is_not_checked_out_anywhere() {
        if !git_available() {
            return;
        }
        let f = fixture();
        commit_in_worktree(&f);
        git(&f.project, &["switch", "-q", "-c", "other"]);
        let err = merge_target(&open(&f.worktree)).unwrap_err();
        assert!(err.contains("main is not checked out in any folder"), "{err}");
    }

    #[test]
    fn a_session_on_main_itself_has_nothing_to_merge() {
        if !git_available() {
            return;
        }
        let f = fixture();
        let err = merge_target(&open(&f.project)).unwrap_err();
        assert!(err.contains("nothing to merge"), "{err}");
    }
}
