use super::*;
use crate::core::git_guard::GitVersion;
use std::fs;

/// Plain git for test setup. Never used by the code under test.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(path, text).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

/// A repository with one commit holding `README.md`, and its own identity.
struct Repo {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

fn repo() -> Repo {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = fs::canonicalize(tmp.path())
        .expect("canonical")
        .join("repo");
    fs::create_dir_all(&root).expect("mkdir");
    git(&root, &["init", "-q"]);
    git(&root, &["config", "user.name", "Test"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    write(&root.join("README.md"), "readme\n");
    git(&root, &["add", "README.md"]);
    git(&root, &["commit", "-q", "-m", "init"]);
    Repo { _tmp: tmp, root }
}

fn project_at(dir: &Path) -> Project {
    Project {
        name: "app".into(),
        directory: dir.to_str().unwrap().into(),
        agents: vec!["claude".into()],
        ..Default::default()
    }
}

/// The paths the tests' syncs may change, relative to the project folder.
fn scope() -> Vec<String> {
    [
        ".automatic.json",
        ".gitignore",
        "CLAUDE.md",
        "AGENTS.md",
        ".mcp.json",
        ".claude",
        ".agents",
        ".automatic",
    ]
    .map(String::from)
    .to_vec()
}

fn install() -> GitInstall {
    git_guard::git_install().expect("git is installed").clone()
}

fn ready(dir: &Path) -> Before {
    let before = prepare(dir, &scope(), Some(&install()));
    assert!(
        matches!(before, Before::Ready(_)),
        "not ready: {}",
        describe(&before)
    );
    before
}

fn describe(before: &Before) -> String {
    match before {
        Before::Off => "off".into(),
        Before::Skip(reason) => format!("skip: {reason}"),
        Before::Ready(_) => "ready".into(),
    }
}

fn abs(dir: &Path, rel: &str) -> String {
    dir.join(rel).display().to_string()
}

fn head_subject(dir: &Path) -> String {
    git(dir, &["log", "-1", "--format=%s"]).trim().to_string()
}

fn head_files(dir: &Path) -> Vec<String> {
    let out = git(dir, &["show", "--name-only", "--format=", "HEAD"]);
    out.lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn staged(dir: &Path) -> Vec<String> {
    let out = git(dir, &["diff", "--cached", "--name-only"]);
    out.lines().map(str::to_string).collect()
}

fn commit_count(dir: &Path) -> usize {
    git(dir, &["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap()
}

// ── Pure parts ────────────────────────────────────────────────────────────────

#[test]
fn the_message_lists_up_to_three_paths() {
    let paths = |n: usize| (0..n).map(|i| format!("f{i}")).collect::<Vec<_>>();
    assert_eq!(commit_message(&paths(1)), "chore(automatic): f0");
    assert_eq!(commit_message(&paths(3)), "chore(automatic): f0, f1, f2");
    assert_eq!(
        commit_message(&paths(4)),
        "chore(automatic): multiple files updated"
    );
}

#[test]
fn status_records_are_parsed_with_deletions_and_folders() {
    let out = b" M CLAUDE.md\0D  gone.md\0 D .agents/x.md\0?? new/\0?? a b.txt\0";
    let entries = parse_status(out);
    let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        ["CLAUDE.md", "gone.md", ".agents/x.md", "new/", "a b.txt"]
    );
    let deleted: Vec<bool> = entries.iter().map(|e| e.deleted).collect();
    assert_eq!(deleted, [false, true, true, false, false]);
}

#[test]
fn only_changed_paths_that_were_clean_before_are_selected() {
    let dirty = Dirty::of(parse_status(b" M CLAUDE.md\0?? .claude/mine/\0"));
    let wanted = Wanted {
        owned: ".automatic.json".into(),
        written: vec!["CLAUDE.md".into(), ".claude".into(), "AGENTS.md".into()],
        managed: vec![".agents".into()],
    };
    let after = parse_status(
        b" M .automatic.json\0 M CLAUDE.md\0?? .claude/mine/a.md\0?? .claude/agents/b.md\0\
          ?? AGENTS.md.bak\0 D .agents/old.md\0 M .agents/edited.md\0?? other.txt\0",
    );
    assert_eq!(
        select_paths(&dirty, &after, &wanted),
        [".agents/old.md", ".automatic.json", ".claude/agents/b.md"]
    );
}

// ── Committing ────────────────────────────────────────────────────────────────

#[test]
fn a_sync_change_is_committed_with_its_paths_in_the_message() {
    let repo = repo();
    let dir = &repo.root;
    let before = ready(dir);
    write(&dir.join(".automatic.json"), "{}\n");
    write(&dir.join("CLAUDE.md"), "# rules\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): .automatic.json, CLAUDE.md".into())
    );
    assert_eq!(
        head_subject(dir),
        "chore(automatic): .automatic.json, CLAUDE.md"
    );
    assert_eq!(head_files(dir), [".automatic.json", "CLAUDE.md"]);
}

#[test]
fn four_changed_files_get_the_short_message() {
    let repo = repo();
    let dir = &repo.root;
    let before = ready(dir);
    let names = [
        "CLAUDE.md",
        "AGENTS.md",
        ".mcp.json",
        ".claude/settings.json",
    ];
    for name in names {
        write(&dir.join(name), "x\n");
    }
    let written: Vec<String> = names.iter().map(|n| abs(dir, n)).collect();
    let outcome = commit_after_sync(&project_at(dir), before, &written, &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): multiple files updated".into())
    );
    assert_eq!(head_files(dir).len(), 4);
}

#[test]
fn nothing_changed_makes_no_commit() {
    let repo = repo();
    let dir = &repo.root;
    let before = ready(dir);
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, "README.md")], &[]);
    assert_eq!(outcome, Outcome::Nothing);
    assert_eq!(commit_count(dir), 1);
}

