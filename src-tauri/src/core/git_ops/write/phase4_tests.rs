//! Merge, rebase, cherry-pick, revert, the conflict view, pull with a
//! merge or rebase, Undo, clean and the `.gitignore` editor, against real
//! temporary repositories. Each test returns early when git is not
//! installed.

use std::path::{Path, PathBuf};

use super::conflicts::{MarkOutcome, Side};
use super::integrate::{IntegrateAction, IntegrateBlock, IntegrateOutcome, MergeRefusal, PickAction};
use super::network::{PullMode, PullOutcome};
use super::network_tests::{other_clone, quiet, rev, with_origin};
use super::tests::{commit_file, git, log_subjects, open, repo, trusted};
use super::undo::{LoggedAction, MoveAction, Recorded, UndoLog};
use super::{CancelFlag, RunFailure, UNTRUSTED};
use crate::core::git_guard::git_available;
use crate::core::git_ops::status::Operation;
use crate::core::gitignore::{BEGIN_MARKER, END_MARKER};

/// The commit `name` points at in `dir`.
fn head_of(dir: &Path, name: &str) -> String {
    rev(dir, name).unwrap_or_else(|| panic!("{name} names no commit"))
}

/// `main` and `feature` that both changed the first line of `a.txt`, so
/// merging or rebasing them conflicts. `feature` also adds `f.txt`. HEAD
/// is on `main`.
fn diverged() -> (tempfile::TempDir, PathBuf) {
    let (tmp, root) = repo();
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "a.txt", "FEATURE\ntwo\n");
    commit_file(&root, "f.txt", "f\n");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "a.txt", "MAIN\ntwo\n");
    (tmp, root)
}

/// `feature` with a new file only, so merging or rebasing it is clean.
fn clean_feature() -> (tempfile::TempDir, PathBuf) {
    let (tmp, root) = repo();
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "f.txt", "f\n");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "m.txt", "m\n");
    (tmp, root)
}

/// Plant every hook that a merge, rebase, cherry-pick, revert or their
/// commit could run, in a tracked hooks folder, and an editor and a
/// sequence editor in the repository's config. Each writes a file into
/// the returned folder when it runs.
fn plant_traps(root: &Path) -> PathBuf {
    let marks = root.parent().unwrap().join("ran");
    std::fs::create_dir_all(&marks).unwrap();
    let hooks = root.join(".githooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for hook in [
        "pre-merge-commit",
        "post-merge",
        "pre-rebase",
        "post-rewrite",
        "prepare-commit-msg",
        "commit-msg",
        "pre-commit",
        "post-commit",
        "post-checkout",
        "reference-transaction",
    ] {
        let path = hooks.join(hook);
        // reference-transaction logs the refs it was told about, so a test
        // can tell a fetch's remote-tracking refs from a branch update.
        let script = if hook == "reference-transaction" {
            format!("#!/bin/sh\nwhile read old new ref; do echo \"$ref\" >> '{}/{hook}'; done\n", marks.display())
        } else {
            format!("#!/bin/sh\ntouch '{}/{hook}'\n", marks.display())
        };
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    git(root, &["add", ".githooks"]);
    git(root, &["commit", "-q", "--no-verify", "-m", "hooks"]);
    git(root, &["config", "core.hooksPath", ".githooks"]);
    git(root, &["config", "core.editor", &format!("touch '{}/editor'", marks.display())]);
    git(root, &["config", "sequence.editor", &format!("touch '{}/sequence-editor'", marks.display())]);
    marks
}

/// The names of the files the traps wrote.
fn ran(marks: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(marks)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn conflicts_of(outcome: &IntegrateOutcome) -> Vec<String> {
    match outcome {
        IntegrateOutcome::Stopped { conflicts, .. } => conflicts.clone(),
        other => panic!("expected a stop on conflicts, got {other:?}"),
    }
}

#[test]
fn the_merge_preview_names_the_commits_and_predicts_the_conflicts() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = diverged();
    let repo = open(&root);
    let preview = repo.integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert_eq!(preview.current, "main");
    assert_eq!(preview.branch_head, head_of(&root, "feature"));
    assert_eq!(preview.current_head, head_of(&root, "main"));
    assert_eq!(preview.total, 2);
    assert_eq!(preview.commits.len(), 2);
    assert!(!preview.fast_forward);
    assert_eq!(preview.conflicts, Some(vec!["a.txt".to_string()]));
    assert_eq!(preview.blocked, None);
    assert_eq!(rev(&root, "HEAD").unwrap(), head_of(&root, "main"), "the preview changes nothing");
    assert!(!root.join(".git/MERGE_HEAD").exists());

    let rebase = repo.integrate_preview(IntegrateAction::Rebase, "feature").unwrap();
    assert_eq!((rebase.total, rebase.replayed), (1, 2), "main's one commit comes in, feature's two replay");
    assert_eq!(rebase.conflicts, Some(vec!["a.txt".to_string()]));

    let (_tmp2, clean) = clean_feature();
    let preview = open(&clean).integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert_eq!(preview.conflicts, Some(Vec::new()));

    // A dirty tree blocks it, and says so in the preview.
    std::fs::write(root.join("a.txt"), "dirty\n").unwrap();
    let blocked = repo.integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert!(blocked.blocked.unwrap().contains("not committed"));
}

/// Run `action`, an app write, with the trap marks cleared first, and
/// fail when any hook or editor ran during it. The test's own git calls
/// between actions run hooks, so they are not counted.
fn without_traps<T>(marks: &Path, action: impl FnOnce() -> T) -> T {
    for entry in std::fs::read_dir(marks).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let out = action();
    assert!(ran(marks).is_empty(), "something ran: {:?}", ran(marks));
    out
}

#[test]
fn merge_rebase_cherry_pick_and_revert_run_no_hook_and_open_no_editor() {
    if !git_available() {
        return;
    }
    let (tmp, root) = diverged();
    let marks = plant_traps(&root);
    let repo = open(&root);
    let w = trusted(&repo).with_undo_log(UndoLog::for_checkout(&tmp.path().join("undo"), &root));

    // Merge, stopped on a conflict, resolved and continued.
    let main = head_of(&root, "main");
    let feature = head_of(&root, "feature");
    let outcome = without_traps(&marks, || w.merge_branch("feature", &feature, &main).unwrap());
    assert_eq!(conflicts_of(&outcome), ["a.txt"]);
    without_traps(&marks, || w.keep_side(Operation::Merge, "a.txt", Side::Theirs).unwrap());
    match without_traps(&marks, || w.continue_operation(Operation::Merge).unwrap()) {
        IntegrateOutcome::Done { operation, branch, before, after, .. } => {
            assert_eq!((operation, branch.as_str(), before.as_str()), (Operation::Merge, "main", main.as_str()));
            assert_eq!(after, head_of(&root, "main"));
        }
        other => panic!("{other:?}"),
    }
    let message = git(&root, &["log", "-1", "--format=%B"]);
    assert_eq!(message, "Merge branch 'feature' into main", "git's prepared message, comment lines gone");
    assert_eq!(git(&root, &["rev-parse", "HEAD^2"]), feature);

    // Reverting the merge needs a parent; with one it runs.
    let merge = head_of(&root, "HEAD");
    let err = w.pick(PickAction::Revert, &merge, None, &merge).unwrap_err();
    assert!(err.contains("merge commit"), "{err}");
    let outcome = without_traps(&marks, || w.pick(PickAction::Revert, &merge, Some(1), &merge).unwrap());
    assert!(matches!(outcome, IntegrateOutcome::Done { operation: Operation::Revert, .. }), "{outcome:?}");

    // Cherry-pick a commit that conflicts, then continue.
    git(&root, &["switch", "-q", "-c", "side", &main]);
    commit_file(&root, "a.txt", "SIDE\ntwo\n");
    let side_commit = head_of(&root, "side");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "a.txt", "OTHER\ntwo\n");
    let head = head_of(&root, "HEAD");
    let outcome = without_traps(&marks, || w.pick(PickAction::CherryPick, &side_commit, None, &head).unwrap());
    assert_eq!(conflicts_of(&outcome), ["a.txt"]);
    without_traps(&marks, || w.keep_side(Operation::CherryPick, "a.txt", Side::Theirs).unwrap());
    let done = without_traps(&marks, || w.continue_operation(Operation::CherryPick).unwrap());
    assert!(matches!(done, IntegrateOutcome::Done { operation: Operation::CherryPick, .. }), "{done:?}");
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "SIDE\ntwo\n");

    // Rebase topic onto main, which conflicts, then continue.
    git(&root, &["switch", "-q", "-c", "topic", &main]);
    commit_file(&root, "a.txt", "TOPIC\ntwo\n");
    git(&root, &["switch", "-q", "main"]);
    let topic = head_of(&root, "topic");
    let onto = head_of(&root, "main");
    let outcome = without_traps(&marks, || w.rebase_branch("topic", &topic, &onto).unwrap());
    assert_eq!(conflicts_of(&outcome), ["a.txt"]);
    without_traps(&marks, || w.keep_side(Operation::Rebase, "a.txt", Side::Theirs).unwrap());
    match without_traps(&marks, || w.continue_operation(Operation::Rebase).unwrap()) {
        IntegrateOutcome::Done { operation, branch, before, .. } => {
            assert_eq!((operation, branch.as_str(), before.as_str()), (Operation::Rebase, "topic", topic.as_str()));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(git(&root, &["symbolic-ref", "--short", "HEAD"]), "topic", "the rebased branch stays checked out");
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "TOPIC\ntwo\n");
    assert_eq!(git(&root, &["rev-parse", "topic^"]), onto);

    // Abort runs no hook either.
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "a.txt", "LATER\ntwo\n");
    let main_now = head_of(&root, "main");
    let outcome = without_traps(&marks, || w.merge_branch("topic", &head_of(&root, "topic"), &main_now).unwrap());
    assert_eq!(conflicts_of(&outcome), ["a.txt"]);
    without_traps(&marks, || w.abort_operation(Operation::Merge).unwrap());
    assert_eq!(head_of(&root, "HEAD"), main_now);
}

