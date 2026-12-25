//! Queued merges on real repositories in temporary folders.

use super::*;
use crate::agent_sessions::trust::{settings_fingerprint, TrustedFolders};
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
        self.trust_in(&self.store);
    }

    /// Trust the project folder for git actions in `store`.
    pub(crate) fn trust_in(&self, store: &TrustStore) {
        let print = GitRepo::open(&self.project).unwrap().unwrap().trust_scan().unwrap().fingerprint;
        store.trust_git(&self.project, Some(&settings_fingerprint(&self.project)), &print).unwrap();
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
        self.merge_hinted(&self.checkout(name), MergeHints::default(), queued, claim)
    }

    /// Check and merge as the app does, for the session in `checkout`.
    fn merge_hinted(&self, checkout: &GitCheckout, hints: MergeHints, queued: &QueuedBranch, claim: impl FnOnce() -> bool) -> QueueStep {
        match check_queued(&self.store, checkout, hints, queued) {
            Checked::Merge(checked) => self.run(&checked, queued, claim),
            Checked::Done(step) | Checked::Untrusted(step) => step,
        }
    }

    fn run(&self, checked: &CheckedMerge, queued: &QueuedBranch, claim: impl FnOnce() -> bool) -> QueueStep {
        merge_checked(&self.store, checked, queued, CancelFlag::default(), |w| Ok(w), claim)
    }

    /// A checked merge into main, with its conflicts not looked at.
    fn unpredicted(&self) -> CheckedMerge {
        let main_repo = GitRepo::open(&self.project).unwrap().unwrap();
        CheckedMerge { folder: self.project.clone(), main_repo, into_head: self.main_head() }
    }

    pub(crate) fn main_head(&self) -> String {
        git(&self.project, &["rev-parse", "main"])
    }

    /// What a merge must leave alone: main's commit, its tracked files'
    /// state, and that no merge is in progress.
    pub(crate) fn main_state(&self) -> (String, String, bool) {
        (self.main_head(), git(&self.project, &["status", "--porcelain"]), self.project.join(".git/MERGE_HEAD").exists())
    }

    /// The merge when this git cannot predict conflicts.
    fn merge_unpredicted(&self, queued: &QueuedBranch, claim: impl FnOnce() -> bool) -> QueueStep {
        self.run(&self.unpredicted(), queued, claim)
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
    assert_waits_for(&f.merge_when("one", &queued, locks), &lock);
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
    let step = f.merge_hinted(&f.checkout("one"), missing, &queued, || true);
    assert!(refusal(&step).contains("names the branch release"));

    git(&f.project, &["branch", "dev"]);
    let changed = MergeHints::setting(Some("dev"));
    let step = f.merge_hinted(&f.checkout("one"), changed, &queued, || true);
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

#[test]
fn a_folder_that_switched_branch_after_the_checks_is_waited_for() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    let Checked::Merge(checked) = check_queued(&f.store, &f.checkout("one"), MergeHints::default(), &queued) else {
        panic!("it can merge")
    };
    // At the same commit, so only the branch tells the two apart.
    git(&f.project, &["switch", "-q", "-c", "hotfix"]);
    let before = git(&f.project, &["rev-parse", "hotfix"]);
    let wait = QueueStep::Wait(MergeWait::OtherBranch { into: "main".into() });
    assert_eq!(f.run(&checked, &queued, || true), wait);
    assert_eq!(git(&f.project, &["rev-parse", "hotfix"]), before);
    assert_eq!(f.main_head(), before);

    // The preview is tied to the branch too.
    let preview = checked.main_repo.integrate_preview(IntegrateAction::Merge, &queued.branch).unwrap();
    assert_eq!(stopped_by_preview(&preview, &queued), Some(wait));
}

#[test]
fn a_session_in_the_project_folder_is_refused_unless_main_is_elsewhere() {
    let f = Fixture::new();
    git(&f.project, &["switch", "-q", "-c", "topic"]);
    std::fs::write(f.project.join("b.txt"), "two\n").unwrap();
    commit(&f.project, "topic work");
    let own = GitCheckout::Own(f.project.clone());
    let err = branch_to_queue(&own, MergeHints::default()).unwrap_err();
    assert!(err.contains("no other folder has main checked out"), "{err}");

    // Queued while a worktree had main, which is gone by the time it merges.
    let elsewhere = f.worktree("main");
    git(&f.project, &["worktree", "add", "-q", elsewhere.to_str().unwrap(), "main"]);
    let queued = branch_to_queue(&own, MergeHints::default()).unwrap();
    git(&f.project, &["worktree", "remove", "--force", elsewhere.to_str().unwrap()]);
    let step = f.merge_hinted(&own, MergeHints::default(), &queued, || true);
    assert!(refusal(&step).contains("no other folder has main checked out"));
}

#[test]
fn a_commit_merged_before_a_restart_is_recorded_as_merged_when_newer_ones_remain() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    f.merge("one", &queued);
    std::fs::write(f.worktree("one").join("c.txt"), "three\n").unwrap();
    commit(&f.worktree("one"), "more");
    let before = f.main_state();
    let step = f.merge("one", &queued);
    let QueueStep::Settled(SessionEvent::GitActed { action: SessionGitAction::Merge, note: Some(note), .. }) = &step else {
        panic!("{step:?}")
    };
    assert!(note.contains("newer commits, which are not merged"), "{note}");
    assert_eq!(f.main_state(), before);
}

