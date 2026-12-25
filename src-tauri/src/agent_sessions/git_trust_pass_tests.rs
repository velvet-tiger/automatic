//! The one-time pass, on real repositories and trust lists in temporary folders.

use super::*;
use crate::agent_sessions::folder_git::tests::{add_hook, fixture, make_untrustable, scan, Fixture};
use crate::agent_sessions::folder_git::{FolderGit, ShownFolder, ShownGit};
use crate::agent_sessions::queued_merge::tests::git;
use crate::agent_sessions::session_git::{carry_over_git_trust, session_merge, session_merge_preview, GitCheckout};
use crate::agent_sessions::trust::{settings_fingerprint, GitPass, TrustedFolders};
use crate::core::git_guard::git_available;
use std::fs;

/// What an app launch does to `store`, with a git that can be used.
pub(crate) fn launch(store: &TrustStore) {
    run(store, Ok(())).unwrap();
}

fn done(f: &Fixture) -> bool {
    f.store.load_git_pass() == Some(GitPass::Done)
}

#[test]
fn an_older_folder_gets_git_trust_once_and_a_later_hook_asks() {
    if !git_available() {
        return;
    }
    let f = fixture();
    f.trust_before_git(&f.app);
    assert!(!f.git_trusted(&f.app));
    launch(&f.store);
    assert!(f.git_trusted(&f.app) && done(&f));

    // From then on a change asks, whatever is checked or launched.
    let list = f.list();
    add_hook(&f.app);
    launch(&f.store);
    GitCheckout::Own(f.app.clone()).carry_over_trust(&f.store).unwrap();
    assert!(!f.git_trusted(&f.app));
    assert_eq!(f.list(), list);
}

#[test]
fn a_second_launch_does_nothing_even_for_a_folder_with_no_record() {
    if !git_available() {
        return;
    }
    let f = fixture();
    // A new list has nothing to adopt, and is marked all the same.
    launch(&f.store);
    assert!(done(&f));
    assert_eq!(f.list(), TrustedFolders::default());
    f.trust_before_git(&f.app);
    let list = f.list();
    launch(&f.store);
    assert_eq!(f.list(), list);
}

#[test]
fn a_declined_folder_is_not_tried_again() {
    if !git_available() {
        return;
    }
    let decline: [(&str, fn(&Fixture)); 5] = [
        ("cannot be checked", |f| make_untrustable(&f.app)),
        ("damaged", |f| fs::rename(f.app.join(".git/HEAD"), f.app.join(".git/kept")).unwrap()),
        ("missing", |f| fs::rename(&f.app, f.app.with_extension("away")).unwrap()),
        ("no repository", |f| fs::rename(f.app.join(".git"), f.app.join("kept")).unwrap()),
        ("a pull request's branch", |f| {
            git(&f.app, &["branch", "review/pr-1"]);
        }),
    ];
    let undo: [fn(&Fixture); 5] = [
        |f| fs::remove_file(f.app.join(".git/hooks/pre-commit")).unwrap(),
        |f| fs::rename(f.app.join(".git/kept"), f.app.join(".git/HEAD")).unwrap(),
        |f| fs::rename(f.app.with_extension("away"), &f.app).unwrap(),
        |f| fs::rename(f.app.join("kept"), f.app.join(".git")).unwrap(),
        |f| {
            git(&f.app, &["branch", "-D", "review/pr-1"]);
        },
    ];
    for ((what, decline), undo) in decline.into_iter().zip(undo) {
        let f = fixture();
        f.trust_before_git(&f.app);
        decline(&f);
        launch(&f.store);
        assert!(f.list().git.is_empty() && done(&f), "{what}");
        undo(&f);
        launch(&f.store);
        carry_over_git_trust(&f.store, &f.app).unwrap();
        assert!(f.list().git.is_empty(), "{what}: once it can be read");
        assert!(f.store.is_trusted(&f.app).unwrap(), "{what}: sessions still start");
    }
}

#[test]
fn only_a_main_checkouts_own_folder_is_adopted() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let suite = f.app.parent().unwrap().to_path_buf();
    let inside = f.app.join("inside");
    fs::create_dir_all(&inside).unwrap();
    let worktree = f.linked_worktree("session-one", "session/one");
    for folder in [&suite, &inside, &worktree] {
        f.trust_before_git(folder);
    }
    launch(&f.store);
    assert!(done(&f));
    assert!(f.list().git.is_empty(), "{:?}", f.list().git);
    // A repository inside a trusted folder needs its own trust.
    let checkout = GitCheckout::SessionWorktree { worktree, project: suite };
    assert!(!checkout.git_trusted(&f.store, &scan(checkout.dir())).unwrap());
}