#[test]
fn keep_mine_and_keep_theirs_take_the_right_side_in_a_merge_and_a_rebase() {
    if !git_available() {
        return;
    }
    // Merge: ours is main, theirs is feature.
    let (_tmp, root) = diverged();
    let repo = open(&root);
    let w = trusted(&repo);
    w.merge_branch("feature", &head_of(&root, "feature"), &head_of(&root, "main")).unwrap();
    let state = repo.operation_state().unwrap().unwrap();
    assert_eq!(state.operation, Operation::Merge);
    assert_eq!(state.branch.as_deref(), Some("main"));
    assert_eq!(state.incoming.as_ref().unwrap().branch.as_deref(), Some("feature"));
    assert!(state.conflicts[0].ours && state.conflicts[0].theirs);
    w.keep_side(Operation::Merge, "a.txt", Side::Ours).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "MAIN\ntwo\n");
    assert!(repo.operation_state().unwrap().unwrap().conflicts.is_empty());
    w.abort_operation(Operation::Merge).unwrap();

    // Rebase of feature onto main: ours is main, the branch being
    // rebased onto; theirs is feature's commit being replayed.
    let (_tmp2, root) = diverged();
    let repo = open(&root);
    let w = trusted(&repo);
    let main = head_of(&root, "main");
    w.rebase_branch("feature", &head_of(&root, "feature"), &main).unwrap();
    let state = repo.operation_state().unwrap().unwrap();
    assert_eq!(state.operation, Operation::Rebase);
    assert_eq!(state.branch.as_deref(), Some("feature"));
    assert_eq!(state.onto.as_ref().unwrap().hash, main);
    assert_eq!(state.onto.as_ref().unwrap().branch.as_deref(), Some("main"));
    assert_eq!(state.step.unwrap().total, 2);
    w.keep_side(Operation::Rebase, "a.txt", Side::Ours).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "MAIN\ntwo\n", "ours is the branch rebased onto");
    w.abort_operation(Operation::Rebase).unwrap();
    assert_eq!(git(&root, &["symbolic-ref", "--short", "HEAD"]), "feature", "abort leaves the rebased branch checked out");
    git(&root, &["switch", "-q", "main"]);
    w.rebase_branch("feature", &head_of(&root, "feature"), &main).unwrap();
    w.keep_side(Operation::Rebase, "a.txt", Side::Theirs).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "FEATURE\ntwo\n", "theirs is the commit replayed");
}

#[test]
fn a_side_that_deleted_the_file_deletes_it_when_kept() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["switch", "-q", "-c", "feature"]);
    git(&root, &["rm", "-q", "a.txt"]);
    git(&root, &["commit", "-q", "--no-verify", "-m", "drop a"]);
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "a.txt", "changed\n");
    let repo = open(&root);
    let w = trusted(&repo);
    w.merge_branch("feature", &head_of(&root, "feature"), &head_of(&root, "main")).unwrap();
    let file = &repo.operation_state().unwrap().unwrap().conflicts[0];
    assert!(file.ours && !file.theirs, "{file:?}");
    w.keep_side(Operation::Merge, "a.txt", Side::Theirs).unwrap();
    assert!(!root.join("a.txt").exists());
    assert!(repo.operation_state().unwrap().unwrap().conflicts.is_empty());
}

#[test]
fn mark_resolved_asks_while_markers_remain_and_continue_waits_for_every_file() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = diverged();
    let repo = open(&root);
    let w = trusted(&repo);
    w.merge_branch("feature", &head_of(&root, "feature"), &head_of(&root, "main")).unwrap();
    let err = w.continue_operation(Operation::Merge).unwrap_err();
    assert!(err.contains("1 file is still in conflict"), "{err}");
    assert_eq!(
        w.mark_resolved(Operation::Merge, "a.txt", false).unwrap(),
        MarkOutcome::HasMarkers { lines: 3 }
    );
    assert_eq!(repo.operation_state().unwrap().unwrap().conflicts.len(), 1, "nothing was marked");
    std::fs::write(root.join("a.txt"), "BOTH\ntwo\n").unwrap();
    assert_eq!(w.mark_resolved(Operation::Merge, "a.txt", false).unwrap(), MarkOutcome::Resolved);
    let err = w.mark_resolved(Operation::Merge, "a.txt", false).unwrap_err();
    assert!(err.contains("no longer in conflict"), "{err}");
    assert!(matches!(w.continue_operation(Operation::Merge).unwrap(), IntegrateOutcome::Done { .. }));

    // Confirming marks a file that still holds markers.
    let (_tmp2, root) = diverged();
    let repo = open(&root);
    let w = trusted(&repo);
    w.merge_branch("feature", &head_of(&root, "feature"), &head_of(&root, "main")).unwrap();
    assert_eq!(w.mark_resolved(Operation::Merge, "a.txt", true).unwrap(), MarkOutcome::Resolved);
    // A stale button for another operation is refused.
    let err = w.abort_operation(Operation::Rebase).unwrap_err();
    assert!(err.contains("merge is in progress now"), "{err}");
    let err = w.mark_resolved(Operation::Merge, "../x", true).unwrap_err();
    assert!(err.contains("not a path inside"), "{err}");
}