/// `step` waits for `lock`, says which file it is, and holds up only items
/// with the same target.
fn assert_waits_for(step: &QueueStep, lock: &Path) {
    let QueueStep::Wait(wait @ MergeWait::Locked(_)) = step else { panic!("{step:?}") };
    assert!(wait.to_string().contains(lock.to_str().unwrap()), "{wait}");
    assert_eq!(wait.scope(), WaitScope::SameTarget);
}

/// Git takes the first lock after Automatic's own checks, before it merges.
/// Automatic looks for the others itself, since git would meet them only
/// after it changed the files.
#[test]
fn a_held_lock_waits_and_names_its_file() {
    for name in ["ORIG_HEAD.lock", "refs/heads/main.lock", "HEAD.lock"] {
        let f = Fixture::new();
        let queued = f.session("one", "b.txt", "two\n");
        let before = f.main_state();
        let lock = f.project.join(".git").join(name);
        std::fs::write(&lock, "").unwrap();
        assert_waits_for(&f.merge("one", &queued), &lock);
        assert_eq!(f.main_state(), before);
        std::fs::remove_file(&lock).unwrap();
        assert!(matches!(f.merge("one", &queued), QueueStep::Settled(SessionEvent::GitActed { .. })));
    }
}

/// Git cannot tell the queue whose merge is in progress after such a
/// failure, so it is left alone.
#[test]
fn a_merge_that_cannot_be_signed_is_left_and_said_so() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    git(&f.project, &["commit", "-q", "--no-verify", "--allow-empty", "-m", "ahead"]);
    git(&f.project, &["config", "commit.gpgSign", "true"]);
    git(&f.project, &["config", "gpg.program", "/usr/bin/false"]);
    f.trust();
    let before = f.main_head();
    let QueueStep::HalfMerged(events) = f.merge("one", &queued) else { panic!("it must say what is left") };
    let reason = refusal(&QueueStep::Settled(events[0].clone()));
    assert!(reason.contains("git merge failed") && reason.contains("did not abort it"), "{reason}");
    assert!(reason.contains(f.project.to_str().unwrap()), "{reason}");
    assert_eq!(f.main_head(), before);
    assert!(f.project.join(".git/MERGE_HEAD").exists());
    assert_eq!(f.merge("one", &queued), QueueStep::Wait(MergeWait::OperationInProgress));
}

/// The branch's log is a folder, so git cannot move the branch, and finds
/// that out after it changed the files.
#[test]
fn a_fast_forward_that_fails_part_way_says_what_it_left_and_how_to_clear_it() {
    let f = Fixture::new();
    let queued = f.session("one", "b.txt", "two\n");
    let before = f.main_head();
    let log = f.project.join(".git/logs/refs/heads/main");
    std::fs::remove_file(&log).unwrap();
    std::fs::create_dir_all(log.join("in-the-way")).unwrap();
    std::fs::write(log.join("in-the-way/file"), "").unwrap();
    let reason = refusal(&f.merge("one", &queued));
    assert!(reason.contains("did not finish"), "{reason}");
    assert!(reason.contains(&format!("{} now has 1 staged and 0 unstaged", f.project.display())), "{reason}");
    assert!(reason.contains("`git reset --merge`"), "{reason}");
    assert_eq!(f.main_head(), before);
    assert!(f.project.join("b.txt").exists(), "nothing is discarded");

    // What the chat says clears it.
    std::fs::remove_dir_all(&log).unwrap();
    git(&f.project, &["reset", "--merge"]);
    assert_eq!(f.main_state(), (before, String::new(), false));
    assert!(matches!(f.merge("one", &queued), QueueStep::Settled(SessionEvent::GitActed { .. })));
}

#[test]
fn a_folder_trusted_before_reviews_covered_git_merges_from_the_queue_and_previews() {
    if !crate::core::git_guard::git_available() {
        return;
    }
    let f = Fixture::new();
    let trust_before_the_pass = || {
        f.store.forget(&f.project).unwrap();
        f.store.trust(&f.project, &settings_fingerprint(&f.project)).unwrap();
        // As before the one-time pass, which gives it its git trust here.
        f.store.save(&TrustedFolders { git_adoption: None, ..f.store.load().unwrap() }).unwrap();
        crate::agent_sessions::git_trust_pass::tests::launch(&f.store);
    };
    let queued = f.session("one", "b.txt", "b\n");
    trust_before_the_pass();
    let (_, preview) =
        crate::agent_sessions::session_git::session_merge_preview(&f.store, &f.checkout("one"), MergeHints::default()).unwrap();
    assert_eq!(preview.block, None);
    trust_before_the_pass();
    assert!(matches!(f.merge("one", &queued), QueueStep::Settled(SessionEvent::GitActed { .. })));
    assert!(f.project.join("b.txt").exists());
}
