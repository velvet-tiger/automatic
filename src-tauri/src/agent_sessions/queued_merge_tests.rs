//! Queued merges on real repositories in temporary folders.

use super::*;
use crate::agent_sessions::trust::settings_fingerprint;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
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

/// A project on `main`, trusted for git actions, with room for session
/// worktrees.
pub(crate) struct Fixture {
    _tmp: tempfile::TempDir,
    pub(crate) project: PathBuf,
    pub(crate) store: TrustStore,
}

impl Fixture {
    pub(crate) fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let project = base.join("app");
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        for (key, value) in [("user.name", "T"), ("user.email", "t@example.com"), ("commit.gpgSign", "false")] {
            git(&project, &["config", key, value]);
        }
        std::fs::write(project.join(".gitignore"), ".automatic/\n").unwrap();
        std::fs::write(project.join("a.txt"), "one\n").unwrap();
        commit(&project, "first");
        let f = Self { _tmp: tmp, project, store: TrustStore::at(base.join("trusted-folders.json")) };
        f.trust();
        f
    }

    /// Trust the project folder for git actions as it is now.
    pub(crate) fn trust(&self) {
        let print = GitRepo::open(&self.project).unwrap().unwrap().trust_scan().unwrap().fingerprint;
        self.store.trust_git(&self.project, Some(&settings_fingerprint(&self.project)), &print).unwrap();
    }

    pub(crate) fn worktree(&self, name: &str) -> PathBuf {
        self.project.join(".automatic").join("worktrees").join(name)
    }

    /// A worktree on `session/<name>` from main, with `file` committed as
    /// `text`. Returns its work, as the queue holds it.
    pub(crate) fn session(&self, name: &str, file: &str, text: &str) -> QueuedBranch {
        let branch = format!("session/{name}");
        git(&self.project, &["worktree", "add", "-q", "-b", &branch, self.worktree(name).to_str().unwrap()]);
        std::fs::write(self.worktree(name).join(file), text).unwrap();
        commit(&self.worktree(name), &format!("work of {name}"));
        branch_to_queue(&self.checkout(name), MergeHints::default()).unwrap()
    }

    pub(crate) fn checkout(&self, name: &str) -> GitCheckout {
        GitCheckout::SessionWorktree { worktree: self.worktree(name), project: self.project.clone() }
    }

    fn merge(&self, name: &str, queued: &QueuedBranch) -> QueueStep {
        self.merge_when(name, queued, || true)
    }

    pub(crate) fn merge_when(&self, name: &str, queued: &QueuedBranch, claim: impl FnOnce() -> bool) -> QueueStep {
        merge_queued(&self.store, &self.checkout(name), MergeHints::default(), queued, CancelFlag::default(), |w| Ok(w), claim)
    }

    pub(crate) fn main_head(&self) -> String {
        git(&self.project, &["rev-parse", "main"])
    }

    /// What a merge must leave alone: main's commit, its tracked files'
    /// state, and that no merge is in progress.
    pub(crate) fn main_state(&self) -> (String, String, bool) {
        (self.main_head(), git(&self.project, &["status", "--porcelain"]), self.project.join(".git/MERGE_HEAD").exists())
    }

    /// What `act_on_preview` does when this git cannot predict conflicts.
    fn merge_unpredicted(&self, queued: &QueuedBranch, claim: impl FnOnce() -> bool) -> QueueStep {
        let main_repo = GitRepo::open(&self.project).unwrap().unwrap();
        let mut preview = main_repo.integrate_preview(IntegrateAction::Merge, &queued.branch).unwrap();
        preview.conflicts = None;
        act_on_preview(&main_repo, preview, queued, claim, || {
            main_repo.for_writes(|print| self.store.is_git_trusted(&self.project, print), CancelFlag::default())
        })
    }
}

pub(crate) fn commit(dir: &Path, message: &str) {
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "--no-verify", "-m", message]);
}

/// The reason a step settled with a refusal.
pub(crate) fn refusal(step: &QueueStep) -> String {
    match step {
        QueueStep::Settled(SessionEvent::GitStopped { reason: GitStopReason::Failed, error: Some(error), .. }) => error.clone(),
        other => panic!("not a refusal: {other:?}"),
    }
}

#[test]
fn a_queued_branch_merges_as_merge_to_main_does() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    let step = f.merge("one", &queued);
    let QueueStep::Settled(SessionEvent::GitActed { action, branch, into, commit, .. }) = step else { panic!("{step:?}") };
    assert_eq!(action, SessionGitAction::Merge);
    assert_eq!((branch.as_deref(), into.as_deref()), (Some("session/one"), Some("main")));
    assert_eq!(commit, Some(f.main_head()));
    assert!(f.project.join("b.txt").exists());
}

