//! Session sets on real repositories in temporary folders.

use super::*;
use crate::agent_sessions::queued_merge::tests::git;
use crate::sync::{BranchRemoval, WorktreeRemoval};

/// A registered project folder that is no repository and holds the
/// repositories `crm`, `web` and `api`, in a home of its own.
pub(crate) struct SetProject {
    _home: Option<core::TempTestHome>,
    _tmp: tempfile::TempDir,
    pub(crate) root: PathBuf,
    pub(crate) name: String,
}

pub(crate) const REPOSITORIES: [&str; 3] = ["crm", "web", "api"];

impl SetProject {
    pub(crate) fn new(name: &str) -> Self {
        Self::in_home(name, Some(core::temp_test_home()))
    }

    /// In the home every test shares, for code that runs on other threads,
    /// which do not see a test's own. `name` must be used once.
    pub(crate) fn in_shared_home(name: &str) -> Self {
        Self::in_home(name, None)
    }

    fn in_home(name: &str, home: Option<core::TempTestHome>) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("suite");
        for repository in REPOSITORIES {
            let main = root.join(repository);
            fs::create_dir_all(&main).unwrap();
            git(&main, &["init", "-q", "-b", "main"]);
            for (key, value) in [("user.name", "T"), ("user.email", "t@example.com"), ("commit.gpgSign", "false")] {
                git(&main, &["config", key, value]);
            }
            fs::write(main.join("a.txt"), "one\n").unwrap();
            commit(&main, "first");
        }
        fs::write(root.join("CLAUDE.md"), "# Suite\n\nOur own words.\n").unwrap();
        let project = Project {
            name: name.into(),
            directory: root.to_str().unwrap().into(),
            agents: vec!["claude".into()],
            manage_gitignore: true,
            ..Default::default()
        };
        core::save_project(name, &serde_json::to_string(&project).unwrap()).expect("register");
        Self { _home: home, _tmp: tmp, root, name: name.into() }
    }

    pub(crate) fn project(&self) -> Project {
        serde_json::from_str(&core::read_project(&self.name).expect("read")).expect("parse")
    }

    pub(crate) fn create(&self, repositories: &[&str], branch: &str) -> Result<CreatedSet, String> {
        create_session_set(&self.project(), &names(repositories), branch)
    }

    pub(crate) fn branches(&self, repository: &str) -> String {
        git(&self.root.join(repository), &["branch", "--format=%(refname:short)"])
    }
}

pub(crate) fn names(repositories: &[&str]) -> Vec<String> {
    repositories.iter().map(|name| name.to_string()).collect()
}

pub(crate) fn commit(repo: &Path, message: &str) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "--no-verify", "-m", message]);
}

fn remove_worktrees(f: &SetProject, set: &CreatedSet) {
    for repository in &set.repositories {
        let removed =
            remove_session_worktree(&f.project(), Path::new(&repository.folder), &set.branch, repository.start_branch.as_deref(), &|| false);
        assert_eq!((removed.worktree, removed.branch), (WorktreeRemoval::Removed, BranchRemoval::Deleted), "{removed:?}");
    }
}

#[test]
fn a_set_holds_a_worktree_of_each_repository_and_the_projects_config() {
    let f = SetProject::new("set-create");
    let set = f.create(&["crm", "web"], "session/one").expect("create");

    let folder = f.root.join(".automatic/worktrees/.sets/session-one");
    assert_eq!(PathBuf::from(&set.folder), folder);
    assert!(set.warnings.is_empty(), "{:?}", set.warnings);
    for (made, name) in set.repositories.iter().zip(["crm", "web"]) {
        assert_eq!(made.name, name);
        assert_eq!(PathBuf::from(&made.folder), folder.join(name));
        assert_eq!(made.start_branch.as_deref(), Some("main"));
        assert_eq!(git(&folder.join(name), &["branch", "--show-current"]), "session/one");
        // The config belongs to the set. The repositories stay as they are.
        assert_eq!(git(&folder.join(name), &["status", "--porcelain"]), "");
        assert!(!folder.join(name).join(".mcp.json").exists());
    }
    assert!(!folder.join("api").exists());
    assert!(folder.join(".mcp.json").is_file(), "the config was not copied");
    assert!(fs::read_to_string(folder.join("CLAUDE.md")).unwrap().contains("Our own words."));
    // The set is not a project, and the project is not changed.
    assert!(!folder.join(".automatic.json").exists());
    let mut own = Vec::new();
    files_at(&folder.join(".automatic"), &mut own, 0).unwrap();
    assert!(own.is_empty(), "{own:?}");
    assert_eq!(f.project().directory, f.root.to_string_lossy());
}

