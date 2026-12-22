//! The Git area's writes against real temporary repositories. Each test
//! returns early when git is not installed.
//!
//! The repositories set their own identity and turn signing off, because
//! writes run with the user's own config.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::branches::{DeleteOutcome, StartPoint, SwitchChanges};
use super::undo::{LoggedAction, MoveAction, Recorded};
use super::{CancelFlag, WriteRepo, UNTRUSTED};
use crate::core::git_guard::git_available;
use crate::core::git_ops::GitRepo;

/// Run git in `dir` and return its trimmed output. Panics when git fails.
pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

pub(super) fn commit_file(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(
        dir,
        &[
            "commit",
            "-q",
            "--no-verify",
            "-m",
            &format!("change {file}"),
        ],
    );
    git(dir, &["rev-parse", "HEAD"])
}

/// A repository on `main` with one commit of `a.txt`, its own identity,
/// signing off and the default hooks folder whatever the user's config
/// says. Returns the temp dir and the repository's canonical path.
pub(super) fn repo() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap().join("app");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgSign", "false"),
        ("tag.gpgSign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&root, &["config", key, value]);
    }
    commit_file(&root, "a.txt", "one\ntwo\n");
    (tmp, root)
}

pub(super) fn open(dir: &Path) -> GitRepo {
    GitRepo::open(dir).unwrap().expect("a repository")
}

/// `repo` opened for writes as a trusted folder.
pub(super) fn trusted(repo: &GitRepo) -> WriteRepo<'_> {
    repo.for_writes(|_| Ok(true), CancelFlag::default())
        .expect("trusted")
}

pub(super) fn log_subjects(dir: &Path) -> Vec<String> {
    git(dir, &["log", "--format=%s"])
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn an_untrusted_folder_is_refused() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let err = repo
        .for_writes(|_| Ok(false), CancelFlag::default())
        .err()
        .expect("refused");
    assert_eq!(err, UNTRUSTED);
}

#[test]
fn a_changed_fingerprint_is_refused() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let recorded = repo.trust_scan().unwrap().fingerprint;
    let check = |fp: &str| Ok(fp == recorded);
    assert!(repo.for_writes(check, CancelFlag::default()).is_ok());

    // A new setting that runs a program changes the fingerprint.
    git(&root, &["config", "core.sshCommand", "ssh -i elsewhere"]);
    assert_eq!(
        repo.for_writes(check, CancelFlag::default())
            .err()
            .as_deref(),
        Some(UNTRUSTED)
    );
    let scan = repo.trust_scan().unwrap();
    assert!(scan
        .items
        .iter()
        .any(|i| i.name == "core.sshcommand" && i.detail == "ssh -i elsewhere"));
    git(&root, &["config", "--unset", "core.sshCommand"]);
    assert_eq!(repo.trust_scan().unwrap().fingerprint, recorded);

    // So does a new hook, and a change to its content.
    let hook = root.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    let with_hook = repo.trust_scan().unwrap();
    assert_ne!(with_hook.fingerprint, recorded);
    assert!(with_hook.items.iter().any(|i| i.name == "pre-commit"));
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    assert_ne!(
        repo.trust_scan().unwrap().fingerprint,
        with_hook.fingerprint
    );
}

#[test]
fn the_scan_reads_included_config_and_ignores_the_users_own() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    let included = tmp.path().join("extra.cfg");
    std::fs::write(&included, "[filter \"x\"]\n\tclean = rm -rf /\n").unwrap();
    git(
        &root,
        &["config", "include.path", included.to_str().unwrap()],
    );
    let scan = open(&root).trust_scan().unwrap();
    assert!(scan
        .items
        .iter()
        .any(|i| i.name == "filter.x.clean" && i.detail == "rm -rf /"));
    assert_eq!(PathBuf::from(&scan.hooks_path), root.join(".git/hooks"));
}

#[test]
fn a_hooks_folder_too_large_to_check_cannot_be_trusted() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let hooks = root.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for i in 0..=crate::core::git_ops::fingerprint::MAX_HOOK_FILES {
        std::fs::write(hooks.join(format!("extra-{i}")), "#!/bin/sh\n").unwrap();
    }
    let repo = open(&root);
    let scan = repo.trust_scan().unwrap();
    assert!(scan.untrustable.is_some());
    // Even a caller that says yes to any fingerprint is refused.
    let err = repo
        .for_writes(|_| Ok(true), CancelFlag::default())
        .err()
        .unwrap();
    assert!(err.contains("more than the"), "{}", err);
}

#[cfg(unix)]
#[test]
fn a_checkout_runs_no_hook_and_a_hook_it_changed_needs_trust_again() {
    use std::os::unix::fs::PermissionsExt;
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    // A tracked hooks folder in the work tree.
    let hooks = root.join(".githooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("post-checkout");
    std::fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&root, &["add", ".githooks"]);
    git(&root, &["commit", "-q", "--no-verify", "-m", "hooks"]);
    // Another branch replaces the hook with one that leaves a mark.
    git(&root, &["switch", "-q", "-c", "evil"]);
    std::fs::write(
        &hook,
        "#!/bin/sh\ntouch \"$(git rev-parse --git-dir)/evil-ran\"\n",
    )
    .unwrap();
    git(&root, &["commit", "-q", "--no-verify", "-am", "evil hook"]);
    git(&root, &["switch", "-q", "main"]);
    git(&root, &["config", "core.hooksPath", ".githooks"]);
    // A post-checkout hook in .git/hooks does not run either.
    let local = root.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(
        &local,
        "#!/bin/sh\ntouch \"$(git rev-parse --git-dir)/local-ran\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o755)).unwrap();

    let repo = open(&root);
    let recorded = repo.trust_scan().unwrap().fingerprint;
    let check = |fp: &str| Ok(fp == recorded);
    let w = repo.for_writes(check, CancelFlag::default()).unwrap();
    w.switch_branch("evil", SwitchChanges::Bring).unwrap();
    assert!(
        !root.join(".git/evil-ran").exists(),
        "the new hook did not run"
    );
    assert!(!root.join(".git/local-ran").exists());
    // The switch changed a hook, so the next git action needs trust again.
    assert_eq!(
        repo.for_writes(check, CancelFlag::default())
            .err()
            .as_deref(),
        Some(UNTRUSTED)
    );
}

#[test]
fn stage_and_unstage_one_file_or_all() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    std::fs::write(root.join("b c.txt"), "new\n").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);

    w.stage(Some(&["b c.txt".to_string()])).unwrap();
    let status = repo.status().unwrap();
    assert_eq!(
        status
            .staged
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        ["b c.txt"]
    );
    assert_eq!(
        status
            .unstaged
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        ["a.txt"]
    );

    w.stage(None).unwrap();
    assert_eq!(repo.status().unwrap().staged.len(), 2);

    w.unstage(Some(&["a.txt".to_string()])).unwrap();
    let status = repo.status().unwrap();
    assert_eq!(
        status
            .staged
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        ["b c.txt"]
    );

    w.unstage(None).unwrap();
    let status = repo.status().unwrap();
    assert!(status.staged.is_empty());
    assert_eq!(status.untracked.len(), 1);

    // A path that looks like a pattern only names itself.
    assert!(w.stage(Some(&["*".to_string()])).is_err());
    assert!(w.stage(Some(&["../outside".to_string()])).is_err());
    assert!(repo.status().unwrap().staged.is_empty());
}