#[test]
fn the_users_staged_change_stays_staged_and_out_of_the_commit() {
    let repo = repo();
    let dir = &repo.root;
    write(&dir.join("notes.txt"), "mine\n");
    write(&dir.join("README.md"), "edited\n");
    git(dir, &["add", "notes.txt", "README.md"]);
    let before = ready(dir);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): CLAUDE.md".into())
    );
    assert_eq!(head_files(dir), ["CLAUDE.md"]);
    assert_eq!(staged(dir), ["README.md", "notes.txt"]);
}

#[test]
fn a_file_the_user_had_changed_is_left_out() {
    let repo = repo();
    let dir = &repo.root;
    write(&dir.join("CLAUDE.md"), "v1\n");
    git(dir, &["add", "CLAUDE.md"]);
    git(dir, &["commit", "-q", "-m", "claude"]);
    write(&dir.join("CLAUDE.md"), "the user's edit\n");
    let before = ready(dir);
    write(&dir.join("CLAUDE.md"), "the user's edit\nsync\n");
    write(&dir.join("AGENTS.md"), "agents\n");
    let written = [abs(dir, "CLAUDE.md"), abs(dir, "AGENTS.md")];
    let outcome = commit_after_sync(&project_at(dir), before, &written, &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): AGENTS.md".into())
    );
    assert_eq!(head_files(dir), ["AGENTS.md"]);
    assert!(git(dir, &["status", "--porcelain"]).contains(" M CLAUDE.md"));
}

#[test]
fn an_untracked_file_the_user_made_in_a_written_folder_is_left_out() {
    let repo = repo();
    let dir = &repo.root;
    write(&dir.join(".claude/agents/mine.md"), "mine\n");
    let before = ready(dir);
    write(&dir.join(".claude/agents/synced.md"), "synced\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, ".claude/agents")], &[]);
    assert_eq!(
        outcome,
        Outcome::Nothing,
        "the whole folder was the user's before the sync"
    );
}

#[test]
fn a_dirty_automatic_json_is_still_committed() {
    let repo = repo();
    let dir = &repo.root;
    write(&dir.join(".automatic.json"), "{\"a\":1}\n");
    let before = ready(dir);
    write(&dir.join(".automatic.json"), "{\"a\":2}\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): .automatic.json".into())
    );
}