#[test]
fn the_automatic_service_finds_the_project_from_anywhere_in_a_set() {
    let f = SetProject::new("set-resolve");
    let set = f.create(&["crm"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);
    let summaries = core::get_project_summaries().unwrap();
    for from in [folder.clone(), folder.join("crm")] {
        let found = core::reading_checkout_of(Some(&from), &summaries).expect("a project");
        assert_eq!(found.name, f.name, "{}", from.display());
    }
    // A repository someone makes in the set is no part of the project.
    let own = folder.join("own");
    fs::create_dir(&own).unwrap();
    git(&own, &["init", "-q"]);
    assert_eq!(core::reading_checkout_of(Some(&own), &summaries).map(|s| s.name), None);
}

#[test]
fn a_set_that_cannot_be_made_whole_leaves_nothing() {
    let f = SetProject::new("set-rollback");
    git(&f.root.join("web"), &["branch", "session/one"]);

    let error = f.create(&["crm", "web"], "session/one").unwrap_err();
    assert!(error.starts_with("web: "), "{error}");
    assert!(!error.contains("was kept"), "{error}");
    assert!(!f.root.join(".automatic/worktrees/.sets/session-one").exists());
    assert_eq!(f.branches("crm"), "main");
    assert_eq!(f.branches("web"), "main\nsession/one", "a branch that was there stays");
    // The same set works once the cause is gone.
    git(&f.root.join("web"), &["branch", "-D", "session/one"]);
    f.create(&["crm", "web"], "session/one").expect("create");
}

#[test]
fn names_that_are_not_repositories_of_the_folder_are_refused() {
    let f = SetProject::new("set-names");
    #[cfg(unix)]
    std::os::unix::fs::symlink(f.root.join("crm"), f.root.join("linked")).unwrap();
    fs::create_dir(f.root.join("plain")).unwrap();
    let absolute = f.root.join("crm").to_string_lossy().into_owned();
    for bad in ["missing", "../suite/crm", "crm/.git", "", ".", "..", "plain", "linked", ".sets", absolute.as_str()] {
        assert!(f.create(&["web", bad], "session/one").is_err(), "{bad}");
        assert_eq!(f.branches("web"), "main", "{bad}");
    }
    assert!(f.create(&[], "session/one").unwrap_err().contains("at least one"));
    assert!(f.create(&["crm", "crm"], "session/one").unwrap_err().contains("named twice"));
    assert!(!f.root.join(".automatic/worktrees/.sets/session-one").exists());
}

#[test]
fn a_repository_is_added_later_or_not_at_all() {
    let f = SetProject::new("set-add");
    let set = f.create(&["crm"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);

    let added = add_to_session_set(&f.project(), &folder, "session/one", &names(&["web"])).expect("add");
    assert_eq!(added.repositories.len(), 1);
    assert_eq!(git(&folder.join("web"), &["branch", "--show-current"]), "session/one");

    // One that is there already stops the others, and stays.
    let error = add_to_session_set(&f.project(), &folder, "session/one", &names(&["api", "web"])).unwrap_err();
    assert!(error.contains("web: "), "{error}");
    assert_eq!(f.branches("api"), "main");
    assert!(folder.join("web/a.txt").is_file());

    for wrong in [f.root.clone(), f.root.join("crm"), folder.join("crm"), folder.join("../session-one/crm")] {
        assert!(add_to_session_set(&f.project(), &wrong, "session/one", &names(&["api"])).is_err(), "{}", wrong.display());
    }
    assert!(add_to_session_set(&f.project(), &folder, "session/two", &names(&["api"])).is_err());
}

#[cfg(unix)]
#[test]
fn a_set_behind_a_link_is_refused() {
    let f = SetProject::new("set-link");
    let elsewhere = tempfile::tempdir().unwrap();
    let sets = f.root.join(".automatic/worktrees/.sets");
    fs::create_dir_all(sets.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), &sets).unwrap();

    assert!(f.create(&["crm"], "session/one").is_err());
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    assert_eq!(f.branches("crm"), "main");
    fs::create_dir(elsewhere.path().join("session-one")).unwrap();
    assert!(session_set_of(&f.root, &sets.join("session-one")).is_err());
    assert!(restore_session_set_folder(&f.project(), &sets.join("session-two"), "session/two").is_err());
}

#[test]
fn a_clean_set_folder_goes_once_its_worktrees_are_gone() {
    let f = SetProject::new("set-remove");
    let set = f.create(&["crm", "web"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);
    remove_worktrees(&f, &set);
    fs::write(folder.join(".DS_Store"), "finder").unwrap();

    assert_eq!(remove_session_set_folder(&f.project(), &folder), Ok(SetFolderRemoval::Removed));
    assert!(!folder.exists());
    assert_eq!(remove_session_set_folder(&f.project(), &folder), Ok(SetFolderRemoval::Removed), "safe to repeat");
}

#[test]
fn a_set_folder_with_files_of_the_users_is_kept_whole() {
    let f = SetProject::new("set-keep");
    let set = f.create(&["crm"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);
    remove_worktrees(&f, &set);
    fs::create_dir(folder.join("notes")).unwrap();
    fs::write(folder.join("notes/plan.md"), "keep me\n").unwrap();
    let mut edited = fs::read_to_string(folder.join("CLAUDE.md")).unwrap();
    edited.push_str("\nAn agent's note.\n");
    fs::write(folder.join("CLAUDE.md"), &edited).unwrap();

    // A project sync must not take the edited file for its own.
    assert!(sync_project_sets(&f.project()).is_empty());
    let kept = remove_session_set_folder(&f.project(), &folder).expect("read");
    assert_eq!(kept, SetFolderRemoval::Kept { files: vec!["CLAUDE.md".into(), "notes/plan.md".into()], count: 2 });
    assert!(fs::read_to_string(folder.join("CLAUDE.md")).unwrap().contains("An agent's note."));
    assert!(folder.join(".mcp.json").is_file(), "nothing is removed from a folder that is kept");
}

#[test]
fn a_set_folder_with_a_worktree_in_it_is_never_removed() {
    let f = SetProject::new("set-in-use");
    let set = f.create(&["crm"], "session/one").expect("create");
    let kept = remove_session_set_folder(&f.project(), Path::new(&set.folder)).expect("read");
    assert!(matches!(kept, SetFolderRemoval::Kept { .. }), "{kept:?}");
    assert!(Path::new(&set.folder).join("crm/a.txt").is_file());
    // Nor is any folder that is not a set.
    for wrong in [f.root.clone(), f.root.join("crm"), f.root.join(".automatic")] {
        assert!(remove_session_set_folder(&f.project(), &wrong).is_err(), "{}", wrong.display());
    }
}

#[test]
fn a_damaged_record_keeps_the_set_folder() {
    let f = SetProject::new("set-damaged");
    let set = f.create(&["crm"], "session/one").expect("create");
    remove_worktrees(&f, &set);
    fs::write(Path::new(&set.folder).join(SET_RECORD), "{").unwrap();
    let error = remove_session_set_folder(&f.project(), Path::new(&set.folder)).unwrap_err();
    assert!(error.contains("is damaged"), "{error}");
    assert!(Path::new(&set.folder).join(".mcp.json").is_file());
}

#[test]
fn a_project_sync_reaches_the_set_and_none_of_its_worktrees() {
    let f = SetProject::new("set-sync");
    let set = f.create(&["crm"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);
    fs::remove_file(folder.join(".mcp.json")).unwrap();

    super::super::sync_project(&f.project()).expect("sync");
    assert!(folder.join(".mcp.json").is_file(), "the project sync skipped the set");
    assert_eq!(git(&folder.join("crm"), &["status", "--porcelain", "--ignored"]), "");
    // What the sync wrote is still Automatic's.
    remove_worktrees(&f, &set);
    assert_eq!(remove_session_set_folder(&f.project(), &folder), Ok(SetFolderRemoval::Removed));
}

#[test]
fn a_set_folder_that_is_gone_comes_back() {
    let f = SetProject::new("set-restore");
    let set = f.create(&["crm"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);
    assert_eq!(restore_session_set_folder(&f.project(), &folder, "session/one"), Ok(None), "it is there");
    remove_worktrees(&f, &set);
    remove_session_set_folder(&f.project(), &folder).unwrap();

    assert_eq!(restore_session_set_folder(&f.project(), &folder, "session/one"), Ok(Some(Vec::new())));
    assert!(folder.join(".mcp.json").is_file());
    assert!(restore_session_set_folder(&f.project(), &folder, "session/two").is_err(), "another branch's folder");
}

#[test]
fn a_read_only_project_takes_no_set() {
    let f = SetProject::new("set-read-only");
    core::set_project_read_only(&f.name, true).unwrap();
    assert!(f.create(&["crm"], "session/one").is_err());
    assert_eq!(f.branches("crm"), "main");
}

/// Make `repository` run a hook that leaves `ran` beside the repositories
/// each time git checks something out in it.
#[cfg(unix)]
fn add_checkout_hook(f: &SetProject, repository: &str) {
    use std::os::unix::fs::PermissionsExt;
    let hook = f.root.join(repository).join(".git/hooks/post-checkout");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", f.root.join("ran").display())).unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn no_hook_runs_when_a_worktree_is_made_added_or_restored() {
    let f = SetProject::new("set-hooks");
    let ran = f.root.join("ran");
    add_checkout_hook(&f, "crm");
    add_checkout_hook(&f, "web");
    git(&f.root.join("crm"), &["checkout", "-q", "-b", "other"]);
    assert!(ran.exists(), "the hook works");
    git(&f.root.join("crm"), &["checkout", "-q", "main"]);
    fs::remove_file(&ran).unwrap();

    let set = f.create(&["crm"], "session/one").expect("create");
    let folder = PathBuf::from(&set.folder);
    add_to_session_set(&f.project(), &folder, "session/one", &names(&["web"])).expect("add");
    remove_worktrees(&f, &set);
    super::super::restore_session_worktree(&f.project(), &folder.join("crm"), "session/one", None, &|_| Ok(())).expect("restore");
    assert!(folder.join("crm/a.txt").is_file());
    assert!(!ran.exists(), "a hook ran before the user trusted the repository");
}

#[cfg(unix)]
#[test]
fn a_link_to_another_place_in_the_project_is_refused_too() {
    let f = SetProject::new("set-inner-link");
    let inside = f.root.join("inside");
    fs::create_dir(&inside).unwrap();
    fs::create_dir_all(f.root.join(".automatic/worktrees")).unwrap();
    std::os::unix::fs::symlink(&inside, f.root.join(".automatic/worktrees/.sets")).unwrap();
    assert!(f.create(&["crm"], "session/one").unwrap_err().contains("is a link"));
    assert_eq!(fs::read_dir(&inside).unwrap().count(), 0);
    assert_eq!(f.branches("crm"), "main");
}

#[test]
fn a_recorded_path_outside_the_set_is_not_read() {
    let f = SetProject::new("set-record-paths");
    let set = f.create(&["crm"], "session/one").expect("create");
    let set = Path::new(&set.folder);
    let absolute = f.root.join("CLAUDE.md");
    let text = serde_json::json!({ "files": { "../x": "1", "a/../../x": "1", absolute.to_str().unwrap(): "1", "notes/a.md": "1" } });
    fs::write(set.join(SET_RECORD), text.to_string()).unwrap();
    assert_eq!(read_record(set).unwrap().files.into_keys().collect::<Vec<_>>(), ["notes/a.md"]);
}

#[test]
fn an_ignored_agent_file_in_a_worktree_of_a_set_is_kept() {
    let f = SetProject::new("set-ignored");
    fs::write(f.root.join("crm/.gitignore"), "CLAUDE.md\n").unwrap();
    commit(&f.root.join("crm"), "ignore");
    let set = f.create(&["crm"], "session/one").expect("create");
    let crm = Path::new(&set.folder).join("crm");
    fs::write(crm.join("CLAUDE.md"), "written by hand\n").unwrap();
    let removed = remove_session_worktree(&f.project(), &crm, "session/one", Some("main"), &|| false);
    assert_eq!(removed.worktree, WorktreeRemoval::KeptChanges, "{removed:?}");
    assert_eq!(fs::read_to_string(crm.join("CLAUDE.md")).unwrap(), "written by hand\n");
}

#[test]
fn a_new_set_can_be_taken_back_but_never_its_work() {
    let f = SetProject::new("set-undo");
    let set = f.create(&["crm", "web"], "session/one").expect("create");
    assert_eq!(undo_session_set(&f.project(), &set), Vec::<String>::new());
    assert!(!Path::new(&set.folder).exists());
    assert_eq!(f.branches("crm"), "main");

    let set = f.create(&["crm", "web"], "session/one").expect("the name is free again");
    fs::write(Path::new(&set.folder).join("web/new.txt"), "work\n").unwrap();
    assert!(!undo_session_set(&f.project(), &set).is_empty());
    assert!(Path::new(&set.folder).join("web/new.txt").is_file());
    assert!(!Path::new(&set.folder).join("crm").exists());
}