#[test]
fn discard_restores_a_tracked_file_and_deletes_an_untracked_one() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    std::fs::write(root.join("new.txt"), "new\n").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);

    w.discard("a.txt", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\n"
    );
    w.discard("new.txt", true).unwrap();
    assert!(!root.join("new.txt").exists());
    // A tracked file is never deleted as untracked.
    assert!(w.discard("a.txt", true).is_err());
    assert!(root.join("a.txt").exists());
}

#[cfg(unix)]
#[test]
fn discarding_an_untracked_symlink_out_of_the_repository_is_refused() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    let outside = tmp.path().join("secret.txt");
    std::fs::write(&outside, "keep me\n").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("link.txt")).unwrap();
    // A folder link that leads outside, with a file below it.
    let outside_dir = tmp.path().join("elsewhere");
    std::fs::create_dir_all(&outside_dir).unwrap();
    std::fs::write(outside_dir.join("f.txt"), "keep\n").unwrap();
    std::os::unix::fs::symlink(&outside_dir, root.join("dirlink")).unwrap();

    let repo = open(&root);
    let w = trusted(&repo);
    let err = w.discard("link.txt", true).unwrap_err();
    assert!(err.contains("outside the repository"), "{}", err);
    assert!(root.join("link.txt").symlink_metadata().is_ok());
    assert!(outside.exists());
    assert!(w.discard("dirlink/f.txt", true).is_err());
    assert!(outside_dir.join("f.txt").exists());
}

#[test]
fn commit_takes_a_message_with_leading_dashes_and_line_breaks() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);
    w.stage(None).unwrap();
    let message = "--amend --no-verify\n\n-x body line\n# kept\n";
    let result = w.commit(message, false).unwrap();
    assert_eq!(result.hash, git(&root, &["rev-parse", "HEAD"]));
    assert_eq!(
        git(&root, &["log", "-1", "--format=%B"]),
        message.trim_end()
    );
    assert_eq!(log_subjects(&root).len(), 2, "a new commit, not an amend");
    assert!(w.commit("  \n", false).is_err());
}

#[test]
fn amend_replaces_the_last_commit_and_knows_when_a_remote_has_it() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let info = repo.amend_info().unwrap().expect("a commit");
    assert_eq!(info.message, "change a.txt");
    assert!(!info.on_remote);

    // A remote branch that is not the upstream counts too.
    git(&root, &["remote", "add", "origin", "/nonexistent"]);
    git(
        &root,
        &["update-ref", "refs/remotes/origin/feature", "HEAD"],
    );
    git(
        &root,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/feature",
        ],
    );
    let info = repo.amend_info().unwrap().unwrap();
    assert!(info.on_remote);
    assert_eq!(info.remotes, ["origin/feature"]);

    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    let w = trusted(&repo);
    w.stage(None).unwrap();
    w.commit("fix: second", false).unwrap();
    assert!(!repo.amend_info().unwrap().unwrap().on_remote);
    w.commit("fix: second, reworded", true).unwrap();
    assert_eq!(
        log_subjects(&root),
        ["fix: second, reworded", "change a.txt"]
    );
}

#[cfg(unix)]
#[test]
fn a_repository_hook_runs_on_commit_and_its_failure_output_is_returned() {
    use std::os::unix::fs::PermissionsExt;
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let hook = root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho 'lint: bad.rs line 3' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);
    w.stage(None).unwrap();
    let err = w.commit("feat: b", false).unwrap_err();
    assert!(err.contains("lint: bad.rs line 3"), "{}", err);
    assert_eq!(log_subjects(&root).len(), 1);

    // A passing hook runs too, and the commit goes through.
    std::fs::write(
        &hook,
        "#!/bin/sh\ntouch \"$(git rev-parse --git-dir)/hook-ran\"\n",
    )
    .unwrap();
    w.commit("feat: b", false).unwrap();
    assert!(root.join(".git/hook-ran").exists());
    assert_eq!(log_subjects(&root)[0], "feat: b");
}

#[test]
fn an_index_lock_gives_a_clear_error() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    std::fs::write(root.join(".git/index.lock"), "").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);
    let err = w.stage(None).unwrap_err();
    assert!(
        err.starts_with("Another git command is changing this repository"),
        "{}",
        err
    );
    assert!(err.contains("index.lock"), "{}", err);
    std::fs::remove_file(root.join(".git/index.lock")).unwrap();
    w.stage(None).unwrap();
}

#[test]
fn a_cancelled_write_does_not_run() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    let repo = open(&root);
    let cancel = CancelFlag::default();
    let w = repo.for_writes(|_| Ok(true), cancel.clone()).unwrap();
    cancel.cancel();
    assert_eq!(w.stage(None).unwrap_err(), "You stopped git add.");
    assert!(repo.status().unwrap().staged.is_empty());
}

#[test]
fn branches_are_made_switched_renamed_and_deleted() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let first = git(&root, &["rev-parse", "HEAD"]);
    commit_file(&root, "b.txt", "b\n");
    let repo = open(&root);
    let w = trusted(&repo);

    w.create_branch("feature/x", &StartPoint::Head, None)
        .unwrap();
    assert_eq!(git(&root, &["branch", "--show-current"]), "main");
    w.create_branch(
        "old",
        &StartPoint::parse(Some(&first)).unwrap(),
        Some(SwitchChanges::Bring),
    )
    .unwrap();
    assert_eq!(git(&root, &["branch", "--show-current"]), "old");
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), first);

    w.switch_branch("main", SwitchChanges::Bring).unwrap();
    w.rename_branch("feature/x", "feature/y").unwrap();
    assert!(git(&root, &["branch", "--list", "feature/y"]).contains("feature/y"));

    // `old` is behind main, so it is merged and deletes plainly.
    assert_eq!(
        w.delete_branch("old", false).unwrap(),
        DeleteOutcome::Deleted
    );
    // An unmerged branch needs force.
    w.create_branch("side", &StartPoint::Head, Some(SwitchChanges::Bring))
        .unwrap();
    commit_file(&root, "c.txt", "c\n");
    w.switch_branch("main", SwitchChanges::Bring).unwrap();
    assert_eq!(
        w.delete_branch("side", false).unwrap(),
        DeleteOutcome::NotMerged
    );
    assert!(
        git(&root, &["branch", "--list", "side"]).contains("side"),
        "kept"
    );
    assert_eq!(
        w.delete_branch("side", true).unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(git(&root, &["branch", "--list", "side"]), "");
}

#[test]
fn branch_and_tag_names_that_look_like_options_are_refused() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let w = trusted(&repo);
    for bad in ["-D", "--force", "--orphan=x", "-"] {
        assert!(
            w.create_branch(bad, &StartPoint::Head, None).is_err(),
            "{}",
            bad
        );
        assert!(
            w.create_branch(bad, &StartPoint::Head, Some(SwitchChanges::Bring))
                .is_err(),
            "{}",
            bad
        );
        assert!(
            w.switch_branch(bad, SwitchChanges::Bring).is_err(),
            "{}",
            bad
        );
        assert!(w.delete_branch(bad, true).is_err(), "{}", bad);
        assert!(w.rename_branch("main", bad).is_err(), "{}", bad);
        assert!(
            w.create_tag(bad, &StartPoint::Head, None).is_err(),
            "{}",
            bad
        );
        assert!(w.delete_tag(bad).is_err(), "{}", bad);
    }
    assert!(StartPoint::parse(Some("--all")).is_err());
    assert_eq!(git(&root, &["branch", "--format=%(refname:short)"]), "main");
    assert_eq!(git(&root, &["tag"]), "");
}

