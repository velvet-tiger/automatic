//! Folder reviews that cover git, on real repositories in temporary folders.

use super::*;
use crate::agent_sessions::queued_merge::tests::git;
use crate::agent_sessions::session_git::{carry_over_git_trust, GitCheckout};
use crate::agent_sessions::trust::{settings_fingerprint, FolderTrust, TrustStore, TrustedFolders};
use crate::core::git_guard::git_available;
use std::fs;
use std::path::PathBuf;

/// A repository `app` with one commit, and an empty trust list.
struct Fixture {
    _tmp: tempfile::TempDir,
    app: PathBuf,
    store: TrustStore,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let app = base.join("app");
    fs::create_dir_all(&app).unwrap();
    git(&app, &["init", "-q", "-b", "main"]);
    git(&app, &["-c", "user.name=T", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "--no-verify", "-m", "first"]);
    Fixture { _tmp: tmp, app, store: TrustStore::at(base.join("trusted-folders.json")) }
}

impl Fixture {
    fn review(&self, folder: &Path) -> FolderTrust {
        self.store.review(folder, None).unwrap()
    }

    fn list(&self) -> TrustedFolders {
        self.store.load().unwrap()
    }

    fn git_trusted(&self, folder: &Path) -> bool {
        self.store.is_git_trusted(folder, &scan(folder).fingerprint).unwrap()
    }

    /// Trust `folder` for sessions only, as reviews did before they covered git.
    fn trust_before_git(&self, folder: &Path) {
        self.store.trust(folder, &settings_fingerprint(folder)).unwrap();
    }

    fn linked_worktree(&self, name: &str, branch: &str) -> PathBuf {
        let folder = self.app.join(".automatic/worktrees").join(name);
        git(&self.app, &["worktree", "add", "-q", "-b", branch, folder.to_str().unwrap()]);
        folder
    }
}

fn scan(folder: &Path) -> GitTrustScan {
    GitRepo::open(folder).unwrap().unwrap().trust_scan().unwrap()
}

fn add_hook(repo: &Path) {
    let hooks = repo.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(hooks.join("pre-commit"), "#!/bin/sh\n").unwrap();
}

/// Make the scan of `repo` one that cannot be trusted: a hook too large to check.
fn make_untrustable(repo: &Path) {
    add_hook(repo);
    fs::File::options().write(true).open(repo.join(".git/hooks/pre-commit")).unwrap().set_len(crate::core::git_ops::fingerprint::MAX_HOOK_BYTES + 1).unwrap();
}

#[test]
fn one_accepted_review_trusts_the_folder_and_its_repository() {
    if !git_available() {
        return;
    }
    let f = fixture();
    add_hook(&f.app);
    let review = f.review(&f.app);
    let Some(FolderGit::Scanned { scan }) = &review.git else { panic!("{:?}", review.git) };
    assert!(scan.items.iter().any(|i| i.name == "pre-commit"), "the review shows the hook");
    f.store.accept(&[(&f.app, &ShownFolder::of(&review))]).unwrap();
    assert!(f.store.is_trusted(&f.app).unwrap());
    assert!(f.git_trusted(&f.app));
    // Accepting twice changes nothing, and a trusted folder's git is not read.
    let list = f.list();
    f.store.accept(&[(&f.app, &ShownFolder::of(&review))]).unwrap();
    assert_eq!(f.list(), list);
    assert_eq!(f.review(&f.app).git, None);
    // A later change still asks.
    git(&f.app, &["config", "core.sshCommand", "ssh -i x"]);
    carry_over_git_trust(&f.store, &f.app).unwrap();
    assert!(!f.git_trusted(&f.app));
    assert!(f.store.is_trusted(&f.app).unwrap());
}

#[test]
fn a_change_to_git_or_settings_during_the_review_saves_nothing() {
    if !git_available() {
        return;
    }
    let changes: [(&str, fn(&Path)); 3] = [
        ("hook", add_hook),
        ("git setting", |app| {
            git(app, &["config", "core.fsmonitor", "touch /tmp/x"]);
        }),
        ("agent settings", |app| fs::write(app.join(".mcp.json"), "{}").unwrap()),
    ];
    for (what, change) in changes {
        let f = fixture();
        let shown = ShownFolder::of(&f.review(&f.app));
        change(&f.app);
        let err = f.store.accept(&[(&f.app, &shown)]).unwrap_err();
        assert!(err.contains("changed while you were reviewing"), "{what}: {err}");
        assert_eq!(f.list(), TrustedFolders::default(), "{what}");
    }
}