#[test]
fn abort_puts_each_operation_back_and_operations_started_elsewhere_are_found() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = diverged();
    let main = head_of(&root, "main");
    let feature = head_of(&root, "feature");
    let repo = open(&root);
    let w = trusted(&repo);

    // Started in a terminal: the app sees it and can abort it.
    let out = std::process::Command::new("git")
        .args(["merge", "--no-edit", "feature"])
        .current_dir(&root)
        .env("GIT_EDITOR", "false")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(repo.status().unwrap().operation, Some(Operation::Merge));
    let state = repo.operation_state().unwrap().unwrap();
    assert_eq!(state.conflicts.len(), 1);
    assert_eq!(state.unsupported, None);
    w.abort_operation(Operation::Merge).unwrap();
    assert_eq!(head_of(&root, "HEAD"), main);
    assert_eq!(repo.status().unwrap().operation, None);

    let out = std::process::Command::new("git")
        .args(["rebase", "main", "feature"])
        .current_dir(&root)
        .env("GIT_EDITOR", "false")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(repo.operation_state().unwrap().unwrap().operation, Operation::Rebase);
    w.abort_operation(Operation::Rebase).unwrap();
    assert_eq!(head_of(&root, "feature"), feature);
    git(&root, &["switch", "-q", "main"]);

    // feature's first commit changed a.txt's first line, as main did.
    let first = head_of(&root, "feature~1");
    let pick = w.pick(PickAction::CherryPick, &first, None, &main).unwrap();
    assert!(matches!(pick, IntegrateOutcome::Stopped { operation: Operation::CherryPick, .. }), "{pick:?}");
    assert_eq!(repo.operation_state().unwrap().unwrap().incoming.unwrap().hash, first);
    w.abort_operation(Operation::CherryPick).unwrap();
    assert_eq!(head_of(&root, "HEAD"), main);

    // Reverting an older commit whose line changed since conflicts.
    commit_file(&root, "a.txt", "LATER\ntwo\n");
    let now = head_of(&root, "HEAD");
    let outcome = w.pick(PickAction::Revert, &main, None, &now).unwrap();
    assert!(matches!(outcome, IntegrateOutcome::Stopped { operation: Operation::Revert, .. }), "{outcome:?}");
    w.abort_operation(Operation::Revert).unwrap();
    assert_eq!(head_of(&root, "HEAD"), now);

    // Nothing in progress: abort and continue are refused.
    assert!(w.abort_operation(Operation::Merge).unwrap_err().contains("No merge is in progress"));
    assert!(w.continue_operation(Operation::Revert).is_err());
}

#[test]
fn a_moved_branch_or_dirty_tree_is_refused_and_an_empty_pick_changes_nothing() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = clean_feature();
    let repo = open(&root);
    let w = trusted(&repo);
    let feature = head_of(&root, "feature");
    let main = head_of(&root, "main");
    let err = w.merge_branch("feature", &main, &main).unwrap_err();
    assert!(err.contains("feature changed since the preview"), "{err}");
    let err = w.merge_branch("feature", &feature, &feature).unwrap_err();
    assert!(err.contains("main changed since the preview"), "{err}");
    std::fs::write(root.join("a.txt"), "dirty\n").unwrap();
    assert!(w.merge_branch("feature", &feature, &main).unwrap_err().contains("not committed"));
    git(&root, &["checkout", "--", "a.txt"]);

    // A clean merge finishes.
    assert!(matches!(w.merge_branch("feature", &feature, &main).unwrap(), IntegrateOutcome::Done { .. }));
    let merged = head_of(&root, "HEAD");
    assert_eq!(w.merge_branch("feature", &feature, &merged).unwrap(), IntegrateOutcome::UpToDate);

    // Picking a commit main already has changes nothing.
    let err = w.pick(PickAction::CherryPick, &feature, None, &merged).unwrap_err();
    assert!(err.contains("already on main"), "{err}");
    assert_eq!(repo.status().unwrap().operation, None);
    assert_eq!(head_of(&root, "HEAD"), merged);

    // A branch checked out in another worktree cannot be rebased.
    git(&root, &["branch", "elsewhere", &main]);
    let wt = root.parent().unwrap().join("wt");
    git(&root, &["worktree", "add", "-q", wt.to_str().unwrap(), "elsewhere"]);
    let preview = repo.integrate_preview(IntegrateAction::Rebase, "elsewhere").unwrap();
    assert!(preview.blocked.unwrap().contains("checked out in the worktree"));
    let err = w.rebase_branch("elsewhere", &main, &merged).unwrap_err();
    assert!(err.contains("checked out in the worktree"), "{err}");
}

#[test]
fn an_untrusted_folder_cannot_merge_or_resolve() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = diverged();
    let repo = open(&root);
    let err = repo.for_writes(|_| Ok(false), CancelFlag::default()).err().unwrap();
    assert_eq!(err, UNTRUSTED);
    // Reads still work in an untrusted folder.
    assert!(repo.integrate_preview(IntegrateAction::Merge, "feature").is_ok());
    assert!(repo.clean_preview().is_ok());
    assert!(repo.gitignore().is_ok());
}