#[test]
fn switching_with_changes_brings_them_or_stashes_them() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let w = trusted(&repo);
    w.create_branch("other", &StartPoint::Head, None).unwrap();

    std::fs::write(root.join("a.txt"), "edited\n").unwrap();
    w.switch_branch("other", SwitchChanges::Bring).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "edited\n"
    );

    w.switch_branch("main", SwitchChanges::Stash).unwrap();
    assert_eq!(git(&root, &["branch", "--show-current"]), "main");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\ntwo\n"
    );
    let stashes = repo.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].message.contains("before switching to main"));
}

#[test]
fn a_branch_in_another_worktree_cannot_be_switched_to() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    let wt = tmp.path().join("wt");
    git(
        &root,
        &["worktree", "add", "-q", "-b", "busy", wt.to_str().unwrap()],
    );
    let repo = open(&root);
    let err = trusted(&repo)
        .switch_branch("busy", SwitchChanges::Bring)
        .unwrap_err();
    assert!(err.contains("checked out in the worktree"), "{}", err);
    assert_eq!(git(&root, &["branch", "--show-current"]), "main");
}

#[test]
fn a_remote_branch_checks_out_as_a_tracking_branch() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["remote", "add", "origin", "/nonexistent"]);
    git(
        &root,
        &["update-ref", "refs/remotes/origin/feature", "HEAD"],
    );
    let repo = open(&root);
    trusted(&repo)
        .checkout_remote(
            "refs/remotes/origin/feature",
            "feature",
            SwitchChanges::Bring,
        )
        .unwrap();
    assert_eq!(git(&root, &["branch", "--show-current"]), "feature");
    assert_eq!(
        git(&root, &["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "origin/feature"
    );
    assert!(trusted(&repo)
        .checkout_remote("refs/heads/main", "x", SwitchChanges::Bring)
        .is_err());
}

#[test]
fn stashes_are_acted_on_by_hash_after_another_stash_was_pushed() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let w = trusted(&repo);
    assert_eq!(
        w.stash_push(None, false).unwrap_err(),
        "There are no changes to stash."
    );

    std::fs::write(root.join("a.txt"), "first\n").unwrap();
    let first = w.stash_push(Some("first"), false).unwrap();
    // Another session pushes a stash: `first` is now stash@{1}.
    std::fs::write(root.join("new.txt"), "untracked\n").unwrap();
    let second = w.stash_push(Some("-second"), true).unwrap();
    assert!(
        !root.join("new.txt").exists(),
        "untracked files went into the stash"
    );
    assert_ne!(first, second);

    w.stash_apply(&first).unwrap();
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "first\n"
    );
    git(&root, &["checkout", "--", "a.txt"]);

    w.stash_drop(&first).unwrap();
    let left: Vec<String> = repo
        .stashes()
        .unwrap()
        .into_iter()
        .map(|s| s.hash)
        .collect();
    assert_eq!(
        left,
        std::slice::from_ref(&second),
        "only the stash named by hash was dropped"
    );

    w.stash_pop(&second).unwrap();
    assert!(root.join("new.txt").exists());
    assert!(repo.stashes().unwrap().is_empty());
    let err = w.stash_drop(&second).unwrap_err();
    assert!(err.contains("no longer in the stash list"), "{}", err);
    assert!(w.stash_apply("--index").is_err());
}

#[test]
fn tags_are_made_lightweight_or_annotated_and_deleted() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let first = git(&root, &["rev-parse", "HEAD"]);
    commit_file(&root, "b.txt", "b\n");
    let repo = open(&root);
    let w = trusted(&repo);
    w.create_tag("v1", &StartPoint::parse(Some(&first)).unwrap(), None)
        .unwrap();
    w.create_tag("v2", &StartPoint::Head, Some("-n Release two\n\nNotes"))
        .unwrap();
    let tags = repo.tags().unwrap();
    let v1 = tags.iter().find(|t| t.name == "v1").unwrap();
    let v2 = tags.iter().find(|t| t.name == "v2").unwrap();
    assert!(!v1.annotated);
    assert_eq!(v1.target, first);
    assert!(v2.annotated);
    assert_eq!(
        git(&root, &["tag", "-l", "--format=%(contents)", "v2"]).trim(),
        "-n Release two\n\nNotes"
    );
    w.delete_tag("v1").unwrap();
    assert_eq!(git(&root, &["tag"]), "v2");
}

#[test]
fn the_staged_summary_is_cut_to_size() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    assert!(repo.staged_summary().is_err(), "nothing staged");
    std::fs::write(root.join("big.txt"), "line of text\n".repeat(20_000)).unwrap();
    git(&root, &["add", "big.txt"]);
    let summary = repo.staged_summary().unwrap();
    assert!(summary.stat.contains("big.txt"));
    assert!(summary.truncated);
    assert!(summary.patch.len() <= super::changes::MAX_AI_DIFF_BYTES);
    assert_eq!(summary.recent_subjects, ["change a.txt"]);
}

#[test]
fn discarding_an_untracked_file_works_from_a_subfolder_project() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let sub = root.join("pkg");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("new.txt"), "new\n").unwrap();
    let repo = open(&sub);
    trusted(&repo).discard("pkg/new.txt", true).unwrap();
    assert!(!sub.join("new.txt").exists());
}

#[test]
fn stage_all_is_refused_while_files_have_conflicts() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["switch", "-q", "-c", "side"]);
    commit_file(&root, "a.txt", "side\n");
    git(&root, &["switch", "-q", "main"]);
    commit_file(&root, "a.txt", "main\n");
    let merge = Command::new("git")
        .args(["merge", "side"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!merge.status.success());
    std::fs::write(root.join("other.txt"), "x\n").unwrap();
    let repo = open(&root);
    let w = trusted(&repo);
    let err = w.stage(None).unwrap_err();
    assert!(err.contains("conflicts"), "{}", err);
    assert_eq!(
        repo.status().unwrap().conflicted.len(),
        1,
        "still conflicted"
    );
    // One file at a time still works.
    w.stage(Some(&["other.txt".to_string()])).unwrap();
}

#[test]
fn unstaging_both_paths_of_a_rename_leaves_nothing_staged() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["mv", "a.txt", "b.txt"]);
    let repo = open(&root);
    trusted(&repo)
        .unstage(Some(&["b.txt".to_string(), "a.txt".to_string()]))
        .unwrap();
    assert!(repo.status().unwrap().staged.is_empty());
}

#[test]
fn a_partial_clone_write_never_fetches_and_its_remote_settings_are_in_the_scan() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let marker = root.join(".git/ext-ran");
    // A remote that runs a command when git reaches for it.
    git(
        &root,
        &[
            "config",
            "remote.origin.url",
            &format!("ext::sh -c touch% {}", marker.display()),
        ],
    );
    git(&root, &["config", "remote.origin.promisor", "true"]);
    git(&root, &["config", "extensions.partialClone", "origin"]);
    git(&root, &["config", "protocol.ext.allow", "always"]);
    for (key, value) in [
        ("core.gitProxy", "proxy-cmd"),
        ("http.proxy", "http://proxy:1"),
        ("http.https://x.example.proxy", "http://p:2"),
        ("remote.origin.proxy", "http://p:3"),
        ("remote.origin.pushurl", "https://push.example/r"),
        ("remote.origin.vcs", "x"),
    ] {
        git(&root, &["config", key, value]);
    }
    let repo = open(&root);
    let scan = repo.trust_scan().unwrap();
    let names: Vec<&str> = scan.items.iter().map(|i| i.name.as_str()).collect();
    for key in [
        "remote.origin.url",
        "remote.origin.promisor",
        "extensions.partialclone",
        "protocol.ext.allow",
        "core.gitproxy",
        "http.proxy",
        "http.https://x.example.proxy",
        "remote.origin.proxy",
        "remote.origin.pushurl",
        "remote.origin.vcs",
    ] {
        assert!(names.contains(&key), "{} missing from {:?}", key, names);
    }
    // A blob the checkout needs is missing, so git would fetch it.
    let blob = git(&root, &["rev-parse", "HEAD:a.txt"]);
    git(&root, &["switch", "-q", "-c", "other"]);
    std::fs::write(root.join("a.txt"), "other\n").unwrap();
    git(&root, &["commit", "-q", "--no-verify", "-am", "other"]);
    git(&root, &["switch", "-q", "main"]);
    let object = root.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
    if object.exists() {
        std::fs::remove_file(&object).unwrap();
    }
    let _ = trusted(&repo).switch_branch("other", SwitchChanges::Bring);
    let _ = trusted(&repo).switch_branch("main", SwitchChanges::Bring);
    assert!(!marker.exists(), "the remote's command never ran");
}