#[test]
fn a_page_that_sends_no_git_or_the_wrong_state_is_refused() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let shown = ShownFolder::of(&f.review(&f.app));
    for git in [None, Some(ShownGit::NoRepository), Some(ShownGit::Unavailable)] {
        let err = f.store.accept(&[(&f.app, &ShownFolder { git: git.clone(), ..shown.clone() })]).unwrap_err();
        assert!(err.contains("Review them again"), "{git:?}: {err}");
        assert_eq!(f.list(), TrustedFolders::default(), "{git:?}");
    }
}

#[test]
fn a_folder_in_no_repository_is_trusted_for_sessions_only() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let plain = f.app.parent().unwrap().join("plain");
    fs::create_dir_all(&plain).unwrap();
    let review = f.review(&plain);
    assert_eq!(review.git, Some(FolderGit::NoRepository));
    f.store.accept(&[(&plain, &ShownFolder::of(&review))]).unwrap();
    assert!(f.store.is_trusted(&plain).unwrap());
    assert!(!f.store.git_recorded(&plain).unwrap());
    // A repository made there later was never shown, so it is not adopted.
    git(&plain, &["init", "-q"]);
    add_hook(&plain);
    carry_over_git_trust(&f.store, &plain).unwrap();
    assert!(!f.store.git_recorded(&plain).unwrap());
}

#[test]
fn git_that_cannot_be_checked_does_not_block_the_folder() {
    if !git_available() {
        return;
    }
    let f = fixture();
    make_untrustable(&f.app);
    let review = f.review(&f.app);
    let Some(FolderGit::Unavailable { reason }) = &review.git else { panic!("{:?}", review.git) };
    assert_eq!(Some(reason), scan(&f.app).untrustable.as_ref());
    let shown = ShownFolder::of(&review);
    f.store.accept(&[(&f.app, &shown)]).unwrap();
    assert!(f.store.is_trusted(&f.app).unwrap());
    assert!(!f.store.git_recorded(&f.app).unwrap());

    // Once git can be checked, the same review no longer holds, and the
    // repository the user never saw is not adopted.
    fs::remove_file(f.app.join(".git/hooks/pre-commit")).unwrap();
    assert!(f.store.accept(&[(&f.app, &shown)]).is_err());
    carry_over_git_trust(&f.store, &f.app).unwrap();
    assert!(!f.store.git_recorded(&f.app).unwrap());
    // The Git area's own review still trusts it.
    f.store.trust_git(&f.app, None, &scan(&f.app).fingerprint).unwrap();
    assert!(f.git_trusted(&f.app));
}

#[test]
fn a_missing_git_is_told_apart_from_no_repository() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(repo.join("sub")).unwrap();
    assert!(matches!(read_folder_git_with(&repo, None), FolderGit::Unavailable { .. }));
    assert!(matches!(read_folder_git_with(&repo.join("sub"), None), FolderGit::Unavailable { .. }));
    let plain = tmp.path().join("plain");
    fs::create_dir_all(&plain).unwrap();
    assert_eq!(read_folder_git_with(&plain, None), FolderGit::NoRepository);
}

