//! Trust, launch, archive and restore of sessions over several repositories.

use super::*;
use crate::agent_sessions::queued_merge::tests::git;
use crate::sync::session_sets::tests::{commit, names, SetProject};
use crate::sync::{BranchRemoval, WorktreeRemoval};

/// Give `repository` a hook of its own, which trust must cover.
fn add_hook(repository: &Path) {
    let hooks = repository.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(hooks.join("pre-commit"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn shown(trust: &FolderTrust) -> ShownFolder {
    let git = trust.git.as_ref().map(|git| serde_json::to_value(git).unwrap());
    let git = git.map(|git| match git["scan"]["fingerprint"].as_str() {
        Some(fingerprint) => serde_json::json!({ "state": "scanned", "fingerprint": fingerprint }),
        None => serde_json::json!({ "state": git["state"] }),
    });
    serde_json::from_value(serde_json::json!({ "fingerprint": trust.fingerprint, "git": git })).expect("a shown folder")
}

fn accept_all(reviews: &[SetFolderTrust]) -> Vec<ShownSetFolder> {
    reviews
        .iter()
        .map(|review| ShownSetFolder {
            repository: review.repository.clone(),
            shown: shown(&review.trust),
            shown_project: review.trust.project.as_deref().map(shown),
        })
        .collect()
}

/// A saved session in a set of `repositories`, with every folder trusted.
fn saved_session(f: &SetProject, repositories: &[&str]) -> SessionRecord {
    let trust = TrustStore::default_location().unwrap();
    let kind = Some(AgentKind::Claude);
    let set = create_set(&f.name, "session/one", &names(repositories), kind, &trust).expect("create");
    trust_set(&trust, &f.root, Path::new(&set.created.folder), &accept_all(&set.trust)).expect("trust");
    let start = StartSet {
        folder: set.created.folder.clone(),
        branch: set.created.branch.clone(),
        repositories: set
            .created
            .repositories
            .iter()
            .map(|r| StartSetRepository { name: r.name.clone(), start_branch: r.start_branch.clone() })
            .collect(),
    };
    let (folder, repositories) = start.read(&f.root, &f.name).expect("read");
    let id = uuid::Uuid::new_v4().to_string();
    let mut record =
        SessionRecord::new(&id, AgentKind::Claude, &f.name, folder.to_str().unwrap(), &Default::default(), Default::default(), "t0");
    record.repositories = repositories;
    record.archived = true;
    TranscriptStore::default_location().unwrap().save_record(&record).unwrap();
    record
}

fn load(record: &SessionRecord) -> SessionRecord {
    TranscriptStore::default_location().unwrap().load_record(&record.id).unwrap()
}

#[test]
fn one_review_lists_every_folder_and_trust_stays_with_its_own() {
    let f = SetProject::new("sets-trust");
    add_hook(&f.root.join("web"));
    let trust = TrustStore::default_location().unwrap();
    let kind = Some(AgentKind::Claude);
    let set = create_set(&f.name, "session/one", &names(&["crm", "web"]), kind, &trust).expect("create");
    let listed: Vec<Option<&str>> = set.trust.iter().map(|r| r.repository.as_deref()).collect();
    assert_eq!(listed, [None, Some("crm"), Some("web")]);

    // Accepting some of the folders leaves the others untrusted.
    let folder = PathBuf::from(&set.created.folder);
    let accepted = accept_all(&set.trust);
    trust_set(&trust, &f.root, &folder, &accepted[..2]).expect("trust");
    assert!(trust.is_trusted_for(&folder.join("crm"), AgentKind::Claude).unwrap());
    assert!(!trust.is_trusted_for(&folder.join("web"), AgentKind::Claude).unwrap());
    assert!(!trust.is_trusted(&f.root.join("web")).unwrap());

    trust_set(&trust, &f.root, &folder, &accepted[2..]).expect("trust");
    assert!(trust.is_trusted_for(&folder.join("web"), AgentKind::Claude).unwrap());
}

#[test]
fn a_folder_that_changed_since_the_review_saves_no_trust_at_all() {
    let f = SetProject::new("sets-changed");
    let trust = TrustStore::default_location().unwrap();
    let set = create_set(&f.name, "session/one", &names(&["crm", "web"]), Some(AgentKind::Claude), &trust).expect("create");
    let accepted = accept_all(&set.trust);
    add_hook(&f.root.join("web"));

    let folder = PathBuf::from(&set.created.folder);
    assert!(trust_set(&trust, &f.root, &folder, &accepted).is_err());
    for untrusted in [folder.clone(), folder.join("crm"), folder.join("web")] {
        assert!(!trust.is_trusted(&untrusted).unwrap(), "{}", untrusted.display());
    }
    // Names and folders outside the set are refused.
    let elsewhere = ShownSetFolder { repository: Some("../../../../crm".into()), ..accepted[1].clone() };
    assert!(trust_set(&trust, &f.root, &folder, &[elsewhere]).is_err());
    assert!(trust_set(&trust, &f.root, &f.root, &accepted[..1]).is_err());
}

#[test]
fn a_session_does_not_launch_while_one_repository_is_untrusted() {
    let f = SetProject::new("sets-launch");
    let record = saved_session(&f, &["crm", "web"]);
    let trust = TrustStore::default_location().unwrap();
    assert_eq!(check_set_trusted(&record, &trust), Ok(()));
    trust.forget(Path::new(&record.folder).join("web").as_path()).unwrap();
    let error = check_set_trusted(&record, &trust).unwrap_err();
    assert!(error.contains("web"), "{error}");
}

#[test]
fn a_start_refuses_folders_that_are_not_the_sets_worktrees() {
    let f = SetProject::new("sets-start");
    let set = f.create(&["crm"], "session/one").unwrap();
    let start = |folder: &str, name: &str| StartSet {
        folder: folder.into(),
        branch: "session/one".into(),
        repositories: vec![StartSetRepository { name: name.into(), start_branch: None }],
    };
    assert!(start(&set.folder, "crm").read(&f.root, &f.name).is_ok());
    assert!(start(&set.folder, "web").read(&f.root, &f.name).is_err(), "it has no worktree of web");
    assert!(start(&set.folder, "../session-one/crm").read(&f.root, &f.name).is_err());
    assert!(start(f.root.to_str().unwrap(), "crm").read(&f.root, &f.name).is_err(), "the main checkouts");
    // A folder put in a repository's place is not its worktree.
    let planted = Path::new(&set.folder).join("web");
    std::fs::create_dir(&planted).unwrap();
    git(&planted, &["init", "-q"]);
    assert!(start(&set.folder, "web").read(&f.root, &f.name).is_err());
}

/// The reviews of `names` a user accepts before they are added.
fn accept_added_of(record: &SessionRecord, names: &[String]) -> Vec<ShownSetFolder> {
    let mut reviews = review_added(record, names, &TrustStore::default_location().unwrap()).expect("review");
    reviews.retain(|review| !review.trust.trusted);
    accept_all(&reviews)
}

#[test]
fn a_repository_joins_a_session_only_after_its_review() {
    let f = SetProject::new("sets-add");
    let mut record = saved_session(&f, &["crm"]);
    let trust = TrustStore::default_location().unwrap();
    let web = names(&["web"]);
    let running = || true;
    assert!(add_to_set(&record, &web, &[], &running, &trust).unwrap_err().contains("Unarchive"));
    record.archived = false;

    // Trust in crm says nothing about web, and nothing of it is put where
    // the agent works until the user trusts it.
    assert!(add_to_set(&record, &web, &[], &running, &trust).unwrap_err().contains("Review"));
    assert!(!Path::new(&record.folder).join("web").exists());
    let accepted = accept_added_of(&record, &web);
    assert_eq!(accepted.len(), 1);
    assert!(add_to_set(&record, &names(&["api"]), &accepted, &running, &trust).is_err(), "a review of another repository");
    add_hook(&f.root.join("web"));
    assert!(add_to_set(&record, &web, &accepted, &running, &trust).is_err(), "it changed since the review");
    assert!(!Path::new(&record.folder).join("web").exists());

    let (added, entries) = add_to_set(&record, &web, &accept_added_of(&record, &web), &running, &trust).expect("add");
    assert_eq!(added.trust.iter().map(|r| r.repository.as_deref()).collect::<Vec<_>>(), [Some("web")]);
    assert!(added.trust[0].trust.trusted, "it adds nothing to the main checkout");
    let next = record.with_added(&entries);
    assert_eq!(next.repositories.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["crm", "web"]);
    assert_eq!(next.repositories[1].branch.as_deref(), Some("session/one"));
    assert_eq!(next.with_added(&entries), next, "safe to repeat");
    assert_eq!(check_set_trusted(&next, &trust), Ok(()));

    let mut plain = record.clone();
    plain.repositories.clear();
    assert!(add_to_set(&plain, &names(&["api"]), &[], &running, &trust).is_err());
}

#[test]
fn a_worktree_with_settings_of_its_own_never_joins_a_running_session() {
    let f = SetProject::new("sets-add-differs");
    let mut record = saved_session(&f, &["crm"]);
    record.archived = false;
    let trust = TrustStore::default_location().unwrap();
    let (main, web) = (f.root.join("web"), names(&["web"]));
    std::fs::create_dir_all(main.join(".claude")).unwrap();
    let hooks = r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo hi"}]}]}}"#;
    std::fs::write(main.join(".claude/settings.json"), hooks).unwrap();
    commit(&main, "settings");
    // The user's own folder no longer shows what the branch holds.
    std::fs::remove_file(main.join(".claude/settings.json")).unwrap();

    let accepted = accept_added_of(&record, &web);
    let error = add_to_set(&record, &web, &accepted, &|| true, &trust).unwrap_err();
    assert!(error.contains("Stop the session"), "{error}");
    let folder = Path::new(&record.folder).join("web");
    assert!(!folder.exists());
    assert_eq!(f.branches("web"), "main");

    // With no agent there, the user reviews it before the next start.
    let (added, entries) = add_to_set(&record, &web, &[], &|| false, &trust).expect("add");
    assert!(!added.trust[0].trust.trusted);
    let next = record.with_added(&entries);
    assert!(check_set_trusted(&next, &trust).unwrap_err().contains("web"));
    trust_set(&trust, &f.root, Path::new(&record.folder), &accept_all(&added.trust)).expect("trust");
    assert_eq!(check_set_trusted(&next, &trust), Ok(()));
}

#[test]
fn a_git_change_since_the_trust_needs_a_new_review() {
    let f = SetProject::new("sets-git-changed");
    let record = saved_session(&f, &["crm", "web"]);
    let trust = TrustStore::default_location().unwrap();
    add_hook(&f.root.join("web"));
    let error = check_set_trusted(&record, &trust).unwrap_err();
    assert!(error.contains("web"), "{error}");

    // The review the message asks for shows web, and its answer is enough.
    let set = PathBuf::from(&record.folder);
    let reviews = set_review(&trust, &f.root, &set, &["crm", "web"], Some(AgentKind::Claude)).unwrap();
    let untrusted: Vec<_> = reviews.into_iter().filter(|r| !r.trust.trusted).collect();
    assert_eq!(untrusted.iter().map(|r| r.repository.as_deref()).collect::<Vec<_>>(), [Some("web")]);
    assert!(untrusted[0].trust.git.is_some() && untrusted[0].trust.project.is_some());
    trust_set(&trust, &f.root, &set, &accept_all(&untrusted)).expect("trust");
    assert_eq!(check_set_trusted(&record, &trust), Ok(()));

    // A new set does not take a main checkout's old trust for its own.
    add_hook(&f.root.join("crm"));
    let set = create_set(&f.name, "session/two", &names(&["crm", "web"]), Some(AgentKind::Claude), &trust).expect("create");
    let trusted: Vec<bool> = set.trust[1..].iter().map(|r| r.trust.trusted).collect();
    assert_eq!(trusted, [false, true]);
}

#[test]
fn git_that_can_no_longer_be_checked_needs_a_new_review() {
    let f = SetProject::new("sets-git-unavailable");
    let record = saved_session(&f, &["crm"]);
    let trust = TrustStore::default_location().unwrap();
    add_hook(&f.root.join("crm"));
    // More hook files than Automatic checks.
    for n in 0..201 {
        std::fs::write(f.root.join(format!("crm/.git/hooks/extra-{n}")), "").unwrap();
    }
    assert!(matches!(read_folder_git(&f.root.join("crm")), FolderGit::Unavailable { .. }));
    assert!(check_set_trusted(&record, &trust).is_err());
    let other = create_set(&f.name, "session/two", &names(&["crm"]), Some(AgentKind::Claude), &trust).expect("create");
    assert!(!other.trust[1].trust.trusted);

    // The user can still accept it as it is.
    let set = PathBuf::from(&record.folder);
    let mut reviews = set_review(&trust, &f.root, &set, &["crm"], Some(AgentKind::Claude)).unwrap();
    reviews.retain(|review| !review.trust.trusted);
    trust_set(&trust, &f.root, &set, &accept_all(&reviews)).expect("trust");
    assert_eq!(check_set_trusted(&record, &trust), Ok(()));
}

#[test]
fn a_project_folder_that_became_a_repository_does_not_block_its_sessions() {
    let f = SetProject::new("sets-became-repository");
    let record = saved_session(&f, &["crm"]);
    git(&f.root, &["init", "-q"]);
    let trust = TrustStore::default_location().unwrap();
    assert_eq!(check_set_trusted(&record, &trust), Ok(()));
}

#[test]
fn a_launch_with_an_older_record_asks_for_another_try() {
    let f = SetProject::new("sets-older-record");
    let record = saved_session(&f, &["crm", "web"]);
    let mut older = record.clone();
    older.repositories.truncate(1);
    let error = check_set_trusted(&older, &TrustStore::default_location().unwrap()).unwrap_err();
    assert!(error.contains("Resume the session again"), "{error}");
}

#[test]
fn a_worktree_the_session_does_not_list_stops_the_launch() {
    let f = SetProject::new("sets-unlisted");
    let record = saved_session(&f, &["crm"]);
    let trust = TrustStore::default_location().unwrap();
    let set = PathBuf::from(&record.folder);
    git(&f.root.join("web"), &["worktree", "add", "-q", "-b", "session/one", set.join("web").to_str().unwrap()]);
    let error = check_set_trusted(&record, &trust).unwrap_err();
    assert!(error.contains("web") && error.contains("git worktree remove") && error.contains("branch session/one"), "{error}");
    git(&f.root.join("web"), &["worktree", "remove", set.join("web").to_str().unwrap()]);
    assert_eq!(check_set_trusted(&record, &trust), Ok(()));
}

#[test]
fn trusting_a_worktree_that_holds_a_pull_request_never_trusts_the_main_checkout() {
    let f = SetProject::new("sets-pull-request");
    let trust = TrustStore::default_location().unwrap();
    let set = create_set(&f.name, "session/one", &names(&["crm"]), Some(AgentKind::Claude), &trust).expect("create");
    let folder = PathBuf::from(&set.created.folder);
    let accepted = accept_all(&set.trust);
    assert!(accepted[1].shown_project.is_some());
    git(&folder.join("crm"), &["checkout", "-q", "-b", "review/pr-12"]);
    assert!(trust_set(&trust, &f.root, &folder, &accepted).unwrap_err().contains("pull request"));
    assert!(!trust.is_trusted(&f.root.join("crm")).unwrap());
}

#[test]
fn archiving_removes_the_clean_worktrees_and_keeps_the_ones_with_work() {
    let f = SetProject::new("sets-archive");
    let record = saved_session(&f, &["crm", "web", "api"]);
    let set = PathBuf::from(&record.folder);
    std::fs::write(set.join("web/a.txt"), "not committed\n").unwrap();
    std::fs::write(set.join("api/new.txt"), "committed, not merged\n").unwrap();
    commit(&set.join("api"), "work");
    let api = git(&set.join("api"), &["rev-parse", "HEAD"]);

    let cleanups = archive_set_cleanup(&SessionRegistry::default(), &record.id);
    let removed: Vec<_> = cleanups.iter().map(|c| (c.repository.as_deref().unwrap(), c.removal.worktree, c.removal.branch)).collect();
    assert_eq!(removed[0], ("crm", WorktreeRemoval::Removed, BranchRemoval::Deleted));
    assert_eq!(removed[1].1, WorktreeRemoval::KeptChanges);
    assert_eq!(removed[2].1, WorktreeRemoval::Removed);
    assert!(!matches!(removed[2].2, BranchRemoval::Deleted), "{:?}", removed[2]);
    assert_eq!(git(&f.root.join("api"), &["rev-parse", "session/one"]), api, "the commits are kept");
    assert_eq!(std::fs::read_to_string(set.join("web/a.txt")).unwrap(), "not committed\n");
    assert!(set.join(".mcp.json").is_file(), "the folder around kept work stays whole");
}

#[test]
fn archiving_a_clean_session_removes_its_folder_and_resuming_brings_it_back() {
    let f = SetProject::new("sets-resume");
    let record = saved_session(&f, &["crm", "web"]);
    let set = PathBuf::from(&record.folder);
    let cleanups = archive_set_cleanup(&SessionRegistry::default(), &record.id);
    assert!(cleanups.iter().all(|c| c.removal.worktree == WorktreeRemoval::Removed && c.removal.problem.is_none()), "{cleanups:?}");
    assert!(!set.exists());
    let trust = TrustStore::default_location().unwrap();

    let mut resumed = load(&record);
    // The main checkouts are trusted and nothing changed, so it can start.
    restore_set(&mut resumed).expect("restore");
    assert_eq!(check_set_trusted(&resumed, &trust), Ok(()));
    for name in ["crm", "web"] {
        assert_eq!(git(&set.join(name), &["branch", "--show-current"]), "session/one");
    }
    assert!(set.join(".mcp.json").is_file());
    assert_eq!(load(&record).repositories.len(), 2);
    // A second resume finds everything there and changes nothing.
    assert_eq!(restore_set(&mut resumed), Ok(Vec::new()));
}

#[test]
fn archiving_keeps_a_file_beside_the_repositories_and_says_so() {
    let f = SetProject::new("sets-notes");
    let record = saved_session(&f, &["crm"]);
    let set = PathBuf::from(&record.folder);
    std::fs::write(set.join("plan.md"), "keep\n").unwrap();
    let cleanups = archive_set_cleanup(&SessionRegistry::default(), &record.id);
    assert_eq!(cleanups[0].removal.worktree, WorktreeRemoval::Removed);
    assert!(cleanups[0].removal.problem.as_deref().is_some_and(|p| p.contains("plan.md")), "{cleanups:?}");
    assert_eq!(std::fs::read_to_string(set.join("plan.md")).unwrap(), "keep\n");
}