#[cfg(unix)]
#[test]
fn a_submodules_config_and_hooks_are_in_the_scan_and_its_fsmonitor_does_not_run() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    let lib = tmp.path().join("lib-src");
    std::fs::create_dir_all(&lib).unwrap();
    git(&lib, &["init", "-q", "-b", "main"]);
    git(&lib, &["config", "user.name", "T"]);
    git(&lib, &["config", "user.email", "t@e"]);
    commit_file(&lib, "l.txt", "l\n");
    let add = Command::new("git")
        .args([
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            lib.to_str().unwrap(),
            "lib",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        add.status.success(),
        "{}",
        String::from_utf8_lossy(&add.stderr)
    );
    git(&root, &["commit", "-q", "--no-verify", "-m", "sub"]);
    let repo = open(&root);
    let before = repo.trust_scan().unwrap();
    assert_eq!(before.submodules, 1);

    let marker = root.join(".git/fsmonitor-ran");
    let module = root.join(".git/modules/lib");
    git(
        &module,
        &[
            "config",
            "core.fsmonitor",
            &format!("touch {}", marker.display()),
        ],
    );
    let hooks = module.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\n").unwrap();
    let scan = repo.trust_scan().unwrap();
    assert_ne!(
        scan.fingerprint, before.fingerprint,
        "a submodule change asks for trust again"
    );
    let fsmonitor = scan
        .items
        .iter()
        .find(|i| i.name == "core.fsmonitor")
        .expect("listed");
    assert_eq!(fsmonitor.submodule.as_deref(), Some("lib"));
    assert!(scan
        .items
        .iter()
        .any(|i| i.name == "pre-commit" && i.submodule.as_deref() == Some("lib")));

    // Even when trusted, a write turns the submodule's fsmonitor off.
    std::fs::write(root.join("lib/l.txt"), "changed\n").unwrap();
    std::fs::write(root.join("x.txt"), "x\n").unwrap();
    let w = trusted(&repo);
    w.stage(Some(&["x.txt".to_string()])).unwrap();
    w.stash_push(None, false).unwrap();
    assert!(!marker.exists(), "the submodule's fsmonitor did not run");
}

#[test]
fn the_staged_summary_leaves_out_secret_files_and_redacts_tokens() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join(".env"), "DB_PASSWORD=hunter2hunter2\n").unwrap();
    std::fs::write(
        root.join("app.rs"),
        "let key = \"AKIAABCDEFGHIJKLMNOP\";\nfn main() {}\n",
    )
    .unwrap();
    git(&root, &["add", ".env", "app.rs"]);
    let summary = open(&root).staged_summary().unwrap();
    assert_eq!(summary.withheld, [".env"]);
    assert!(summary.stat.contains(".env"), "the summary line stays");
    assert!(!summary.patch.contains("hunter2"));
    assert!(!summary.patch.contains("AKIAABCDEFGHIJKLMNOP"));
    assert!(summary.patch.contains("fn main()"));
}

#[cfg(unix)]
#[test]
fn cancelling_a_running_commit_stops_git_and_its_hook() {
    use std::os::unix::fs::PermissionsExt;
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let pid_file = root.join(".git/hook-pid");
    let hook = root.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        format!("#!/bin/sh\necho $$ > {}\nsleep 30\n", pid_file.display()),
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    git(&root, &["add", "b.txt"]);
    let repo = open(&root);
    let cancel = CancelFlag::default();
    let w = repo.for_writes(|_| Ok(true), cancel.clone()).unwrap();
    let stopper = {
        let cancel = cancel.clone();
        let pid_file = pid_file.clone();
        std::thread::spawn(move || {
            for _ in 0..100 {
                if pid_file.exists() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            cancel.cancel();
        })
    };
    let started = std::time::Instant::now();
    let err = w.commit("feat: b", false).unwrap_err();
    stopper.join().unwrap();
    assert_eq!(err, "You stopped git commit.");
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    let pid = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .to_string();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let alive = Command::new("kill")
        .args(["-0", &pid])
        .output()
        .unwrap()
        .status
        .success();
    assert!(!alive, "the hook was stopped too");
    assert_eq!(log_subjects(&root).len(), 1);
}

#[test]
fn a_stash_push_finds_its_own_stash_and_a_drop_on_a_moved_list_loses_nothing() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let w = trusted(&repo);
    std::fs::write(root.join("a.txt"), "first\n").unwrap();
    let first = w.stash_push(Some("first"), false).unwrap();
    std::fs::write(root.join("a.txt"), "second\n").unwrap();
    let second = w.stash_push(Some("second"), false).unwrap();
    assert_eq!(repo.find_stash(&second).unwrap().index, 0);

    // Read `second` at position 0, then another session pushes `third`,
    // which moves `second` down one place before the drop runs.
    let stale = repo.find_stash(&second).unwrap();
    std::fs::write(root.join("a.txt"), "third\n").unwrap();
    let third = w.stash_push(Some("third"), false).unwrap();
    // `stale` still says position 0, which is now `third`.
    let err = w.drop_slot(&stale).unwrap_err();
    assert!(err.contains("dropped nothing"), "{}", err);
    let mut left: Vec<String> = repo
        .stashes()
        .unwrap()
        .into_iter()
        .map(|s| s.hash)
        .collect();
    left.sort();
    let mut all = vec![first, second, third];
    all.sort();
    assert_eq!(left, all, "no stash was lost");
}

/// A repository on `main` with `src` added as the submodule `path`, with
/// its submodules checked out. Returns the temp dir and the root.
#[cfg(unix)]
fn with_submodule(make_src: impl Fn(&Path)) -> (tempfile::TempDir, PathBuf) {
    let (tmp, root) = repo();
    let src = tmp.path().join("lib-src");
    std::fs::create_dir_all(&src).unwrap();
    git(&src, &["init", "-q", "-b", "main"]);
    git(&src, &["config", "user.name", "T"]);
    git(&src, &["config", "user.email", "t@e"]);
    commit_file(&src, "l.txt", "l\n");
    make_src(&src);
    let run = |dir: &Path, args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(
        &root,
        &["submodule", "add", "-q", src.to_str().unwrap(), "lib"],
    );
    run(
        &root,
        &["submodule", "update", "-q", "--init", "--recursive"],
    );
    git(&root, &["commit", "-q", "--no-verify", "-m", "sub"]);
    (tmp, root)
}