#[test]
fn the_page_sends_back_the_states_it_was_given() {
    let shown = |git: &str| serde_json::from_str::<ShownFolder>(&format!(r#"{{"fingerprint":"s","git":{git}}}"#)).unwrap().git;
    assert_eq!(shown("null"), None);
    assert_eq!(shown(r#"{"state":"noRepository"}"#), Some(ShownGit::NoRepository));
    assert_eq!(shown(r#"{"state":"unavailable"}"#), Some(ShownGit::Unavailable));
    assert_eq!(shown(r#"{"state":"scanned","fingerprint":"g"}"#), Some(ShownGit::Scanned { fingerprint: "g".into() }));
    let sent = serde_json::to_value(FolderGit::Unavailable { reason: "r".into() }).unwrap();
    assert_eq!(sent, serde_json::json!({ "state": "unavailable", "reason": "r" }));
}

#[test]
fn a_main_checkout_trusted_before_git_was_covered_is_adopted_once() {
    if !git_available() {
        return;
    }
    let f = fixture();
    f.trust_before_git(&f.app);
    assert!(!f.git_trusted(&f.app));
    GitCheckout::Own(f.app.clone()).carry_over_trust(&f.store).unwrap();
    assert!(f.git_trusted(&f.app));
    let list = f.list();
    // From then on a change asks, as for any other record.
    add_hook(&f.app);
    GitCheckout::Own(f.app.clone()).carry_over_trust(&f.store).unwrap();
    assert!(!f.git_trusted(&f.app));
    assert_eq!(f.list(), list);
}

#[test]
fn adoption_leaves_out_everything_but_a_trusted_main_checkout_with_no_record() {
    if !git_available() {
        return;
    }
    // Not trusted.
    let f = fixture();
    carry_over_git_trust(&f.store, &f.app).unwrap();
    assert_eq!(f.list(), TrustedFolders::default());

    // A linked worktree.
    let worktree = f.linked_worktree("session-one", "session/one");
    f.trust_before_git(&worktree);
    carry_over_git_trust(&f.store, &worktree).unwrap();
    assert!(!f.store.git_recorded(&worktree).unwrap());

    // A scan that cannot be trusted.
    f.trust_before_git(&f.app);
    make_untrustable(&f.app);
    carry_over_git_trust(&f.store, &f.app).unwrap();
    assert!(!f.store.git_recorded(&f.app).unwrap());

    // A changed record, and one of a form too old to compare.
    for form in [None, Some(1)] {
        let f = fixture();
        f.store.trust_git(&f.app, Some(&settings_fingerprint(&f.app)), "before").unwrap();
        let mut list = f.list();
        if let Some(form) = form {
            list.git.values_mut().for_each(|r| r.form = form);
            f.store.save(&list).unwrap();
        }
        carry_over_git_trust(&f.store, &f.app).unwrap();
        assert_eq!(f.list(), list, "form {form:?}");
        // The recheck under the lock refuses too.
        assert!(!f.store.adopt_git_trust(&f.app, &scan(&f.app)).unwrap());
    }
}

#[test]
fn a_repository_inside_a_trusted_folder_needs_its_own_trust() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let suite = f.app.parent().unwrap().to_path_buf();
    f.trust_before_git(&suite);
    let checkout = GitCheckout::SessionWorktree { worktree: f.linked_worktree("session-one", "session/one"), project: suite.clone() };
    checkout.carry_over_trust(&f.store).unwrap();
    carry_over_git_trust(&f.store, &f.app).unwrap();
    assert!(f.list().git.is_empty());
    assert!(!checkout.git_trusted(&f.store, &scan(checkout.dir())).unwrap());
}

#[test]
fn a_session_worktree_adopts_its_project_folders_trust() {
    if !git_available() {
        return;
    }
    // With no record of its own, then with a current one.
    for own_record in [false, true] {
        let f = fixture();
        let worktree = f.linked_worktree("session-one", "session/one");
        f.trust_before_git(&f.app);
        if own_record {
            f.store.trust_git(&worktree, Some(&settings_fingerprint(&worktree)), "stale").unwrap();
        }
        let checkout = GitCheckout::SessionWorktree { worktree: worktree.clone(), project: f.app.clone() };
        assert!(!checkout.git_trusted(&f.store, &scan(&worktree)).unwrap());
        checkout.carry_over_trust(&f.store).unwrap();
        assert!(f.git_trusted(&f.app), "own record {own_record}");
        assert!(checkout.git_trusted(&f.store, &scan(&worktree)).unwrap(), "own record {own_record}");
    }
}

#[test]
fn a_pull_requests_worktree_never_uses_the_project_folders_git_trust() {
    if !git_available() {
        return;
    }
    let f = fixture();
    f.store.accept(&[(&f.app, &ShownFolder::of(&f.review(&f.app)))]).unwrap();
    for (name, branch) in [("review-pr-1", "review/pr-1"), ("elsewhere", "fix/pr-2")] {
        let worktree = f.linked_worktree(name, branch);
        let checkout = GitCheckout::SessionWorktree { worktree: worktree.clone(), project: f.app.clone() };
        checkout.carry_over_trust(&f.store).unwrap();
        assert!(!checkout.git_trusted(&f.store, &scan(&worktree)).unwrap(), "{branch}");
        assert!(!checkout.trust_recorded(&f.store).unwrap(), "{branch}: it was never trusted, so nothing changed");
        let review = f.store.pull_request_worktree_trust(&worktree).unwrap();
        assert!(matches!(review.git, Some(FolderGit::Scanned { .. })), "{branch}: its review shows git");
        f.store.accept(&[(&worktree, &ShownFolder::of(&review))]).unwrap();
        assert!(checkout.git_trusted(&f.store, &scan(&worktree)).unwrap(), "{branch}");
    }
}