#[test]
fn pull_merges_or_rebases_when_both_sides_moved() {
    if !git_available() {
        return;
    }
    // Clean merge and clean rebase.
    for mode in [PullMode::Merge, PullMode::Rebase] {
        let (_tmp, root, bare) = with_origin();
        let other = other_clone(&bare, "other");
        commit_file(&other, "theirs.txt", "t\n");
        git(&other, &["push", "-q", "origin", "main"]);
        let mine = commit_file(&root, "mine.txt", "m\n");
        let repo = open(&root);
        let outcome = trusted(&repo).pull(mode, false, &quiet()).unwrap();
        match (mode, &outcome) {
            (PullMode::Merge, PullOutcome::Merged { from, to }) => {
                assert_eq!(from, &mine);
                assert_eq!(git(&root, &["rev-parse", &format!("{to}^1")]), mine);
                assert_eq!(log_subjects(&root)[0], "Merge remote-tracking branch 'origin/main' into main");
            }
            (PullMode::Rebase, PullOutcome::Rebased { from, to }) => {
                assert_eq!(from, &mine);
                assert_eq!(git(&root, &["rev-parse", &format!("{to}^")]), head_of(&root, "origin/main"));
            }
            other => panic!("{other:?}"),
        }
        assert!(root.join("theirs.txt").exists() && root.join("mine.txt").exists());
    }
    // With conflicts, each stops for the conflict view.
    for (mode, operation) in [(PullMode::Merge, Operation::Merge), (PullMode::Rebase, Operation::Rebase)] {
        let (_tmp, root, bare) = with_origin();
        let other = other_clone(&bare, "other");
        commit_file(&other, "a.txt", "THEIRS\n");
        git(&other, &["push", "-q", "origin", "main"]);
        commit_file(&root, "a.txt", "MINE\n");
        let repo = open(&root);
        match trusted(&repo).pull(mode, false, &quiet()).unwrap() {
            PullOutcome::Stopped { operation: op, conflicts } => {
                assert_eq!(op, operation);
                assert_eq!(conflicts, ["a.txt"]);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(repo.status().unwrap().operation, Some(operation));
        trusted(&repo).abort_operation(operation).unwrap();
        // A dirty tree is refused before anything is changed.
        std::fs::write(root.join("a.txt"), "dirty\n").unwrap();
        let err = trusted(&repo).pull(mode, false, &quiet()).unwrap_err();
        assert!(err.contains("not committed"), "{err}");
    }
}

#[test]
fn pull_with_rebase_asks_before_stranding_a_merged_branch() {
    if !git_available() {
        return;
    }
    let setup = || {
        let (tmp, root, bare) = with_origin();
        // A branch at the old upstream commit: the rebase keeps it, so it is not named.
        git(&root, &["branch", "behind"]);
        let other = other_clone(&bare, "other");
        commit_file(&other, "theirs.txt", "t\n");
        git(&other, &["push", "-q", "origin", "main"]);
        git(&root, &["switch", "-q", "-c", "session/x"]);
        commit_file(&root, "x.txt", "x\n");
        git(&root, &["switch", "-q", "main"]);
        git(&root, &["merge", "-q", "--no-ff", "--no-edit", "session/x"]);
        (tmp, root)
    };
    let merged_into_main = |root: &Path| git_ok(root, &["merge-base", "--is-ancestor", "session/x", "main"]);

    let (_tmp, root) = setup();
    let before = head_of(&root, "main");
    let repo = open(&root);
    match trusted(&repo).pull(PullMode::Rebase, false, &quiet()).unwrap() {
        PullOutcome::WouldStrand { branches, total } => {
            assert_eq!(branches, ["session/x"]);
            assert_eq!(total, 1);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(head_of(&root, "main"), before, "nothing changes before the user confirms");

    // A merge pull is never held, and keeps the branch merged.
    assert!(matches!(trusted(&repo).pull(PullMode::Merge, false, &quiet()).unwrap(), PullOutcome::Merged { .. }));
    assert!(merged_into_main(&root));

    // Confirmed, the rebase runs and the branch is no longer part of main.
    let (_tmp2, root2) = setup();
    let repo2 = open(&root2);
    assert!(matches!(trusted(&repo2).pull(PullMode::Rebase, true, &quiet()).unwrap(), PullOutcome::Rebased { .. }));
    assert!(!merged_into_main(&root2));
}

#[test]
fn rebase_preview_names_branches_it_would_strand() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = clean_feature();
    git(&root, &["switch", "-q", "feature"]);
    git(&root, &["branch", "part"]);
    commit_file(&root, "g.txt", "g\n");
    git(&root, &["switch", "-q", "main"]);
    let repo = open(&root);
    let rebase = repo.integrate_preview(IntegrateAction::Rebase, "feature").unwrap();
    assert_eq!((rebase.stranded, rebase.stranded_total), (vec!["part".to_string()], 1));
    let merge = repo.integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert_eq!((merge.stranded, merge.stranded_total), (Vec::<String>::new(), 0));
}

/// Whether the git command `args` in `dir` exits with success.
fn git_ok(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .status()
        .expect("run git")
        .success()
}

fn undo_once(repo: &crate::core::git_ops::GitRepo, log: &UndoLog) -> Result<(), String> {
    let last = log.last()?.expect("an action");
    let preview = repo.undo_preview(&last)?;
    if let Some(reason) = preview.refused {
        return Err(reason);
    }
    assert!(!preview.steps.is_empty());
    trusted(repo).undo(&last)?;
    log.remove_last(&last)
}

#[test]
fn undo_reverses_each_kind_and_refuses_once_the_state_moved() {
    if !git_available() {
        return;
    }
    let (tmp, root) = diverged();
    let log = UndoLog::for_checkout(&tmp.path().join("undo"), &root);
    let repo = open(&root);
    // Each action records itself; the test undoes from what it wrote.
    let w = trusted(&repo).with_undo_log(log.clone());
    let record = |action: Recorded| log.record(LoggedAction::now(action, "x".into())).unwrap();

    // Commit: soft, the change stays staged.
    let before = head_of(&root, "HEAD");
    std::fs::write(root.join("n.txt"), "n\n").unwrap();
    w.stage(Some(&["n.txt".to_string()])).unwrap();
    let done = w.commit("add n", false).unwrap();
    let wrote = log.last().unwrap().unwrap();
    assert_eq!(wrote.summary, "Commit \"add n\"");
    assert_eq!(wrote.action, Recorded::BranchMoved { action: MoveAction::Commit, branch: "main".into(), before: Some(before.clone()), after: done.hash });
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "HEAD"), before);
    assert_eq!(repo.status().unwrap().staged.len(), 1, "the change stays staged");

    // Amend: back to the old commit, the added change stays staged.
    let done = w.commit("add n", false).unwrap();
    std::fs::write(root.join("o.txt"), "o\n").unwrap();
    w.stage(Some(&["o.txt".to_string()])).unwrap();
    let amended = w.commit("add n and o", true).unwrap();
    let wrote = log.last().unwrap().unwrap().action;
    assert_eq!(wrote, Recorded::BranchMoved { action: MoveAction::Amend, branch: "main".into(), before: Some(done.hash.clone()), after: amended.hash });
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "HEAD"), done.hash);
    assert_eq!(repo.status().unwrap().staged.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(), ["o.txt"]);
    w.unstage(None).unwrap();
    std::fs::remove_file(root.join("o.txt")).unwrap();

    // A state that moved is refused.
    std::fs::write(root.join("p.txt"), "p\n").unwrap();
    w.stage(Some(&["p.txt".to_string()])).unwrap();
    w.commit("add p", false).unwrap();
    commit_file(&root, "later.txt", "l\n");
    let err = undo_once(&repo, &log).unwrap_err();
    assert!(err.contains("changed since then"), "{err}");
    let main = head_of(&root, "main");

    // Merge: reset --keep, refused with changes in the tree.
    let outcome = w.merge_branch("feature", &head_of(&root, "feature"), &main).unwrap();
    w.keep_side(Operation::Merge, "a.txt", Side::Ours).unwrap();
    let _ = outcome;
    let IntegrateOutcome::Done { before: b, after: a, .. } = w.continue_operation(Operation::Merge).unwrap() else {
        panic!("merge did not finish")
    };
    assert_eq!(log.last().unwrap().unwrap().action, Recorded::BranchMoved { action: MoveAction::Merge, branch: "main".into(), before: Some(b.clone()), after: a });
    std::fs::write(root.join("a.txt"), "dirty\n").unwrap();
    assert!(undo_once(&repo, &log).unwrap_err().contains("not committed"));
    git(&root, &["checkout", "--", "a.txt"]);
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "HEAD"), b);

    // Branch create, rename and delete.
    w.create_branch("made", &super::branches::StartPoint::Head, None).unwrap();
    undo_once(&repo, &log).unwrap();
    assert_eq!(rev(&root, "refs/heads/made"), None);
    w.rename_branch("feature", "renamed").unwrap();
    undo_once(&repo, &log).unwrap();
    assert!(rev(&root, "refs/heads/feature").is_some() && rev(&root, "refs/heads/renamed").is_none());
    let feature = head_of(&root, "feature");
    w.delete_branch("feature", true).unwrap();
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "refs/heads/feature"), feature);

    // Tag create and delete, annotated.
    w.create_tag("v1", &super::branches::StartPoint::Head, Some("one")).unwrap();
    let object = head_of(&root, "refs/tags/v1");
    assert_eq!(log.last().unwrap().unwrap().action, Recorded::TagCreated { name: "v1".into(), object });
    undo_once(&repo, &log).unwrap();
    assert_eq!(rev(&root, "refs/tags/v1"), None);
    git(&root, &["tag", "-a", "-m", "one", "v2"]);
    let object = head_of(&root, "refs/tags/v2");
    w.delete_tag("v2").unwrap();
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "refs/tags/v2"), object);
    // Undoing again once the tag exists is refused.
    record(Recorded::TagDeleted { name: "v2".into(), object });
    assert!(undo_once(&repo, &log).unwrap_err().contains("exists again"));

    // Stash drop: stored again by hash.
    std::fs::write(root.join("a.txt"), "stashed\n").unwrap();
    let hash = w.stash_push(Some("keep me"), false).unwrap();
    let slot = repo.find_stash(&hash).unwrap();
    w.stash_drop(&hash).unwrap();
    undo_once(&repo, &log).unwrap();
    assert_eq!(repo.find_stash(&hash).unwrap().subject, slot.subject);

    // The first commit has nothing to go back to.
    record(Recorded::BranchMoved { action: MoveAction::Commit, branch: "main".into(), before: None, after: head_of(&root, "HEAD") });
    assert!(undo_once(&repo, &log).unwrap_err().contains("first commit"));
}