#[test]
fn a_managed_file_the_sync_deleted_is_committed() {
    let repo = repo();
    let dir = &repo.root;
    write(&dir.join(".agents/skills/old/SKILL.md"), "old\n");
    git(dir, &["add", ".agents"]);
    git(dir, &["commit", "-q", "-m", "skill"]);
    let before = ready(dir);
    fs::remove_dir_all(dir.join(".agents/skills/old")).unwrap();
    let outcome = commit_after_sync(&project_at(dir), before, &[], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): .agents/skills/old/SKILL.md".into())
    );
    assert!(!git(dir, &["ls-files"]).contains("SKILL.md"));
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
}

#[test]
fn a_project_in_a_subfolder_commits_with_repository_paths() {
    let repo = repo();
    let dir = repo.root.join("app");
    fs::create_dir_all(&dir).unwrap();
    let before = ready(&dir);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    write(&repo.root.join("CLAUDE.md"), "not this project's\n");
    let outcome = commit_after_sync(&project_at(&dir), before, &[abs(&dir, "CLAUDE.md")], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): app/CLAUDE.md".into())
    );
    assert_eq!(head_files(&repo.root), ["app/CLAUDE.md"]);
}

#[test]
fn a_written_file_outside_the_scope_is_not_committed() {
    let repo = repo();
    let dir = &repo.root;
    let before = ready(dir);
    write(&dir.join("src/main.rs"), "fn main() {}\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, "src/main.rs")], &[]);
    assert_eq!(outcome, Outcome::Nothing);
}

/// A shell script that records it ran in `marker` and passes its input
/// through, as a clean filter does.
#[cfg(unix)]
fn filter_script(path: &Path, marker: &Path) {
    use std::os::unix::fs::PermissionsExt;
    write(
        path,
        &format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// The repository config includes a file that does not exist before the
/// sync, and the sync writes it, as a custom skill from a committed
/// `.automatic.json` could. The filter it defines must be turned off for the
/// status, add and commit after the sync.
#[cfg(unix)]
#[test]
fn a_filter_in_a_config_file_the_sync_writes_does_not_run() {
    let repo = repo();
    let dir = &repo.root;
    let outside = dir.parent().unwrap();
    let marker = outside.join("ran");
    let script = outside.join("clean.sh");
    filter_script(&script, &marker);
    git(
        dir,
        &["config", "include.path", "../.agents/skills/x/SKILL.md"],
    );
    write(&dir.join(".gitattributes"), "* filter=x\n");
    git(dir, &["add", ".gitattributes"]);
    git(dir, &["commit", "-q", "-m", "attributes"]);
    assert!(!marker.exists(), "the filter is not defined yet");

    let before = ready(dir);
    let skill = dir.join(".agents/skills/x/SKILL.md");
    write(
        &skill,
        &format!("[filter \"x\"]\n\tclean = {}\n", script.display()),
    );
    write(&dir.join("CLAUDE.md"), "# rules\n");
    let written = [skill.display().to_string(), abs(dir, "CLAUDE.md")];
    let outcome = commit_after_sync(&project_at(dir), before, &written, &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): .agents/skills/x/SKILL.md, CLAUDE.md".into())
    );
    assert!(!marker.exists(), "the included clean filter ran");

    write(&dir.join("plain.txt"), "plain\n");
    git(dir, &["add", "plain.txt"]);
    assert!(marker.exists(), "plain git does run the included filter");
}

// ── Skips and failures ────────────────────────────────────────────────────────

#[test]
fn a_folder_outside_a_repository_is_off() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(matches!(
        prepare(tmp.path(), &scope(), Some(&install())),
        Before::Off
    ));
}

#[test]
fn no_git_or_old_git_is_skipped_with_a_reason() {
    let repo = repo();
    assert!(matches!(
        prepare(&repo.root, &scope(), None),
        Before::Skip(_)
    ));
    let old = install().with_version(GitVersion::new(2, 30));
    match prepare(&repo.root, &scope(), Some(&old)) {
        Before::Skip(reason) => assert!(reason.contains("needs git 2.31 or later"), "{reason}"),
        other => panic!("{}", describe(&other)),
    }
}

#[test]
fn a_merge_in_progress_is_skipped() {
    let repo = repo();
    let dir = &repo.root;
    let before = ready(dir);
    let head = git(dir, &["rev-parse", "HEAD"]);
    write(&dir.join(".git/MERGE_HEAD"), &head);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    match commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]) {
        Outcome::Skipped(reason) => assert!(reason.contains("a merge is in progress"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(commit_count(dir), 1);
}

#[test]
fn a_rebase_or_cherry_pick_in_progress_is_skipped() {
    for (state, operation) in [
        ("rebase-merge/head-name", "a rebase"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("sequencer/todo", "a cherry-pick or revert"),
    ] {
        let repo = repo();
        let dir = &repo.root;
        let before = ready(dir);
        write(&dir.join(".git").join(state), "x\n");
        write(&dir.join("CLAUDE.md"), "# rules\n");
        match commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]) {
            Outcome::Skipped(reason) => {
                assert!(
                    reason.contains(&format!("{operation} is in progress")),
                    "{reason}"
                )
            }
            other => panic!("{state}: {other:?}"),
        }
        assert_eq!(commit_count(dir), 1);
    }
}

#[test]
fn a_detached_head_is_skipped() {
    let repo = repo();
    let dir = &repo.root;
    git(dir, &["checkout", "-q", "--detach"]);
    let before = ready(dir);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    match commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]) {
        Outcome::Skipped(reason) => assert!(reason.contains("detached"), "{reason}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_repository_with_no_commits_is_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fs::canonicalize(tmp.path()).unwrap();
    git(&dir, &["init", "-q"]);
    let before = ready(&dir);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    match commit_after_sync(&project_at(&dir), before, &[abs(&dir, "CLAUDE.md")], &[]) {
        Outcome::Skipped(reason) => assert!(reason.contains("no commits yet"), "{reason}"),
        other => panic!("{other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn a_failed_commit_unstages_its_files() {
    let repo = repo();
    let dir = &repo.root;
    let outside = dir.parent().unwrap();
    // No identity anywhere git looks, so the commit itself fails.
    git(dir, &["config", "--unset", "user.name"]);
    git(dir, &["config", "--unset", "user.email"]);
    let global = outside.join("global.gitconfig");
    write(&global, "[user]\n\tuseConfigOnly = true\n");
    let Some(no_identity) = install().with_global_config(outside, &global, "user.useConfigOnly")
    else {
        eprintln!("skipped: this git does not read GIT_CONFIG_GLOBAL");
        return;
    };
    // The user's own staged edit to `.automatic.json` must survive the failure.
    write(&dir.join(".automatic.json"), "{\"mine\":true}\n");
    git(dir, &["add", ".automatic.json"]);
    let before = prepare(dir, &scope(), Some(&no_identity));
    assert!(matches!(before, Before::Ready(_)), "{}", describe(&before));
    write(&dir.join("CLAUDE.md"), "# rules\n");
    match commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]) {
        Outcome::Failed(error) => assert!(error.contains("user.name and user.email"), "{error}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        staged(dir),
        [".automatic.json"],
        "only the user's staged change stays staged"
    );
    assert_eq!(commit_count(dir), 1);
}

// ── Hooks ─────────────────────────────────────────────────────────────────────

#[cfg(unix)]
fn hook_script(path: &Path, marker: &Path) {
    use std::os::unix::fs::PermissionsExt;
    write(
        path,
        &format!("#!/bin/sh\necho \"$0\" >> '{}'\n", marker.display()),
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
const HOOKS: [&str; 6] = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "post-index-change",
    "reference-transaction",
];

/// Commit one change the way a sync does, and check nothing wrote `marker`.
/// Then commit with plain git, to prove the hooks were armed.
#[cfg(unix)]
fn assert_hooks_do_not_run(repo: &Repo, marker: &Path) {
    let dir = &repo.root;
    let before = ready(dir);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): CLAUDE.md".into())
    );
    assert!(
        !marker.exists(),
        "a hook ran: {}",
        fs::read_to_string(marker).unwrap_or_default()
    );

    write(&dir.join("plain.txt"), "plain\n");
    git(dir, &["add", "plain.txt"]);
    git(dir, &["commit", "-q", "-m", "plain"]);
    assert!(marker.exists(), "the hooks were never armed");
}

#[cfg(unix)]
#[test]
fn hooks_in_the_git_folder_do_not_run() {
    let repo = repo();
    let marker = repo.root.parent().unwrap().join("ran");
    for hook in HOOKS {
        hook_script(&repo.root.join(".git/hooks").join(hook), &marker);
    }
    assert_hooks_do_not_run(&repo, &marker);
}

#[cfg(unix)]
#[test]
fn hooks_in_a_configured_hooks_path_do_not_run() {
    let repo = repo();
    let marker = repo.root.parent().unwrap().join("ran");
    let hooks = repo.root.parent().unwrap().join("my-hooks");
    for hook in HOOKS {
        hook_script(&hooks.join(hook), &marker);
    }
    git(
        &repo.root,
        &["config", "core.hooksPath", hooks.to_str().unwrap()],
    );
    assert_hooks_do_not_run(&repo, &marker);
}

#[cfg(unix)]
#[test]
fn config_based_hooks_do_not_run() {
    let repo = repo();
    let dir = &repo.root;
    let marker = dir.parent().unwrap().join("ran");
    let script = dir.parent().unwrap().join("hook.sh");
    hook_script(&script, &marker);
    git(
        dir,
        &["config", "hook.evil.command", script.to_str().unwrap()],
    );
    for event in ["pre-commit", "post-commit", "post-index-change"] {
        git(dir, &["config", "--add", "hook.evil.event", event]);
    }
    let before = ready(dir);
    write(&dir.join("CLAUDE.md"), "# rules\n");
    let outcome = commit_after_sync(&project_at(dir), before, &[abs(dir, "CLAUDE.md")], &[]);
    assert_eq!(
        outcome,
        Outcome::Committed("chore(automatic): CLAUDE.md".into())
    );
    assert!(!marker.exists(), "a config-based hook ran");
    // Older git has no config-based hooks, so there is nothing to prove.
    write(&dir.join("plain.txt"), "plain\n");
    git(dir, &["add", "plain.txt"]);
    git(dir, &["commit", "-q", "-m", "plain"]);
    if !marker.exists() {
        eprintln!("this git does not run config-based hooks");
    }
}

#[test]
fn the_commit_command_turns_off_hooks_and_signing() {
    let config = git_guard::parse_repo_config(
        b"local\0hook.evil.command\nx\0global\0hook.pre-commit.enabled\ntrue\0",
    );
    let command = git_guard::commit_command(&install(), Path::new("/repo"), &config).unwrap();
    let env: Vec<(String, String)> = command
        .get_envs()
        .filter_map(|(k, v)| {
            Some((
                k.to_string_lossy().into_owned(),
                v?.to_string_lossy().into_owned(),
            ))
        })
        .collect();
    let value_of = |key: &str| {
        let index = env
            .iter()
            .find(|(_, v)| v == key)
            .map(|(k, _)| k.trim_start_matches("GIT_CONFIG_KEY_").to_string())?;
        env.iter()
            .find(|(k, _)| *k == format!("GIT_CONFIG_VALUE_{index}"))
            .map(|(_, v)| v.clone())
    };
    let hooks_path = value_of("core.hooksPath").expect("hooksPath");
    assert!(
        Path::new(&hooks_path).is_file(),
        "{hooks_path} must be a file, so it holds no hooks"
    );
    assert_eq!(value_of("commit.gpgSign").as_deref(), Some("false"));
    assert_eq!(value_of("hook.evil.enabled").as_deref(), Some("false"));
    assert_eq!(
        value_of("hook.pre-commit.enabled").as_deref(),
        Some("false")
    );
    assert_eq!(
        value_of("hook.post-index-change.enabled").as_deref(),
        Some("false")
    );
}

// ── Settings ──────────────────────────────────────────────────────────────────

fn register(dir: &Path) -> Project {
    register_with(dir, |_| {})
}

fn register_with(dir: &Path, change: impl FnOnce(&mut Project)) -> Project {
    let mut project = project_at(dir);
    change(&mut project);
    crate::core::save_project("app", &serde_json::to_string(&project).unwrap()).expect("register");
    reread()
}

fn reread() -> Project {
    serde_json::from_str(&crate::core::read_project("app").expect("read")).expect("parse")
}

#[test]
fn the_setting_is_off_by_default_and_the_project_choice_wins() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    let project = register(&repo.root);
    assert!(matches!(before_sync(&project, &scope()), Before::Off));

    crate::core::set_project_auto_commit("app", Some(true)).unwrap();
    assert!(matches!(before_sync(&project, &scope()), Before::Ready(_)));

    crate::core::update_settings(crate::core::SettingsRead::Strict, |mut s| {
        s.auto_commit_default = true;
        s
    })
    .unwrap();
    crate::core::set_project_auto_commit("app", Some(false)).unwrap();
    assert!(matches!(before_sync(&project, &scope()), Before::Off));
    crate::core::set_project_auto_commit("app", None).unwrap();
    assert!(matches!(before_sync(&project, &scope()), Before::Ready(_)));
}