#[test]
fn a_changed_or_older_record_is_left_as_it_is() {
    if !git_available() {
        return;
    }
    for form in [None, Some(1), Some(3)] {
        let f = fixture();
        f.trust_before_git(&f.app);
        f.store.trust_git(&f.app, None, "before").unwrap();
        let mut list = f.list();
        if let Some(form) = form {
            list.git.values_mut().for_each(|r| r.form = form);
            f.store.save(&list).unwrap();
        }
        launch(&f.store);
        assert!(done(&f));
        assert_eq!(f.list(), list, "form {form:?}");
    }
}

#[test]
fn a_repository_with_any_trace_of_a_pull_request_is_declined() {
    if !git_available() {
        return;
    }
    let traces: [(&str, fn(&Fixture)); 6] = [
        ("a review branch", |f| {
            git(&f.app, &["branch", "review/pr-1"]);
        }),
        ("a fix branch", |f| {
            git(&f.app, &["branch", "fix/pr-2"]);
        }),
        ("a review's kept ref", |f| {
            git(&f.app, &["update-ref", "refs/automatic/review/pr-3/base", "HEAD"]);
        }),
        ("a fix's kept ref", |f| {
            git(&f.app, &["update-ref", "refs/automatic/fix/pr-4/head", "HEAD"]);
        }),
        ("a worktree with a pull request's name, on another branch", |f| {
            f.linked_worktree("review-pr-5", "topic");
        }),
        ("a worktree on a branch with no commit yet", |f| {
            let folder = f.linked_worktree("elsewhere", "topic");
            git(&folder, &["symbolic-ref", "HEAD", "refs/heads/fix/pr-6"]);
        }),
    ];
    for (what, leave) in traces {
        let f = fixture();
        f.trust_before_git(&f.app);
        leave(&f);
        launch(&f.store);
        assert!(f.list().git.is_empty() && done(&f), "{what}");
    }
    // Names that only look alike do not count.
    let f = fixture();
    f.trust_before_git(&f.app);
    git(&f.app, &["branch", "fix/pr-names"]);
    git(&f.app, &["branch", "review/print"]);
    f.linked_worktree("session-one", "session/one");
    fs::write(f.app.join(".git/worktrees/.DS_Store"), "x").unwrap();
    launch(&f.store);
    assert!(f.git_trusted(&f.app));
}

#[test]
fn a_pull_requests_worktree_never_gives_the_project_folder_a_record() {
    if !git_available() {
        return;
    }
    let f = fixture();
    git(&f.app, &["config", "user.name", "T"]);
    git(&f.app, &["config", "user.email", "t@example.com"]);
    f.trust_before_git(&f.app);
    let worktree = f.linked_worktree("review-pr-1", "review/pr-1");
    // Its agent leaves a hook in the git folder both share.
    add_hook(&f.app);
    git(&worktree, &["commit", "-q", "--allow-empty", "--no-verify", "-m", "theirs"]);
    f.store.accept(&[(&worktree, &ShownFolder::of(&f.review(&worktree)))]).unwrap();
    let own_records = f.list().git;

    let checkout = GitCheckout::SessionWorktree { worktree: worktree.clone(), project: f.app.clone() };
    let check = |when: &str| {
        checkout.carry_over_trust(&f.store).unwrap();
        session_merge_preview(&f.store, &checkout, Default::default()).unwrap();
        let head = |dir: &Path| {
            GitRepo::open(dir).unwrap().unwrap().branches().unwrap().local.iter().find(|b| b.current).unwrap().head.clone()
        };
        let (theirs, ours) = (head(&worktree), head(&f.app));
        assert!(session_merge(&f.store, &checkout, Default::default(), &theirs, &ours, Default::default(), |w| Ok(w)).is_err(), "{when}");
        assert_eq!(f.list().git, own_records, "{when}: the project folder has a record");
    };
    check("before the pass");
    launch(&f.store);
    check("after the pass");
}