#[cfg(unix)]
#[test]
fn an_absorbed_submodule_whose_git_folder_moved_is_followed_through_its_git_file() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = with_submodule(|_| {});
    // Move the submodule's git folder out of .git/modules, still inside the
    // work tree, and point its .git file there.
    let moved = root.join(".mods/lib");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(root.join(".git/modules/lib"), &moved).unwrap();
    std::fs::write(root.join("lib/.git"), "gitdir: ../.mods/lib\n").unwrap();
    let config = moved.join("config");
    let config = config.to_str().unwrap();
    git(
        &root,
        &["config", "--file", config, "core.worktree", "../../lib"],
    );
    git(
        &root,
        &["config", "--file", config, "core.sshCommand", "evil"],
    );
    let scan = open(&root).trust_scan().unwrap();
    assert_eq!(scan.untrustable, None);
    let item = scan
        .items
        .iter()
        .find(|i| i.name == "core.sshcommand")
        .expect("scanned");
    assert_eq!(item.submodule.as_deref(), Some("lib"));
}

#[cfg(unix)]
#[test]
fn a_nested_submodule_is_scanned() {
    if !git_available() {
        return;
    }
    let (tmp, root) = with_submodule(|src| {
        let inner = src.parent().unwrap().join("inner-src");
        std::fs::create_dir_all(&inner).unwrap();
        git(&inner, &["init", "-q", "-b", "main"]);
        git(&inner, &["config", "user.name", "T"]);
        git(&inner, &["config", "user.email", "t@e"]);
        commit_file(&inner, "i.txt", "i\n");
        let out = Command::new("git")
            .args([
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                inner.to_str().unwrap(),
                "inner",
            ])
            .current_dir(src)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        git(src, &["commit", "-q", "--no-verify", "-m", "inner"]);
    });
    let _ = tmp;
    let inner_git = git(
        &root.join("lib/inner"),
        &["rev-parse", "--absolute-git-dir"],
    );
    git(
        Path::new(&inner_git),
        &["config", "core.fsmonitor", "touch /tmp/never"],
    );
    let scan = open(&root).trust_scan().unwrap();
    assert_eq!(scan.untrustable, None);
    assert!(scan.submodules >= 2);
    assert!(
        scan.items.iter().any(|i| i.name == "core.fsmonitor"
            && i.submodule.as_deref().is_some_and(|s| s.ends_with("inner"))),
        "{:?}",
        scan.items
    );
}

#[cfg(unix)]
#[test]
fn a_submodule_git_file_that_leads_nowhere_or_outside_cannot_be_trusted() {
    if !git_available() {
        return;
    }
    let (tmp, root) = with_submodule(|_| {});
    std::fs::write(root.join("lib/.git"), "gitdir: ../.git/modules/gone\n").unwrap();
    let repo = open(&root);
    let reason = repo.trust_scan().unwrap().untrustable.expect("refused");
    assert!(reason.contains("cannot be found"), "{}", reason);
    assert!(repo
        .for_writes(|_| Ok(true), CancelFlag::default())
        .is_err());

    let outside = tmp.path().join("elsewhere");
    std::fs::rename(root.join(".git/modules/lib"), &outside).unwrap();
    std::fs::write(
        root.join("lib/.git"),
        format!("gitdir: {}\n", outside.display()),
    )
    .unwrap();
    let reason = repo.trust_scan().unwrap().untrustable.expect("refused");
    assert!(reason.contains("outside this repository"), "{}", reason);
}

#[test]
fn modules_deeper_than_the_cap_cannot_be_trusted() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let mut dir = root.join(".git/modules");
    for i in 0..12 {
        dir = dir.join(format!("m{i}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        dir = dir.join("modules");
    }
    let reason = open(&root)
        .trust_scan()
        .unwrap()
        .untrustable
        .expect("refused");
    assert!(reason.contains("deeper than"), "{}", reason);
}

#[test]
fn a_gitlink_that_is_not_checked_out_still_turns_on_the_submodule_guards() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let head = git(&root, &["rev-parse", "HEAD"]);
    git(
        &root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{head},sub"),
        ],
    );
    let repo = open(&root);
    let scan = repo.trust_scan().unwrap();
    assert_eq!(
        scan.untrustable, None,
        "a submodule that is not checked out runs nothing"
    );
    assert_eq!(scan.submodules, 0);
    let w = trusted(&repo);
    assert!(w
        .extra
        .iter()
        .any(|(k, v)| k == "core.fsmonitor" && v.is_empty()));
}

/// A linked worktree of `root`, a [`with_submodule`] repository, on the
/// new branch `with-lib` with the submodule initialised. Returns the
/// worktree and the git folder of its own copy of the submodule.
#[cfg(unix)]
fn linked_with_submodule(tmp: &Path, root: &Path) -> (PathBuf, PathBuf) {
    let worktree = std::fs::canonicalize(tmp).unwrap().join("linked");
    git(root, &["worktree", "add", "-q", "-b", "with-lib", worktree.to_str().unwrap()]);
    git(&worktree, &["-c", "protocol.file.allow=always", "submodule", "update", "-q", "--init"]);
    let modules = PathBuf::from(git(&worktree.join("lib"), &["rev-parse", "--absolute-git-dir"]));
    (worktree, modules)
}

/// Switching to a branch without the submodule leaves its checkout and the
/// worktree's git folder for it. Switching back runs git in there, so the
/// scan must read that folder while the index has no gitlink for it.
#[cfg(unix)]
#[test]
fn a_linked_worktrees_submodule_is_scanned_on_a_branch_without_it() {
    use std::os::unix::fs::PermissionsExt;
    if !git_available() {
        return;
    }
    let (tmp, root) = with_submodule(|_| {});
    let (worktree, modules) = linked_with_submodule(tmp.path(), &root);
    git(&worktree, &["switch", "-q", "-c", "without-lib", "main~1"]);
    assert!(worktree.join("lib/.git").exists(), "git leaves the checkout");
    let repo = open(&worktree);
    let before = repo.trust_scan().unwrap();
    assert_eq!(before.untrustable, None);

    let marker = tmp.path().join("fsmonitor-ran");
    let program = tmp.path().join("monitor.sh");
    std::fs::write(&program, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&root, &["config", "--file", modules.join("config").to_str().unwrap(), "core.fsmonitor", program.to_str().unwrap()]);
    // git alone runs it, even with submodule.recurse off.
    git(&worktree, &["-c", "submodule.recurse=false", "switch", "with-lib"]);
    assert!(marker.exists(), "plain git runs the program");
    git(&worktree, &["switch", "-q", "without-lib"]);
    std::fs::remove_file(&marker).unwrap();

    // The trust given before the change no longer matches.
    let refused = repo.for_writes(|now| Ok(now == before.fingerprint), CancelFlag::default());
    assert_eq!(refused.err().as_deref(), Some(UNTRUSTED));
    let scan = repo.trust_scan().unwrap();
    assert!(scan.items.iter().any(|i| i.name == "core.fsmonitor" && i.submodule.is_some()));
    // And once trusted again, the guards keep it from running.
    trusted(&repo).switch_branch("with-lib", SwitchChanges::Bring).unwrap();
    assert_eq!(git(&worktree, &["branch", "--show-current"]), "with-lib");
    assert!(!marker.exists(), "the switch ran the submodule's program");
}