#[test]
fn undo_of_a_rebase_and_a_cherry_pick_resets_the_branch() {
    if !git_available() {
        return;
    }
    let (tmp, root) = clean_feature();
    let log = UndoLog::for_checkout(&tmp.path().join("undo"), &root);
    let repo = open(&root);
    let w = trusted(&repo).with_undo_log(log.clone());
    let feature = head_of(&root, "feature");
    let outcome = w.rebase_branch("feature", &feature, &head_of(&root, "main")).unwrap();
    let IntegrateOutcome::Done { branch, before, after, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!((branch.as_str(), before.as_str()), ("feature", feature.as_str()));
    let last = log.last().unwrap().unwrap();
    assert_eq!(last.action, Recorded::BranchMoved { action: MoveAction::Rebase, branch, before: Some(before), after });
    let preview = repo.undo_preview(&last).unwrap();
    assert!(preview.steps[0].contains("before the rebase"), "{:?}", preview.steps);
    assert!(preview.steps.iter().any(|s| s == "feature stays checked out."), "{:?}", preview.steps);
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "feature"), feature);

    git(&root, &["switch", "-q", "main"]);
    let main = head_of(&root, "main");
    let IntegrateOutcome::Done { branch, before, after, .. } = w.pick(PickAction::CherryPick, &feature, None, &main).unwrap() else {
        panic!()
    };
    let last = log.last().unwrap().unwrap();
    assert_eq!(last.action, Recorded::BranchMoved { action: MoveAction::CherryPick, branch, before: Some(before), after });
    undo_once(&repo, &log).unwrap();
    assert_eq!(head_of(&root, "main"), main);
    assert!(!root.join("f.txt").exists());
}

#[test]
fn clean_deletes_exactly_the_previewed_files_and_keeps_ignored_files_and_nested_repositories() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
    git(&root, &["add", ".gitignore"]);
    git(&root, &["commit", "-q", "--no-verify", "-m", "ignore"]);
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("new.txt"), "n").unwrap();
    std::fs::write(root.join("sub/deep.txt"), "d").unwrap();
    std::fs::write(root.join("keep.log"), "ignored").unwrap();
    let nested = root.join("inner");
    std::fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "-q"]);
    std::fs::write(nested.join("x.txt"), "x").unwrap();
    let outside = tmp.path().join("outside.txt");
    std::fs::write(&outside, "precious").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();

    let repo = open(&root);
    let preview = repo.clean_preview().unwrap();
    let mut expected = vec!["new.txt".to_string(), "sub/deep.txt".to_string()];
    if cfg!(unix) {
        expected.push("link".to_string());
    }
    let mut files = preview.files.clone();
    files.sort();
    expected.sort();
    assert_eq!(files, expected);
    assert_eq!(preview.nested, ["inner"]);

    // The list changed since the preview: nothing is deleted.
    std::fs::write(root.join("late.txt"), "l").unwrap();
    let err = trusted(&repo).clean(&preview.files).unwrap_err();
    assert!(err.contains("changed since the preview"), "{err}");
    assert!(root.join("new.txt").exists());
    std::fs::remove_file(root.join("late.txt")).unwrap();

    assert_eq!(trusted(&repo).clean(&preview.files).unwrap(), expected.len());
    assert!(!root.join("new.txt").exists() && !root.join("sub/deep.txt").exists());
    assert!(root.join("keep.log").exists(), "ignored files stay");
    assert!(nested.join("x.txt").exists(), "a nested repository stays");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "precious", "a link's target stays");
    assert!(std::fs::symlink_metadata(root.join("link")).is_err(), "the link itself went");
    assert!(root.join("sub").is_dir(), "folders stay");

    // A folder on the way that is a link out of the repository is refused.
    #[cfg(unix)]
    {
        let away = tmp.path().join("away");
        std::fs::create_dir_all(&away).unwrap();
        std::fs::write(away.join("f.txt"), "f").unwrap();
        let top = std::fs::canonicalize(&root).unwrap();
        std::os::unix::fs::symlink(&away, root.join("sneaky")).unwrap();
        let err = super::clean::clean_target(&top, "sneaky/f.txt").unwrap_err();
        assert!(err.contains("link or not a folder"), "{err}");
        assert!(super::clean::clean_target(&top, "inner/x.txt").unwrap_err().contains("another repository"));
        assert!(away.join("f.txt").exists());
    }
}

#[test]
fn the_gitignore_editor_keeps_the_managed_block_byte_for_byte() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let block = format!("{BEGIN_MARKER}\r\n/CLAUDE.md\n.claude/\n{END_MARKER}\n");
    std::fs::write(root.join(".gitignore"), format!("node_modules/\n{block}*.tmp\n")).unwrap();
    let repo = open(&root);
    let view = repo.gitignore().unwrap();
    assert_eq!(view.block.as_deref(), Some(block.as_str()));
    assert_eq!(view.before, "node_modules/\n");
    assert_eq!(view.after, "*.tmp\n");

    trusted(&repo)
        .save_gitignore("node_modules/\ndist/\n", "*.tmp\n*.log\n", view.block.as_deref(), &view.hash)
        .unwrap();
    let text = std::fs::read_to_string(root.join(".gitignore")).unwrap();
    assert_eq!(text, format!("node_modules/\ndist/\n{block}*.tmp\n*.log\n"));

    // A sync changed the block meanwhile: refused, file unchanged.
    let synced = text.replace("/CLAUDE.md\n", "/CLAUDE.md\n/AGENTS.md\n");
    std::fs::write(root.join(".gitignore"), &synced).unwrap();
    let err = trusted(&repo).save_gitignore("x\n", "", view.block.as_deref(), &view.hash).unwrap_err();
    assert!(err.contains("changed while you were editing"), "{err}");
    assert_eq!(std::fs::read_to_string(root.join(".gitignore")).unwrap(), synced);

    // User text cannot hold a marker.
    let view = repo.gitignore().unwrap();
    assert!(trusted(&repo).save_gitignore(&format!("{END_MARKER}\n"), "", view.block.as_deref(), &view.hash).is_err());
    // A change to the user's own lines meanwhile is refused too.
    let edited = format!("{synced}extra/\n");
    std::fs::write(root.join(".gitignore"), &edited).unwrap();
    let err = trusted(&repo).save_gitignore("x\n", "", view.block.as_deref(), &view.hash).unwrap_err();
    assert!(err.contains(".gitignore changed while you were editing"), "{err}");
    assert_eq!(std::fs::read_to_string(root.join(".gitignore")).unwrap(), edited);

    // A link is never followed.
    #[cfg(unix)]
    {
        let outside = root.parent().unwrap().join("elsewhere");
        std::fs::write(&outside, "keep\n").unwrap();
        std::fs::remove_file(root.join(".gitignore")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join(".gitignore")).unwrap();
        assert!(repo.gitignore().unwrap().problem.is_some());
        assert!(trusted(&repo).save_gitignore("x\n", "", None, "").is_err());
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep\n");
    }
}