#[test]
fn a_branch_merged_already_has_nothing_to_do_even_in_a_dirty_checkout() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    f.merge("one", &queued);
    std::fs::write(f.project.join("a.txt"), "edited\n").unwrap();
    let step = f.merge("one", &queued);
    assert!(
        matches!(&step, QueueStep::Settled(SessionEvent::GitStopped { reason: GitStopReason::NothingToDo, .. })),
        "{step:?}"
    );
}

#[test]
fn predicted_conflicts_leave_the_main_checkout_untouched_and_never_claim() {
    let f = Fixture::new();
    let queued = f.session("one", "a.txt", "theirs\n");
    std::fs::write(f.project.join("a.txt"), "ours\n").unwrap();
    commit(&f.project, "ours");
    let before = f.main_state();
    let step = f.merge_when("one", &queued, || panic!("the merge must not start"));
    if let QueueStep::Conflicts(files) = step {
        assert_eq!(files, ["a.txt"]);
    } else {
        panic!("{step:?}");
    }
    assert_eq!(f.main_state(), before);
}

#[test]
fn a_conflict_git_could_not_predict_is_aborted_in_the_same_step() {
    let f = Fixture::new();
    let queued = f.session("one", "a.txt", "theirs\n");
    std::fs::write(f.project.join("a.txt"), "ours\n").unwrap();
    commit(&f.project, "ours");
    let before = f.main_state();
    assert_eq!(f.merge_unpredicted(&queued, || true), QueueStep::Conflicts(vec!["a.txt".into()]));
    assert_eq!(f.main_state(), before);
    assert_eq!(std::fs::read_to_string(f.project.join("a.txt")).unwrap(), "ours\n");
}

/// A `required` smudge filter that works once, for the merge, and then
/// fails, so git cannot put the file back.
#[cfg(unix)]
#[test]
fn a_merge_that_cannot_be_aborted_says_so() {
    let f = Fixture::new();
    let queued = f.session("one", "a.txt", "theirs\n");
    std::fs::write(f.project.join("a.txt"), "ours\n").unwrap();
    commit(&f.project, "ours");
    let used = f.project.parent().unwrap().join("used");
    let smudge = format!("test ! -e '{0}' && touch '{0}' && cat", used.display());
    git(&f.project, &["config", "filter.once.smudge", &smudge]);
    git(&f.project, &["config", "filter.once.clean", "cat"]);
    git(&f.project, &["config", "filter.once.required", "true"]);
    std::fs::write(f.project.join(".git/info/attributes"), "a.txt filter=once\n").unwrap();
    f.trust();
    let step = f.merge_unpredicted(&queued, || true);
    let QueueStep::HalfMerged(events) = step else { panic!("{step:?}") };
    assert_eq!(events[0], conflict_event(&queued, 1, false));
    assert!(refusal(&QueueStep::Settled(events[1].clone())).contains("could not undo the merge"), "{events:?}");
}

#[test]
fn someone_elses_merge_is_waited_for_and_never_aborted() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    f.session("other", "a.txt", "theirs\n");
    std::fs::write(f.project.join("a.txt"), "ours\n").unwrap();
    commit(&f.project, "ours");
    // The user starts a conflicting merge right before the queue's own.
    let start = || {
        let out = Command::new("git").args(["merge", "session/other"]).current_dir(&f.project).output().unwrap();
        assert!(!out.status.success());
        true
    };
    assert_eq!(f.merge_unpredicted(&queued, start), QueueStep::Wait(MergeWait::OperationInProgress));
    assert!(f.project.join(".git/MERGE_HEAD").exists(), "the user's merge is still there");
    assert_eq!(f.merge("one", &queued), QueueStep::Wait(MergeWait::OperationInProgress));
    git(&f.project, &["merge", "--abort"]);
    assert!(matches!(f.merge("one", &queued), QueueStep::Settled(SessionEvent::GitActed { .. })));
}