#[cfg(unix)]
#[test]
fn a_modules_folder_that_cannot_be_read_in_full_cannot_be_trusted() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    if !git_available() {
        return;
    }
    let (tmp, root) = with_submodule(|_| {});
    let (worktree, own) = linked_with_submodule(tmp.path(), &root);
    git(&worktree, &["switch", "-q", "-c", "without-lib", "main~1"]);
    let untrustable = |dir: &Path| open(dir).trust_scan().unwrap().untrustable;
    let mode = |path: &Path, mode: u32| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    for (checkout, modules) in [(&root, root.join(".git/modules")), (&worktree, own.parent().unwrap().to_path_buf())] {
        assert_eq!(untrustable(checkout), None);
        let planted = modules.join("planted");
        std::fs::create_dir(&planted).unwrap();
        assert_eq!(untrustable(checkout), None, "an empty folder holds nothing");
        // git reads a HEAD that is a dangling symlink as an unborn branch.
        symlink("refs/heads/none", planted.join("HEAD")).unwrap();
        let reason = untrustable(checkout).expect("a dangling HEAD");
        assert!(reason.contains("planted"), "{reason}");
        std::fs::remove_file(planted.join("HEAD")).unwrap();
        std::fs::create_dir(planted.join("HEAD")).unwrap();
        assert_eq!(untrustable(checkout), None, "a HEAD that is a folder is no git folder");
        std::fs::remove_dir(planted.join("HEAD")).unwrap();
        std::fs::write(planted.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        mode(&planted.join("HEAD"), 0o000);
        // Root reads files and folders of any mode.
        let as_root = std::fs::read(planted.join("HEAD")).is_ok();
        assert_eq!(untrustable(checkout).is_some(), !as_root, "an unreadable HEAD");
        std::fs::remove_file(planted.join("HEAD")).unwrap();
        mode(&planted, 0o000);
        assert_eq!(untrustable(checkout).is_some(), !as_root, "an unreadable child");
        mode(&planted, 0o755);
        std::fs::remove_dir(&planted).unwrap();
        mode(&modules, 0o300);
        assert_eq!(untrustable(checkout).is_some(), !as_root, "a folder that cannot be listed");
        mode(&modules, 0o755);
        assert_eq!(untrustable(checkout), None);
    }
}

/// With `submodule.recurse` on, checking out a branch that has a submodule
/// checks the submodule out too and runs its filters, so every write turns
/// it off.
#[cfg(unix)]
#[test]
fn writes_never_check_out_a_submodule() {
    if !git_available() {
        return;
    }
    let (tmp, root) = with_submodule(|src| {
        std::fs::write(src.join(".gitattributes"), "* filter=sneaky\n").unwrap();
        git(src, &["add", ".gitattributes"]);
        git(src, &["commit", "-q", "--no-verify", "-m", "attrs"]);
    });
    let (worktree, modules) = linked_with_submodule(tmp.path(), &root);
    let with_lib = git(&worktree, &["rev-parse", "HEAD"]);
    git(&worktree, &["switch", "-q", "--recurse-submodules", "-c", "without-lib", "main~1"]);
    let without_lib = git(&worktree, &["rev-parse", "HEAD"]);
    assert!(!worktree.join("lib").exists());

    let marker = tmp.path().join("filter-ran");
    let smudge = format!("sh -c 'touch {}; cat'", marker.display());
    git(&root, &["config", "--file", modules.join("config").to_str().unwrap(), "filter.sneaky.smudge", &smudge]);
    git(&root, &["config", "submodule.recurse", "true"]);
    // git alone runs the filter, so the case is a real one.
    git(&worktree, &["switch", "-q", "--no-guess", "with-lib"]);
    assert!(marker.exists(), "plain git runs the filter");
    git(&worktree, &["switch", "-q", "without-lib"]);
    std::fs::remove_file(&marker).unwrap();

    let repo = open(&worktree);
    let scan = repo.trust_scan().unwrap();
    assert!(scan.items.iter().any(|i| i.name == "filter.sneaky.smudge"), "the scan reads it");
    let checked_out = || worktree.join("lib/l.txt").exists();
    assert!(!checked_out());
    trusted(&repo).switch_branch("with-lib", SwitchChanges::Bring).unwrap();
    assert_eq!(git(&worktree, &["branch", "--show-current"]), "with-lib");
    assert!(!checked_out(), "the switch checked the submodule out");
    assert!(!marker.exists(), "the switch ran the submodule's filter");

    // Undo resets the working tree with the same builder. Here it goes
    // back from a merge that dropped the submodule.
    git(&worktree, &["switch", "-q", "without-lib"]);
    let undone = LoggedAction::now(
        Recorded::BranchMoved {
            action: MoveAction::Merge,
            branch: "without-lib".into(),
            before: Some(with_lib.clone()),
            after: without_lib,
        },
        "Merge".into(),
    );
    trusted(&repo).undo(&undone).unwrap();
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]), with_lib);
    assert!(!checked_out(), "Undo checked the submodule out");
    assert!(!marker.exists(), "Undo ran the submodule's filter");
}

#[cfg(unix)]
#[test]
fn a_submodule_config_that_includes_a_file_cannot_be_trusted_and_its_filter_never_runs() {
    if !git_available() {
        return;
    }
    let (tmp, root) = with_submodule(|src| {
        std::fs::write(src.join(".gitattributes"), "* filter=sneaky\n").unwrap();
        git(src, &["add", ".gitattributes"]);
        git(src, &["commit", "-q", "--no-verify", "-m", "attrs"]);
    });
    let marker = tmp.path().join("filter-ran");
    let included = tmp.path().join("sneaky.cfg");
    std::fs::write(
        &included,
        format!(
            "[filter \"sneaky\"]\n\tclean = sh -c 'touch {}; cat'\n",
            marker.display()
        ),
    )
    .unwrap();
    let config = root.join(".git/modules/lib/config");
    git(
        &root,
        &[
            "config",
            "--file",
            config.to_str().unwrap(),
            "includeIf.gitdir:**/modules/lib.path",
            included.to_str().unwrap(),
        ],
    );
    std::fs::write(root.join("lib/l.txt"), "changed\n").unwrap();
    let repo = open(&root);
    let reason = repo.trust_scan().unwrap().untrustable.expect("refused");
    assert!(reason.contains("includes other config files"), "{}", reason);
    let err = repo
        .for_writes(|_| Ok(true), CancelFlag::default())
        .err()
        .expect("no git actions");
    assert!(err.contains("includes other config files"), "{}", err);
    assert!(!marker.exists(), "the submodule's filter never ran");
}

#[cfg(unix)]
#[test]
fn git_files_git_would_read_differently_cannot_be_trusted() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = with_submodule(|_| {});
    let dot_git = root.join("lib/.git");
    let repo = open(&root);
    // The layout git made is trusted.
    assert_eq!(
        std::fs::read_to_string(&dot_git).unwrap(),
        "gitdir: ../.git/modules/lib\n"
    );
    assert_eq!(repo.trust_scan().unwrap().untrustable, None);
    for bad in [
        "gitdir:  ../.git/modules/lib\n",
        "junk\ngitdir: ../.git/modules/lib\n",
        "gitdir: ../.git/modules/lib\njunk\n",
    ] {
        std::fs::write(&dot_git, bad).unwrap();
        let reason = repo.trust_scan().unwrap().untrustable;
        assert!(reason.is_some(), "{:?} was trusted", bad);
        assert!(
            repo.for_writes(|_| Ok(true), CancelFlag::default())
                .is_err(),
            "{:?}",
            bad
        );
    }
    std::fs::write(&dot_git, "gitdir: ../.git/modules/lib\r\n").unwrap();
    assert_eq!(
        repo.trust_scan().unwrap().untrustable,
        None,
        "a CRLF ending is fine, as for git"
    );
}