/// A status read starts four git processes, and the remotes read two,
/// however many remotes there are.
#[cfg(unix)]
#[test]
fn a_status_read_starts_four_git_processes_and_a_remotes_read_two() {
    use std::os::unix::fs::PermissionsExt;
    let Some(install) = crate::core::git_guard::git_install() else {
        return;
    };
    let (tmp, root, _bare) = with_origin();
    for n in 0..4 {
        git(&root, &["remote", "add", &format!("r{n}"), &format!("https://example.invalid/{n}.git")]);
    }
    let calls = tmp.path().join("calls.log");
    let wrapper = tmp.path().join("git-counting");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
            calls.display(),
            install.path_for_tests().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let counting = install.at_path(&wrapper);
    let repo = crate::core::git_ops::GitRepo::open_with(&root, Some(&counting), "test").unwrap().unwrap();
    let count = || std::fs::read_to_string(&calls).map(|t| t.lines().count()).unwrap_or(0);
    let opened = count();
    let status = repo.status().unwrap();
    assert_eq!(count() - opened, 4, "{}", std::fs::read_to_string(&calls).unwrap());
    assert_eq!(status.push_remote.as_deref(), Some("origin"));
    assert_eq!(
        status.push_block,
        Some(crate::core::git_ops::remotes::PushBlock::LocalFolder),
        "origin is a folder on this computer"
    );
    let before = count();
    let remotes = repo.remotes().unwrap();
    assert_eq!(count() - before, 2);
    assert_eq!(remotes.len(), 5);
    assert!(remotes.iter().filter(|r| r.name != "origin").all(|r| r.push_block.is_none()));
    // A rewrite that makes a remote local is seen, as push refuses it.
    git(&root, &["config", &format!("url.{}.pushInsteadOf", tmp.path().display()), "https://example.invalid/"]);
    let remotes = repo.remotes().unwrap();
    assert!(remotes.iter().all(|r| r.push_block.is_some()));
    assert_eq!(
        crate::core::git_ops::remotes::push_block(&repo.push_addresses(), "r1"),
        Some(crate::core::git_ops::remotes::PushBlock::LocalFolder)
    );
}

/// A repository whose own config includes another file, which can sit in
/// the working tree, is left to the terminal for every operation and
/// conflict action, and the conflict banner says why.
#[test]
fn a_repository_config_that_includes_a_file_is_refused_for_operations() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = diverged();
    let repo = open(&root);
    let w = trusted(&repo);
    let main = head_of(&root, "main");
    let feature = head_of(&root, "feature");
    // Started before the include, so there is a conflict to act on.
    w.merge_branch("feature", &feature, &main).unwrap();
    git(&root, &["config", "include.path", "../tracked.gitconfig"]);

    let state = repo.operation_state().unwrap().unwrap();
    assert!(state.unsupported.as_deref().unwrap_or("").contains("includes another file"), "{state:?}");
    for err in [
        w.keep_side(Operation::Merge, "a.txt", Side::Ours).unwrap_err(),
        w.mark_resolved(Operation::Merge, "a.txt", true).map(|_| ()).unwrap_err(),
        w.abort_operation(Operation::Merge).unwrap_err(),
        w.continue_operation(Operation::Merge).map(|_| ()).unwrap_err(),
    ] {
        assert!(err.contains("includes another file"), "{err}");
    }
    assert_eq!(repo.status().unwrap().operation, Some(Operation::Merge), "nothing was changed");
    git(&root, &["merge", "--abort"]);

    let preview = repo.integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert!(preview.blocked.unwrap().contains("includes another file"));
    assert!(w.merge_branch("feature", &feature, &main).unwrap_err().contains("includes another file"));
    assert!(w.pick(PickAction::CherryPick, &feature, None, &main).unwrap_err().contains("includes another file"));

    // Without the include it may run again. A conditional include counts too.
    git(&root, &["config", "--unset", "include.path"]);
    assert_eq!(repo.config_includes_refusal().unwrap(), None);
    git(&root, &["config", "includeIf.onbranch:main.path", "x.gitconfig"]);
    assert!(repo.config_includes_refusal().unwrap().is_some());
}

/// A paused operation whose state files would make Continue run more
/// than plain picks is left to the terminal: every conflict action is
/// refused and nothing runs. The three ways in: an `exec` line in the
/// rebase todo, a rebase strategy that is not built in, and a sequencer
/// options file naming one.
#[cfg(unix)]
#[test]
fn a_paused_sequence_that_would_run_a_program_is_left_to_the_terminal() {
    if !git_available() {
        return;
    }
    let refused = |root: &Path, operation: Operation, marks: &Path| {
        let repo = open(root);
        let state = repo.operation_state().unwrap().unwrap();
        let reason = state.unsupported.clone().expect("unsupported");
        let w = trusted(&repo);
        for err in [
            w.continue_operation(operation).map(|_| ()).unwrap_err(),
            w.abort_operation(operation).unwrap_err(),
            w.keep_side(operation, "a.txt", Side::Ours).unwrap_err(),
            w.mark_resolved(operation, "a.txt", true).map(|_| ()).unwrap_err(),
        ] {
            assert_eq!(err, reason);
        }
        assert!(!marks.join("ran").exists(), "a program ran");
        reason
    };

    // 1. exec in the rest of a rebase's todo list.
    let (tmp, root) = diverged();
    let marks = tmp.path().to_path_buf();
    let main = head_of(&root, "main");
    trusted(&open(&root)).rebase_branch("feature", &head_of(&root, "feature"), &main).unwrap();
    let todo = root.join(".git/rebase-merge/git-rebase-todo");
    let rest = std::fs::read_to_string(&todo).unwrap();
    std::fs::write(&todo, format!("exec touch '{}/ran'\n{rest}", marks.display())).unwrap();
    assert!(refused(&root, Operation::Rebase, &marks).contains("\"exec\""));

    // 2. A strategy that names a program in the working tree.
    std::fs::write(&todo, rest).unwrap();
    assert_eq!(open(&root).operation_state().unwrap().unwrap().unsupported, None, "plain picks are fine");
    std::fs::write(root.join(".git/rebase-merge/strategy"), "../../evil\n").unwrap();
    assert!(refused(&root, Operation::Rebase, &marks).contains("merge strategy"));
    std::fs::write(root.join(".git/rebase-merge/strategy"), "ort\n").unwrap();
    std::fs::write(root.join(".git/rebase-merge/strategy_opts"), " --theirs").unwrap();
    assert!(refused(&root, Operation::Rebase, &marks).contains("merge strategy"));

    // 3. A cherry-pick sequence whose options name a strategy program.
    let (tmp, root) = diverged();
    let marks = tmp.path().to_path_buf();
    let out = std::process::Command::new("git")
        .args(["cherry-pick", "feature~1", "feature"])
        .current_dir(&root)
        .env("GIT_EDITOR", "false")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let opts = root.join(".git/sequencer/opts");
    let mut text = std::fs::read_to_string(&opts).unwrap_or_default();
    assert_eq!(open(&root).operation_state().unwrap().unwrap().unsupported, None, "{text}");
    text.push_str("[options]\n\tstrategy = ./git-merge-x/evil\n");
    std::fs::write(&opts, &text).unwrap();
    assert!(refused(&root, Operation::CherryPick, &marks).contains("merge strategy"));

    // A state file that is a FIFO is read as no value, without blocking.
    let fifo = tmp.path().join("fifo");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    assert_eq!(crate::core::git_ops::operation::read_state_line(&fifo), None);
}