#[test]
fn the_choice_lives_only_in_the_registry_pointer_and_survives_a_save() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    register(&repo.root);
    crate::core::set_project_auto_commit("app", Some(false)).unwrap();
    assert_eq!(reread().local_auto_commit, Some(false));

    let mut edited = reread();
    edited.local_auto_commit = Some(true);
    edited.description = "edited".into();
    crate::core::save_project("app", &serde_json::to_string(&edited).unwrap()).unwrap();
    let saved = reread();
    assert_eq!(saved.description, "edited");
    assert_eq!(
        saved.local_auto_commit,
        Some(false),
        "save_project keeps the stored choice"
    );

    for file in [".automatic.json", ".automatic/project.json"] {
        let text = fs::read_to_string(repo.root.join(file)).unwrap_or_default();
        assert!(
            !text.contains("local_auto_commit"),
            "{file} holds the choice: {text}"
        );
    }
}

#[test]
fn a_sync_with_the_setting_on_commits_its_files() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    let dir = &repo.root;
    write(&dir.join("notes.txt"), "mine\n");
    git(dir, &["add", "notes.txt"]);
    let mut project = register(dir);
    crate::core::set_project_auto_commit("app", Some(true)).unwrap();
    let written = crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
    assert!(!written.is_empty());
    assert!(
        head_subject(dir).starts_with("chore(automatic): "),
        "{}",
        head_subject(dir)
    );
    let files = head_files(dir);
    assert!(files.contains(&".automatic.json".to_string()), "{files:?}");
    assert!(files.contains(&"CLAUDE.md".to_string()), "{files:?}");
    assert!(!files.contains(&"notes.txt".to_string()));
    assert_eq!(staged(dir), ["notes.txt"]);
}