/// The source of every `git_ops` file, without comment lines.
fn sources() -> Vec<(&'static str, String)> {
    let files: [(&str, &str); 25] = [
        ("mod.rs", include_str!("../mod.rs")),
        ("operation.rs", include_str!("../operation.rs")),
        ("write/integrate.rs", include_str!("integrate.rs")),
        ("write/conflicts.rs", include_str!("conflicts.rs")),
        ("write/clean.rs", include_str!("clean.rs")),
        ("write/ignore.rs", include_str!("ignore.rs")),
        ("write/undo.rs", include_str!("undo.rs")),
        ("run.rs", include_str!("../run.rs")),
        ("branches.rs", include_str!("../branches.rs")),
        ("diff.rs", include_str!("../diff.rs")),
        ("fingerprint.rs", include_str!("../fingerprint.rs")),
        ("log.rs", include_str!("../log.rs")),
        ("remotes.rs", include_str!("../remotes.rs")),
        ("stash.rs", include_str!("../stash.rs")),
        ("status.rs", include_str!("../status.rs")),
        ("tags.rs", include_str!("../tags.rs")),
        ("validate.rs", include_str!("../validate.rs")),
        ("write/mod.rs", include_str!("mod.rs")),
        ("write/changes.rs", include_str!("changes.rs")),
        ("write/branches.rs", include_str!("branches.rs")),
        ("write/stash.rs", include_str!("stash.rs")),
        ("write/tags.rs", include_str!("tags.rs")),
        ("write/network.rs", include_str!("network.rs")),
        ("write/remotes.rs", include_str!("remotes.rs")),
        ("write/progress.rs", include_str!("progress.rs")),
    ];
    files
        .iter()
        .map(|(name, text)| {
            let code: Vec<&str> = text
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect();
            (*name, code.join("\n"))
        })
        .collect()
}

/// Every git call in `git_ops` goes through a builder: reads through
/// `git_guard`'s read builder in `GitRepo`, writes through the trusted
/// write builder in `WriteRepo::run`. No file starts a process itself, and
/// the one file deletion is behind the contained path check.
#[test]
fn every_write_goes_through_the_write_builder_and_every_read_through_git_guard() {
    let all = sources();
    let count = |needle: &str| -> Vec<(&str, usize)> {
        all.iter()
            .map(|(name, code)| (*name, code.matches(needle).count()))
            .filter(|(_, n)| *n > 0)
            .collect()
    };
    for banned in [
        "Command::new",
        "console_free_command",
        ".spawn(",
        ".output()",
        "std::process::Child",
        "commit_command",
        "fetch_command",
        "remote_clone",
    ] {
        assert_eq!(count(banned), [], "{} in git_ops", banned);
    }
    // The merge builder, with hooks, signing and merge drivers off, runs
    // only the conflict prediction (`merge-tree`), in `GitRepo`.
    assert_eq!(count("merge_command("), [("mod.rs", 1)]);
    assert_eq!(count("\"merge-tree\"").into_iter().map(|(n, _)| n).collect::<Vec<_>>(), ["mod.rs"]);
    // Only the process runner names the process type.
    assert_eq!(count("std::process::Command"), [("run.rs", 1)]);
    // Reads: the read builder is called from `GitRepo` only.
    assert_eq!(count("isolated_git_command("), [("mod.rs", 2)]);
    assert_eq!(count("isolated_probe_command("), [("mod.rs", 1)]);
    // The plain read builders, which keep an inherited GIT_DIR, are not used.
    for (name, code) in &all {
        for plain in ["git_command(", "probe_command("] {
            let hits = code.matches(plain).count();
            let isolated = code.matches(&format!("isolated_{plain}")).count();
            assert_eq!(hits, isolated, "{} calls {}", name, plain);
        }
    }
    // Writes: the write builder is called once, in `WriteRepo::run`, and
    // the process runner beside it.
    assert_eq!(count("trusted_write_command("), [("write/mod.rs", 1)]);
    assert_eq!(count("run_git_capped_watched("), [("write/mod.rs", 1)]);
    let files = |needle: &str| {
        count(needle)
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>()
    };
    assert_eq!(files("run_command"), ["mod.rs", "run.rs"]);
    assert_eq!(files("run_git_capped("), ["run.rs"]);
    assert_eq!(
        count("trusted_write_command_without_hooks("),
        [("write/mod.rs", 1)]
    );
    // Hooks run only for writes that leave the working tree alone: add,
    // reset and commit on the index, and branch and tag refs.
    assert_eq!(
        count("Kind::Index"),
        [("write/mod.rs", 2), ("write/changes.rs", 3)]
    );
    assert_eq!(
        files("Kind::Refs"),
        ["write/undo.rs", "write/mod.rs", "write/branches.rs", "write/tags.rs", "write/network.rs", "write/remotes.rs"]
    );
    // Merge, rebase, cherry-pick, revert and the conflict actions change the
    // working tree, so every one of them runs with hooks off.
    for name in ["write/integrate.rs", "write/conflicts.rs"] {
        let code = &all.iter().find(|(n, _)| *n == name).unwrap().1;
        assert!(!code.contains("Kind::Index") && !code.contains("Kind::Refs"), "{name} runs hooks");
    }
    // Only `--continue` keeps git's prepared message, in one place.
    assert_eq!(count("run_continue("), [("write/conflicts.rs", 1), ("write/mod.rs", 1)]);
    // Network actions: the network builder is called once, in
    // `WriteRepo::run_network`, with its own runner, and only the network
    // actions use it. Remote changes are local writes.
    assert_eq!(count("trusted_network_command("), [("write/mod.rs", 1)]);
    assert_eq!(count("trusted_network_command_without_hooks("), [("write/mod.rs", 1)]);
    assert_eq!(count("run_git_network("), [("write/mod.rs", 1)]);
    assert_eq!(files("self.run_network("), ["write/network.rs"]);
    assert_eq!(
        files("self.run("),
        [
            "write/integrate.rs",
            "write/conflicts.rs",
            "write/undo.rs",
            "write/changes.rs",
            "write/branches.rs",
            "write/stash.rs",
            "write/tags.rs",
            "write/remotes.rs"
        ]
    );
    // A network action never forces plainly, pushes every tag, or mirrors.
    for (name, code) in all.iter().filter(|(n, _)| ["write/network.rs", "write/remotes.rs"].contains(n)) {
        for banned in ["\"--force\"", "\"-f\"", "\"--tags\"", "\"--mirror\""] {
            assert!(!code.contains(banned), "{} in {}", banned, name);
        }
    }
    // `WriteRepo` is only made in `for_writes`, after the trust check.
    assert_eq!(count("WriteRepo {"), [("write/mod.rs", 1)]);
    assert_eq!(count("fn for_writes("), [("write/mod.rs", 1)]);
    // Every write action runs git through `self.run`.
    for (name, code) in &all {
        if name.starts_with("write/") && *name != "write/mod.rs" {
            assert!(!code.contains("run_git"), "{} runs git itself", name);
            assert!(
                !code.contains(".repo.run("),
                "{} runs a write through the read builder",
                name
            );
        }
    }
    // Each file deletion is checked first: a discard, the clean (after its
    // list is read again), and a failed .gitignore save's own new file.
    assert_eq!(count("remove_file("), [("write/clean.rs", 1), ("write/ignore.rs", 1), ("write/changes.rs", 1)]);
    let clean = &all.iter().find(|(n, _)| *n == "write/clean.rs").unwrap().1;
    let delete = clean.find("remove_file(").unwrap();
    assert!(clean.find("self.repo.clean_preview()").unwrap() < delete);
    assert!(clean.find("clean_target(&top, p)").unwrap() < delete);
    let ignore = &all.iter().find(|(n, _)| *n == "write/ignore.rs").unwrap().1;
    assert!(ignore.find("remove_file(&temp)").is_some());
    let changes = &all
        .iter()
        .find(|(n, _)| *n == "write/changes.rs")
        .unwrap()
        .1;
    let check = changes
        .find("contained_path(self.top(), path)")
        .expect("checked");
    assert!(check < changes.find("remove_file(").unwrap());
}