/// Commit signing runs for merges, cherry-picks and reverts from the Git
/// area. When it fails, git's own error comes back: not "stopped on 0
/// conflicts", and not "already here".
#[test]
fn a_signing_failure_returns_gits_error() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = clean_feature();
    git(&root, &["config", "commit.gpgSign", "true"]);
    git(&root, &["config", "gpg.program", "false"]);
    let repo = open(&root);
    let w = trusted(&repo);
    let main = head_of(&root, "main");
    let err = w.merge_branch("feature", &head_of(&root, "feature"), &main).unwrap_err();
    assert!(err.contains("sign") || err.contains("gpg"), "{err}");
    if repo.status().unwrap().operation.is_some() {
        git(&root, &["merge", "--abort"]);
    }
    let err = w.pick(PickAction::CherryPick, &head_of(&root, "feature"), None, &main).unwrap_err();
    assert!(!err.contains("already"), "{err}");
    assert!(err.contains("sign") || err.contains("gpg"), "{err}");
}

/// A cherry-pick resolved to no change cannot be continued, which would
/// need an empty commit. Skip goes on instead.
#[test]
fn an_empty_pick_is_skipped_not_continued() {
    if !git_available() {
        return;
    }
    let (tmp, root) = diverged();
    let log = UndoLog::for_checkout(&tmp.path().join("undo"), &root);
    let repo = open(&root);
    let w = trusted(&repo).with_undo_log(log.clone());
    let main = head_of(&root, "main");
    let pick = w.pick(PickAction::CherryPick, &head_of(&root, "feature~1"), None, &main).unwrap();
    assert!(matches!(pick, IntegrateOutcome::Stopped { .. }), "{pick:?}");
    assert_eq!(log.pending().unwrap().map(|p| p.before), Some(main.clone()), "the app started it");
    w.keep_side(Operation::CherryPick, "a.txt", Side::Ours).unwrap();
    let state = repo.operation_state().unwrap().unwrap();
    assert!(state.empty);
    let err = w.continue_operation(Operation::CherryPick).unwrap_err();
    assert!(err.contains("Skip this commit"), "{err}");
    let skipped = w.skip_operation(Operation::CherryPick).unwrap();
    assert!(matches!(skipped, IntegrateOutcome::Done { .. }), "{skipped:?}");
    assert_eq!(log.last().unwrap(), None, "a skip that moved nothing is not recorded");
    assert_eq!(log.pending().unwrap(), None);
    assert_eq!(repo.status().unwrap().operation, None);
    assert_eq!(head_of(&root, "HEAD"), main);
    assert!(w.skip_operation(Operation::Merge).is_err());
}

/// merge.ff = false makes the preview say "merge commit" and the merge
/// make one, whatever branch.<name>.mergeOptions says.
#[test]
fn the_merge_follows_merge_ff_as_the_preview_says() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "f.txt", "f\n");
    git(&root, &["switch", "-q", "main"]);
    git(&root, &["config", "merge.ff", "false"]);
    git(&root, &["config", "branch.main.mergeOptions", "--ff-only"]);
    let repo = open(&root);
    let preview = repo.integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert!(!preview.fast_forward);
    trusted(&repo).merge_branch("feature", &preview.branch_head, &preview.current_head).unwrap();
    assert_eq!(git(&root, &["rev-parse", "HEAD^2"]), preview.branch_head, "a merge commit");

    git(&root, &["config", "merge.ff", "only"]);
    git(&root, &["switch", "-q", "feature"]);
    commit_file(&root, "g.txt", "g\n");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "m.txt", "m\n");
    let preview = repo.integrate_preview(IntegrateAction::Merge, "feature").unwrap();
    assert!(preview.blocked.unwrap().contains("merge.ff to only"));
}

/// Clear the trap marks, run `action`, and fail when any hook or editor
/// ran, except reference-transaction for remote-tracking refs: a pull's
/// fetch step updates refs only, so it keeps the trusted hooks, as a fetch
/// does (Phase 3). The merge or rebase step runs none.
fn only_fetch_hooks<T>(marks: &Path, action: impl FnOnce() -> T) -> T {
    for entry in std::fs::read_dir(marks).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let out = action();
    let others: Vec<String> = ran(marks).into_iter().filter(|h| h != "reference-transaction").collect();
    assert!(others.is_empty(), "something ran: {others:?}");
    let refs = std::fs::read_to_string(marks.join("reference-transaction")).unwrap_or_default();
    // The fetch brings a new commit in every caller, so the trap must have
    // seen its remote-tracking ref: proof the trap is live.
    assert!(refs.lines().any(|r| r == "refs/remotes/origin/main"), "the fetch's ref update was not seen: {refs:?}");
    assert!(refs.lines().all(|r| r.starts_with("refs/remotes/")), "a hook saw a local ref update: {refs}");
    out
}

/// Pull with a merge or a rebase runs no hook and opens no editor: a clean
/// merge, which would fire pre-merge-commit, prepare-commit-msg,
/// commit-msg and post-merge, and a conflicting merge or rebase, continued.
#[test]
fn pull_with_merge_or_rebase_runs_no_hook_and_opens_no_editor() {
    if !git_available() {
        return;
    }
    let setup = |theirs: &str, mine: &str| {
        let (tmp, root, bare) = with_origin();
        let marks = plant_traps(&root);
        git(&root, &["push", "-q", "--no-verify", "origin", "main"]);
        let other = other_clone(&bare, "other");
        commit_file(&other, theirs, "THEIRS\n");
        git(&other, &["push", "-q", "--no-verify", "origin", "main"]);
        commit_file(&root, mine, "MINE\n");
        (tmp, root, marks)
    };
    // Clean: the merge commit is made in the same command.
    let (_tmp, root, marks) = setup("theirs.txt", "mine.txt");
    let repo = open(&root);
    let outcome = only_fetch_hooks(&marks, || trusted(&repo).pull(PullMode::Merge, false, &quiet()).unwrap());
    assert!(matches!(outcome, PullOutcome::Merged { .. }), "{outcome:?}");
    assert_eq!(git(&root, &["rev-list", "--count", "--merges", "HEAD^!"]), "1");

    for (mode, operation) in [(PullMode::Merge, Operation::Merge), (PullMode::Rebase, Operation::Rebase)] {
        let (_tmp, root, marks) = setup("a.txt", "a.txt");
        let repo = open(&root);
        let w = trusted(&repo);
        let outcome = only_fetch_hooks(&marks, || w.pull(mode, false, &quiet()).unwrap());
        assert!(matches!(outcome, PullOutcome::Stopped { .. }), "{outcome:?}");
        without_traps(&marks, || w.keep_side(operation, "a.txt", Side::Theirs).unwrap());
        let done = without_traps(&marks, || w.continue_operation(operation).unwrap());
        assert!(matches!(done, IntegrateOutcome::Done { .. }), "{done:?}");
    }
}