#[test]
fn each_passing_block_waits_and_then_merges() {
    type Change = fn(&Fixture);
    let into = || "main".to_string();
    let cases: [(MergeWait, Change, Change); 3] = [
        (
            MergeWait::Uncommitted { into: into() },
            |f| std::fs::write(f.project.join("a.txt"), "edited\n").unwrap(),
            |f| std::fs::write(f.project.join("a.txt"), "one\n").unwrap(),
        ),
        (
            MergeWait::OtherBranch { into: into() },
            |f| {
                git(&f.project, &["switch", "-q", "-c", "elsewhere"]);
            },
            |f| {
                git(&f.project, &["switch", "-q", "main"]);
            },
        ),
        (
            MergeWait::OtherBranch { into: into() },
            |f| {
                git(&f.project, &["switch", "-q", "--detach"]);
            },
            |f| {
                git(&f.project, &["switch", "-q", "main"]);
            },
        ),
    ];
    for (wait, block, unblock) in cases {
        let f = Fixture::new();
        let queued = f.session("one", "b.txt", "two\n");
        let before = f.main_head();
        block(&f);
        assert_eq!(f.merge("one", &queued), QueueStep::Wait(wait.clone()));
        assert_eq!(f.main_head(), before);
        unblock(&f);
        assert!(matches!(f.merge("one", &queued), QueueStep::Settled(SessionEvent::GitActed { .. })), "{wait:?}");
    }
}

#[test]
fn main_moving_or_a_held_lock_after_the_preview_waits() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    let moves = || {
        git(&f.project, &["commit", "-q", "--no-verify", "--allow-empty", "-m", "moved"]);
        true
    };
    assert_eq!(f.merge_when("one", &queued, moves), QueueStep::Wait(MergeWait::IntoMoved { into: "main".into() }));
    let lock = f.project.join(".git/index.lock");
    let locks = || std::fs::write(&lock, "").is_ok();
    assert_eq!(f.merge_when("one", &queued, locks), QueueStep::Wait(MergeWait::GitBusy));
    std::fs::remove_file(&lock).unwrap();
    assert!(matches!(f.merge("one", &queued), QueueStep::Settled(SessionEvent::GitActed { .. })));
}

#[test]
fn a_branch_that_moved_since_it_was_queued_is_not_merged() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    std::fs::write(f.worktree("one").join("c.txt"), "three\n").unwrap();
    commit(&f.worktree("one"), "more");
    let before = f.main_state();
    assert!(refusal(&f.merge("one", &queued)).contains("gained commits"));
    assert_eq!(f.main_state(), before);

    // Moving between the checks and the merge is caught too.
    let queued = branch_to_queue(&f.checkout("one"), MergeHints::default()).unwrap();
    let moves = || {
        git(&f.worktree("one"), &["commit", "-q", "--no-verify", "--allow-empty", "-m", "late"]);
        true
    };
    assert!(refusal(&f.merge_when("one", &queued, moves)).contains("gained commits"));
    assert_eq!(f.main_state(), before);
}

#[test]
fn lasting_blocks_settle_with_the_reason() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    git(&f.project, &["config", "core.sshCommand", "ssh -v"]);
    assert!(refusal(&f.merge("one", &queued)).contains("changed since you trusted it"));

    git(&f.project, &["config", "--unset", "core.sshCommand"]);
    git(&f.project, &["config", "merge.ff", "only"]);
    git(&f.project, &["commit", "-q", "--no-verify", "--allow-empty", "-m", "ahead"]);
    f.trust();
    assert!(refusal(&f.merge("one", &queued)).contains("merge.ff to only"));

    let missing = MergeHints::setting(Some("release"));
    let step = merge_queued(&f.store, &f.checkout("one"), missing, &queued, CancelFlag::default(), |w| Ok(w), || true);
    assert!(refusal(&step).contains("names the branch release"));

    git(&f.project, &["branch", "dev"]);
    let changed = MergeHints::setting(Some("dev"));
    let step = merge_queued(&f.store, &f.checkout("one"), changed, &queued, CancelFlag::default(), |w| Ok(w), || true);
    assert!(refusal(&step).contains("would now merge"), "a merge goes only where the user queued it to go");
}

#[test]
fn a_withdrawn_item_is_not_merged() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    let before = f.main_state();
    assert_eq!(f.merge_when("one", &queued, || false), QueueStep::Withdrawn);
    assert_eq!(f.main_state(), before);
}

#[test]
fn a_session_with_nothing_to_merge_is_refused() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    f.merge("one", &queued);
    let err = branch_to_queue(&f.checkout("one"), MergeHints::default()).unwrap_err();
    assert!(err.contains("nothing to merge"), "{err}");
    let err = branch_to_queue(&GitCheckout::Own(f.project.clone()), MergeHints::default()).unwrap_err();
    assert!(err.contains("works on main itself"), "{err}");
}