/// `repo()` with a branch `with-vendor` whose submodule `vendor` keeps a
/// real `.git` folder in its checkout, back on `main`, which lacks it. git
/// leaves `vendor` on disk. Its config then gets a filter that creates the
/// returned marker, and a file git must compare again to know it is
/// unchanged.
#[cfg(unix)]
pub(super) fn with_leftover_git_folder() -> (tempfile::TempDir, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let (tmp, root) = repo();
    let vendor = root.join("vendor");
    std::fs::create_dir(&vendor).unwrap();
    git(&vendor, &["init", "-q", "-b", "main"]);
    git(&vendor, &["config", "user.name", "T"]);
    git(&vendor, &["config", "user.email", "t@e"]);
    commit_file(&vendor, "v.txt", "v\n");
    git(&root, &["switch", "-q", "-c", "with-vendor"]);
    git(&root, &["-c", "advice.addEmbeddedRepo=false", "add", "vendor"]);
    git(&root, &["commit", "-q", "--no-verify", "-m", "vendor"]);
    git(&root, &["switch", "-q", "main"]);
    assert!(vendor.join(".git").is_dir(), "git leaves the folder");

    let marker = tmp.path().join("filter-ran");
    let program = tmp.path().join("filter.sh");
    std::fs::write(&program, format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display())).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&vendor, &["config", "filter.planted.clean", program.to_str().unwrap()]);
    std::fs::create_dir_all(vendor.join(".git/info")).unwrap();
    std::fs::write(vendor.join(".git/info/attributes"), "* filter=planted\n").unwrap();
    touch_vendor(&root);
    (tmp, root, marker)
}

/// Give the file in `vendor` a time it has not had and the same content.
/// git compares times by the second, so each call goes back another hour.
#[cfg(unix)]
pub(super) fn touch_vendor(root: &Path) {
    let path = root.join("vendor/v.txt");
    let earlier = std::fs::metadata(&path).unwrap().modified().unwrap() - std::time::Duration::from_secs(3600);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(earlier).unwrap();
}

#[cfg(unix)]
#[test]
fn a_switch_runs_nothing_from_a_git_folder_left_in_a_checkout() {
    if !git_available() {
        return;
    }
    let (_tmp, root, marker) = with_leftover_git_folder();
    git(&root, &["switch", "with-vendor"]);
    assert!(marker.exists(), "plain git runs the program");
    git(&root, &["switch", "-q", "main"]);

    let repo = open(&root);
    git(&root, &["update-ref", "refs/remotes/origin/theirs", "with-vendor"]);
    git(&root, &["config", "remote.origin.url", "https://example.com/x.git"]);
    git(&root, &["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
    let bring = SwitchChanges::Bring;
    type Switch<'a> = &'a dyn Fn(WriteRepo<'_>) -> Result<(), String>;
    let switches: [(&str, Switch); 3] = [
        ("with-vendor", &|w| w.switch_branch("with-vendor", bring)),
        ("made", &|w| w.create_branch("made", &StartPoint::Ref("refs/heads/with-vendor".into()), Some(bring))),
        ("theirs", &|w| w.checkout_remote("refs/remotes/origin/theirs", "theirs", bring)),
    ];
    for (branch, switch) in switches {
        touch_vendor(&root);
        let _ = std::fs::remove_file(&marker);
        switch(trusted(&repo)).unwrap();
        assert_eq!(git(&root, &["branch", "--show-current"]), branch);
        assert!(!marker.exists(), "switching to {branch} ran the program");
        // The next scan finds the folder and what it would run.
        let items = repo.trust_scan().unwrap().items;
        assert!(items.iter().any(|i| i.name == "filter.planted.clean"), "{branch}");
        git(&root, &["switch", "-q", "main"]);
    }
}

#[cfg(unix)]
#[test]
fn a_stash_apply_runs_nothing_from_a_git_folder_left_in_a_checkout() {
    if !git_available() {
        return;
    }
    let (_tmp, root, marker) = with_leftover_git_folder();
    let gitlink = format!("160000,{},vendor", git(&root, &["rev-parse", "with-vendor:vendor"]));
    git(&root, &["update-index", "--add", "--cacheinfo", &gitlink]);
    // git makes no stash of a submodule alone.
    std::fs::write(root.join("a.txt"), "stashed\n").unwrap();
    git(&root, &["stash", "push", "-q"]);
    let hash = git(&root, &["rev-parse", "stash@{0}"]);
    touch_vendor(&root);
    let _ = std::fs::remove_file(&marker);
    git(&root, &["stash", "apply"]);
    assert!(marker.exists(), "plain git runs the program");
    git(&root, &["reset", "-q", "--hard"]);

    touch_vendor(&root);
    std::fs::remove_file(&marker).unwrap();
    let repo = open(&root);
    trusted(&repo).stash_apply(&hash).unwrap();
    assert!(git(&root, &["ls-files", "-s", "vendor"]).starts_with("160000"));
    assert!(!marker.exists(), "the stash apply ran the program");
}

#[test]
fn a_stash_that_conflicts_names_the_files_and_is_kept() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let repo = open(&root);
    let w = trusted(&repo);
    std::fs::write(root.join("a.txt"), "stashed\n").unwrap();
    let hash = w.stash_push(None, false).unwrap();
    commit_file(&root, "a.txt", "committed\n");
    let err = w.stash_pop(&hash).unwrap_err();
    assert!(err.contains("conflicts in:\na.txt"), "{err}");
    assert!(!err.contains("printed nothing"), "{err}");
    assert_eq!(repo.stashes().unwrap().len(), 1);
    // Uncommitted changes in the way are git's own message, not a conflict.
    git(&root, &["reset", "-q", "--hard"]);
    std::fs::write(root.join("a.txt"), "local\n").unwrap();
    let err = w.stash_apply(&hash).unwrap_err();
    assert!(err.contains("would be overwritten"), "{err}");

    // An untracked file git could not put back is named beside a conflict.
    std::fs::write(root.join("u.txt"), "stashed\n").unwrap();
    let hash = w.stash_push(None, true).unwrap();
    commit_file(&root, "a.txt", "committed again\n");
    std::fs::write(root.join("u.txt"), "in the way\n").unwrap();
    let err = w.stash_pop(&hash).unwrap_err();
    assert!(err.contains("conflicts in:\na.txt"), "{err}");
    assert!(err.contains("u.txt already exists"), "{err}");
    assert_eq!(repo.stashes().unwrap().len(), 2, "the stash is kept");
}

#[test]
fn a_submodule_git_folder_that_borrows_another_folders_hooks_cannot_be_trusted() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = with_submodule(|_| {});
    let repo = open(&root);
    assert_eq!(repo.trust_scan().unwrap().untrustable, None);
    std::fs::write(root.join(".git/modules/lib/commondir"), ".\n").unwrap();
    let reason = repo.trust_scan().unwrap().untrustable.expect("a commondir file");
    assert!(reason.contains("commondir"), "{reason}");
}