/// Undo's "before" for an operation finished by Continue comes only from
/// the app's own record of starting it, never from rebase-merge/orig-head.
/// An operation started outside the app, with a planted orig-head, is not
/// recorded at all.
#[test]
fn continue_takes_undos_start_from_the_apps_log_not_the_repository() {
    if !git_available() {
        return;
    }
    let (tmp, root) = diverged();
    let log = UndoLog::for_checkout(&tmp.path().join("undo"), &root);
    let repo = open(&root);
    let w = trusted(&repo).with_undo_log(log.clone());
    let main = head_of(&root, "main");
    let feature = head_of(&root, "feature");
    let first = head_of(&root, "main~1");
    w.rebase_branch("feature", &feature, &main).unwrap();
    assert_eq!(log.pending().unwrap().map(|p| p.before), Some(feature.clone()));
    // The repository now claims feature started at main~1. git checks
    // orig-head against the branch when it finishes, so both are planted.
    std::fs::write(root.join(".git/rebase-merge/orig-head"), format!("{first}\n")).unwrap();
    git(&root, &["update-ref", "refs/heads/feature", &first]);
    w.keep_side(Operation::Rebase, "a.txt", Side::Theirs).unwrap();
    let IntegrateOutcome::Done { before, not_undoable, .. } = w.continue_operation(Operation::Rebase).unwrap() else {
        panic!("not finished")
    };
    assert_eq!((before.as_str(), not_undoable), (feature.as_str(), None));
    match log.last().unwrap().unwrap().action {
        Recorded::BranchMoved { before, .. } => assert_eq!(before, Some(feature.clone()), "not the planted orig-head"),
        other => panic!("{other:?}"),
    }
    assert_eq!(log.pending().unwrap(), None);

    // Started in a terminal, with a planted orig-head: finished, not recorded.
    let recorded = log.last().unwrap();
    git(&root, &["switch", "-q", "-c", "topic", &first]);
    commit_file(&root, "a.txt", "TOPIC\n");
    git(&root, &["switch", "-q", "main"]);
    let out = std::process::Command::new("git")
        .args(["rebase", "main", "topic"])
        .current_dir(&root)
        .env("GIT_EDITOR", "false")
        .output()
        .unwrap();
    assert!(!out.status.success());
    // The repository's state says topic started at feature's commit; git
    // checks orig-head against the branch, so both are planted.
    std::fs::write(root.join(".git/rebase-merge/orig-head"), format!("{feature}\n")).unwrap();
    git(&root, &["update-ref", "refs/heads/topic", &feature]);
    w.keep_side(Operation::Rebase, "a.txt", Side::Theirs).unwrap();
    match w.continue_operation(Operation::Rebase).unwrap() {
        IntegrateOutcome::Done { not_undoable, .. } => assert!(not_undoable.unwrap().contains("started outside the Git area")),
        other => panic!("{other:?}"),
    }
    assert_eq!(log.last().unwrap(), recorded, "nothing new to undo");
}

/// Git's own merge finds one of the same branch that began after the
/// checks, so the operation in progress is not this caller's to abort.
#[test]
fn a_merge_somebody_else_started_first_is_never_claimed_as_our_own() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = diverged();
    let (main, feature) = (head_of(&root, "main"), head_of(&root, "feature"));
    let started = std::process::Command::new("git").args(["merge", "feature"]).current_dir(&root).output().unwrap();
    assert!(!started.status.success());
    let repo = open(&root);
    let w = trusted(&repo);
    let merge = w.run_merge("feature", &feature, "main", &main).unwrap();
    assert!(!merge.own, "{merge:?}");
    assert_eq!(conflicts_of(&merge.outcome), ["a.txt"]);

    // The same when the other merge has no conflict left.
    std::fs::write(root.join("a.txt"), "BOTH\ntwo\n").unwrap();
    git(&root, &["add", "a.txt"]);
    assert!(matches!(w.run_merge("feature", &feature, "main", &main), Err(MergeRefusal::Failed(_))));
    assert!(root.join(".git/MERGE_HEAD").exists());

    let blocked = Err(MergeRefusal::Blocked(IntegrateBlock::OperationInProgress));
    assert_eq!(w.try_merge_branch("feature", &feature, "main", &main), blocked);
    git(&root, &["merge", "--abort"]);
    assert!(w.run_merge("feature", &feature, "main", &main).unwrap().own);
}

#[test]
fn an_unattended_merge_is_refused_on_another_branch() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = clean_feature();
    let (main, feature) = (head_of(&root, "main"), head_of(&root, "feature"));
    git(&root, &["switch", "-q", "-c", "hotfix"]);
    let repo = open(&root);
    let w = trusted(&repo);
    let refused = Err(MergeRefusal::OtherBranch("hotfix".into()));
    assert_eq!(w.try_merge_branch("feature", &feature, "main", &main), refused);
    assert_eq!(head_of(&root, "hotfix"), main);
    git(&root, &["switch", "-q", "main"]);
    assert!(matches!(w.try_merge_branch("feature", &feature, "main", &main), Ok(IntegrateOutcome::Done { .. })));
}

/// Somebody else's merge of the same commit that began after the look for
/// one, so `already_merging` is false. git died on it, or never ran.
#[test]
fn a_merge_that_began_in_between_is_never_ours_to_abort() {
    if !git_available() {
        return;
    }
    let died = || RunFailure { message: "died".into(), locked: None, started: true, code: Some(128) };
    let not_run = || RunFailure { message: "locked".into(), locked: Some("a.lock".into()), started: false, code: None };

    let (_tmp, root) = clean_feature();
    let feature = head_of(&root, "feature");
    git(&root, &["merge", "-q", "--no-commit", "--no-ff", "feature"]);
    let repo = open(&root);
    let w = trusted(&repo);
    assert_eq!(w.after_failed_merge(died(), false, &feature), Err(MergeRefusal::UnfinishedInDoubt("died".into())));
    let locked = Err(MergeRefusal::Locked { reason: "locked".into(), lock: "a.lock".into() });
    assert_eq!(w.after_failed_merge(not_run(), false, &feature), locked);

    let (_tmp, root) = diverged();
    let feature = head_of(&root, "feature");
    let started = std::process::Command::new("git").args(["merge", "feature"]).current_dir(&root).output().unwrap();
    assert!(!started.status.success());
    let repo = open(&root);
    let w = trusted(&repo);
    for failure in [died(), not_run()] {
        let (outcome, own) = w.after_failed_merge(failure, false, &feature).unwrap();
        assert_eq!(conflicts_of(&outcome), ["a.txt"]);
        assert!(!own);
    }
}

/// The lock appeared after the look for it, so git changed the files first.
/// Changes of the command that holds a lock are not taken for the merge's.
#[test]
fn a_fast_forward_stopped_by_the_branch_lock_reports_what_it_left() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit_file(&root, "f.txt", "f\n");
    git(&root, &["switch", "-q", "main"]);
    let (main, feature) = (head_of(&root, "main"), head_of(&root, "feature"));
    std::fs::write(root.join(".git/refs/heads/main.lock"), "").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);
    let left = w.run_merge("feature", &feature, "main", &main).unwrap_err();
    assert!(matches!(&left, MergeRefusal::LeftChanges { reason, staged: 1, unstaged: 0 } if reason.contains("main.lock")), "{left:?}");

    std::fs::remove_file(root.join(".git/refs/heads/main.lock")).unwrap();
    git(&root, &["reset", "-q", "--merge"]);
    std::fs::write(root.join("own.txt"), "own\n").unwrap();
    git(&root, &["add", "own.txt"]);
    let locked = RunFailure { message: "m".into(), locked: Some("l".into()), started: true, code: Some(128) };
    let refused = Err(MergeRefusal::Locked { reason: "m".into(), lock: "l".into() });
    assert_eq!(w.after_failed_merge(locked, false, &feature), refused);
}