#[test]
fn without_git_the_pass_waits_for_a_later_launch_and_covers_only_older_folders() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let later = f.app.with_file_name("later");
    fs::create_dir_all(&later).unwrap();
    git(&later, &["init", "-q"]);
    f.trust_before_git(&f.app);
    assert!(run(&f.store, Err("git is not installed".into())).is_err());
    assert!(!done(&f) && f.list().git.is_empty());

    // Trusted while the review said that git could not be checked.
    let key = later.to_string_lossy().into_owned();
    make_untrustable(&later);
    f.store.accept(&[(&later, &ShownFolder::of(&f.review(&later)))]).unwrap();
    fs::remove_file(later.join(".git/hooks/pre-commit")).unwrap();
    launch(&f.store);
    assert!(f.git_trusted(&f.app), "the older folder is adopted");
    assert!(!f.list().git.contains_key(&key), "the later one was never shown its git");
    assert!(done(&f));

    // The first review alone also fixes the list, with no launch before it.
    f.store.forget(&later).unwrap();
    f.store.reset_git_pass();
    f.store.save(&TrustedFolders { git: Default::default(), ..f.list() }).unwrap();
    f.store.accept(&[(&later, &ShownFolder::of(&f.review(&later)))]).unwrap();
    let Some(GitPass::Pending { folders }) = f.store.load_git_pass() else { panic!("not fixed") };
    assert_eq!(folders.into_keys().collect::<Vec<_>>(), [f.app.to_string_lossy().into_owned()]);
}

#[test]
fn a_review_that_could_not_show_git_takes_the_folder_off_the_list() {
    if !git_available() {
        return;
    }
    let f = fixture();
    f.trust_before_git(&f.app);
    make_untrustable(&f.app);
    let shown = ShownFolder { fingerprint: settings_fingerprint(&f.app), git: Some(ShownGit::Unavailable) };
    assert!(matches!(crate::agent_sessions::folder_git::read_folder_git(&f.app), FolderGit::Unavailable { .. }));
    f.store.accept(&[(&f.app, &shown)]).unwrap();
    fs::remove_file(f.app.join(".git/hooks/pre-commit")).unwrap();
    launch(&f.store);
    assert!(f.list().git.is_empty() && done(&f));
}

#[test]
fn a_folder_that_changed_during_the_pass_is_not_adopted() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let key = f.app.to_string_lossy().into_owned();
    let fingerprint = scan(&f.app).fingerprint;
    type Change = fn(&Fixture);
    let changes: [(&str, Change); 3] = [
        ("no longer trusted", |f| f.store.forget(&f.app).unwrap()),
        ("trusted again", |f| {
            f.store.forget(&f.app).unwrap();
            f.trust_before_git(&f.app);
        }),
        ("given a git record", |f| f.store.trust_git(&f.app, None, "shown").unwrap()),
    ];
    for (what, change) in changes {
        f.store.save(&TrustedFolders::default()).unwrap();
        f.store.reset_git_pass();
        f.trust_before_git(&f.app);
        let folders = f.store.begin_git_pass().unwrap().unwrap();
        change(&f);
        let before = f.list();
        f.store.settle_git_pass(&key, &folders[&key], Some(&fingerprint)).unwrap();
        assert_eq!(f.list().git, before.git, "{what}");
        assert_eq!(f.list().folders, before.folders, "{what}");
    }
}

#[test]
fn a_check_waits_for_a_running_pass_and_no_longer() {
    static TEST_GATE: Gate = Gate::new();
    // With none running, a check does not wait at all.
    TEST_GATE.wait(Duration::from_secs(60));
    let running = TEST_GATE.start();
    let started = std::time::Instant::now();
    TEST_GATE.wait(Duration::from_millis(50));
    assert!(started.elapsed() >= Duration::from_millis(50), "it waited, up to its limit");
    let waiter = std::thread::spawn(|| TEST_GATE.wait(Duration::from_secs(60)));
    // A pass that panics still lets checks go on.
    let pass = std::thread::spawn(move || {
        let _running = running;
        panic!("the pass failed (expected in this test)");
    });
    assert!(pass.join().is_err());
    waiter.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(30));
}

#[test]
fn a_later_check_does_not_wait_the_whole_limit_again() {
    static TEST_GATE: Gate = Gate::new();
    let limit = Duration::from_secs(2);
    let _running = TEST_GATE.start();
    TEST_GATE.wait(limit);
    let later = Instant::now();
    for _ in 0..5 {
        TEST_GATE.wait(limit);
    }
    assert!(later.elapsed() < limit, "each check waited again");
}