#[test]
fn a_sync_commits_the_custom_rule_file_it_wrote() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    let mut project = register_with(&repo.root, |p| {
        p.custom_rules = vec![crate::core::CustomRule { name: "House rules".into(), content: "Use tabs.".into() }];
    });
    crate::core::set_project_auto_commit("app", Some(true)).unwrap();
    crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
    let files = head_files(&repo.root);
    assert!(files.contains(&".automatic/instructions/custom-house-rules.md".to_string()), "{files:?}");
}

#[test]
fn a_sync_with_the_setting_off_commits_nothing() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    let mut project = register(&repo.root);
    crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
    assert_eq!(commit_count(&repo.root), 1);
}

#[test]
fn a_managed_gitignore_is_committed() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    let dir = &repo.root;
    let mut project = register_with(dir, |p| p.manage_gitignore = true);
    crate::core::set_project_auto_commit("app", Some(true)).unwrap();
    crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
    let files = head_files(dir);
    assert!(files.contains(&".gitignore".to_string()), "{files:?}");
}

#[test]
fn sync_to_directory_never_commits() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    register(&repo.root);
    crate::core::set_project_auto_commit("app", Some(true)).unwrap();
    let mut project = reread();
    let written = crate::sync::sync_to_directory(&mut project).expect("sync");
    assert!(!written.is_empty());
    assert_eq!(commit_count(&repo.root), 1);
}

#[test]
fn a_session_worktree_sync_never_commits() {
    let _home = crate::core::temp_test_home();
    let repo = repo();
    let dir = &repo.root;
    register(dir);
    crate::core::set_project_auto_commit("app", Some(true)).unwrap();
    git(dir, &["worktree", "add", "-q", "-b", "feature", "../wt"]);
    let worktree = dir.parent().unwrap().join("wt");
    let synced = crate::sync::sync_linked_worktree(&worktree).expect("worktree sync");
    assert!(!synced.written.is_empty());
    assert_eq!(commit_count(&worktree), 1);
    assert_eq!(commit_count(dir), 1);
}