#[test]
fn a_worktree_turned_into_its_own_repository_is_declined() {
    if !git_available() {
        return;
    }
    for place in [".automatic/worktrees/session-one", ".automatic/worktrees/crm/session-one", ".claude/worktrees/one", "review-pr-1"] {
        let f = fixture();
        let worktree = f.app.join(place);
        git(&f.app, &["worktree", "add", "-q", "-b", "session/one", worktree.to_str().unwrap()]);
        f.trust_before_git(&worktree);
        fs::remove_file(worktree.join(".git")).unwrap();
        git(&worktree, &["init", "-q"]);
        add_hook(&worktree);
        assert!(is_main_checkout(&GitRepo::open(&worktree).unwrap().unwrap()).unwrap(), "{place}: it looks like one");
        launch(&f.store);
        assert!(f.list().git.is_empty() && done(&f), "{place}");
    }
    for place in ["/work/app", "/work/worktrees/app", "/work/.claude/app", "/work/.automatic/other/worktrees"] {
        assert!(!is_worktree_place(Path::new(place)), "{place}");
    }
}

#[test]
fn a_downgrade_that_rewrites_the_trust_list_does_not_bring_the_pass_back() {
    if !git_available() {
        return;
    }
    let f = fixture();
    let list_file = f.app.with_file_name("trusted-folders.json");
    f.trust_before_git(&f.app);
    git(&f.app, &["branch", "review/pr-1"]);
    launch(&f.store);
    assert!(done(&f) && f.list().git.is_empty());

    // An older version keeps only the fields it knows.
    let mut saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&list_file).unwrap()).unwrap();
    saved.as_object_mut().unwrap().retain(|key, _| ["folders", "git", "scans"].contains(&key.as_str()));
    fs::write(&list_file, saved.to_string()).unwrap();
    git(&f.app, &["branch", "-D", "review/pr-1"]);
    launch(&f.store);
    assert!(f.list().git.is_empty(), "the declined folder was tried again");
}

#[test]
fn a_damaged_state_file_means_no_adoption() {
    if !git_available() {
        return;
    }
    for text in ["", "{", "{}", r#"{"state":"other"}"#] {
        let f = fixture();
        f.trust_before_git(&f.app);
        fs::write(f.app.with_file_name("trusted-folders.git-pass.json"), text).unwrap();
        launch(&f.store);
        assert!(f.list().git.is_empty(), "{text:?}");
        // Reviews still work.
        f.store.accept(&[(&f.app, &ShownFolder::of(&f.store.pull_request_worktree_trust(&f.app).unwrap()))]).unwrap();
        assert!(f.git_trusted(&f.app), "{text:?}");
    }
}

#[test]
fn a_crash_between_the_two_files_adopts_nothing_new_and_loses_no_record() {
    if !git_available() {
        return;
    }
    let state_file = |f: &Fixture| f.app.with_file_name("trusted-folders.git-pass.json");
    // While the first newer folder was accepted: the pass's list is saved
    // first, so the trust list is still the old one.
    let f = fixture();
    let later = f.app.with_file_name("later");
    fs::create_dir_all(&later).unwrap();
    git(&later, &["init", "-q"]);
    f.trust_before_git(&f.app);
    let list = f.list();
    let shown = ShownFolder::of(&f.review(&later));
    f.store.accept(&[(&later, &shown)]).unwrap();
    let fixed = fs::read_to_string(state_file(&f)).unwrap();
    assert!(fixed.contains("app") && !fixed.contains("later"), "{fixed}");
    f.store.save(&list).unwrap();
    f.trust_before_git(&later);
    launch(&f.store);
    assert_eq!(f.list().git.into_keys().collect::<Vec<_>>(), [f.app.to_string_lossy().into_owned()]);

    // In the pass, after a record was saved and before its folder left the
    // pass's list. The repository then changed.
    let f = fixture();
    f.trust_before_git(&f.app);
    f.store.begin_git_pass().unwrap();
    let before = fs::read_to_string(state_file(&f)).unwrap();
    launch(&f.store);
    let records = f.list().git;
    assert_eq!(records.len(), 1);
    fs::write(state_file(&f), before).unwrap();
    add_hook(&f.app);
    launch(&f.store);
    assert_eq!(f.list().git, records);
    assert!(done(&f) && !f.git_trusted(&f.app));
}
