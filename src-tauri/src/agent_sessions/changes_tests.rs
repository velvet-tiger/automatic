use super::*;
use crate::core::git_ops::diff::added_file_body;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

// ── Parsing ───────────────────────────────────────────────────────────────────

#[test]
fn reads_name_status_and_numstat() {
    let statuses = parse_name_status(b"M\0src/a.rs\0A\0new file.txt\0D\0gone.md\0T\0link\0U\0both.rs\0");
    assert_eq!(
        statuses,
        vec![
            (ChangeKind::Modified, "src/a.rs".to_string()),
            (ChangeKind::Added, "new file.txt".to_string()),
            (ChangeKind::Deleted, "gone.md".to_string()),
            (ChangeKind::TypeChanged, "link".to_string()),
            (ChangeKind::Conflicted, "both.rs".to_string()),
        ]
    );
    let counts = parse_numstat(b"3\t1\tsrc/a.rs\0-\t-\timage.png\0");
    assert_eq!(counts.get("src/a.rs"), Some(&(Some(3), Some(1))));
    assert_eq!(counts.get("image.png"), Some(&(None, None)));
}

#[test]
fn a_file_without_counts_is_listed_without_them() {
    let files = merge_tracked(&[(ChangeKind::Conflicted, "both.rs".into())], &BTreeMap::new());
    assert_eq!(files[0].insertions, None);
    assert_eq!(files[0].kind, ChangeKind::Conflicted);
}

#[test]
fn parses_a_patch_with_line_numbers() {
    let patch = b"diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n\
@@ -1,3 +1,3 @@ fn main\n one\n-two\n+TWO\n three\n\\ No newline at end of file\n";
    let DiffBody::Text { hunks } = parse_patch(patch) else { panic!("not text") };
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].header, "@@ -1,3 +1,3 @@ fn main");
    let lines = &hunks[0].lines;
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], DiffLine { kind: LineKind::Context, text: "one".into(), old_line: Some(1), new_line: Some(1) });
    assert_eq!(lines[1], DiffLine { kind: LineKind::Removed, text: "two".into(), old_line: Some(2), new_line: None });
    assert_eq!(lines[2], DiffLine { kind: LineKind::Added, text: "TWO".into(), old_line: None, new_line: Some(2) });
    assert_eq!(lines[3].old_line, Some(3));
    assert_eq!(lines[3].new_line, Some(3));
}

#[test]
fn header_lines_that_look_like_changes_are_skipped() {
    // `--- a/x` and `+++ b/x` come before the first hunk and are not lines.
    let patch = b"--- a/x\n+++ b/x\n@@ -0,0 +1 @@\n+only\n";
    let DiffBody::Text { hunks } = parse_patch(patch) else { panic!("not text") };
    assert_eq!(hunks[0].lines.len(), 1);
    assert_eq!(hunks[0].lines[0].new_line, Some(1));
}

#[test]
fn binary_and_empty_patches() {
    assert_eq!(parse_patch(b"diff --git a/i b/i\nBinary files a/i and b/i differ\n"), DiffBody::Binary);
    assert_eq!(parse_patch(b"diff --git a/s b/s\nold mode 100644\nnew mode 100755\n"), DiffBody::Empty);
    assert_eq!(parse_patch(b""), DiffBody::Empty);
}

#[test]
fn an_untracked_file_is_all_added() {
    let DiffBody::Text { hunks } = added_file_body("a\nb\n") else { panic!("not text") };
    assert_eq!(hunks[0].header, "@@ -0,0 +1,2 @@");
    assert!(hunks[0].lines.iter().all(|l| l.kind == LineKind::Added));
    assert_eq!(hunks[0].lines[1].new_line, Some(2));
    assert_eq!(added_file_body(""), DiffBody::Empty);
}

// ── Against a real repository ─────────────────────────────────────────────────

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn project(dir: &Path) -> Project {
    Project { name: "demo".into(), directory: dir.to_string_lossy().into_owned(), ..Default::default() }
}

/// A repository on `main` with one commit holding `a.txt`.
fn repo() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    fs::write(root.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    (dir, root)
}

fn paths(changes: &SessionChanges) -> Vec<(&str, ChangeKind)> {
    changes.files.iter().map(|f| (f.path.as_str(), f.kind)).collect()
}

#[test]
fn a_worktree_shows_its_branch_commits_and_uncommitted_work() {
    let (_dir, root) = repo();
    let folder = root.join(".automatic/worktrees/fix");
    git(&root, &["worktree", "add", "-q", "-b", "fix", &folder.to_string_lossy()]);
    // Main moves on after the fork: that work is not the session's.
    fs::write(root.join("main-only.txt"), "x\n").unwrap();
    git(&root, &["add", "main-only.txt"]);
    git(&root, &["commit", "-q", "-m", "main moves"]);
    // The session commits one file, edits another, and adds a new one.
    fs::write(folder.join("b.txt"), "b\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "add b"]);
    fs::write(folder.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    fs::write(folder.join("new.txt"), "n1\nn2\n").unwrap();

    let changes = read_changes(&folder, true, None, None, None, &project(&root)).unwrap();
    assert!(changes.available);
    assert_eq!(changes.base_kind, BaseKind::ForkPoint);
    assert_eq!(changes.main_branch.as_deref(), Some("main"));
    assert_eq!(
        paths(&changes),
        vec![("a.txt", ChangeKind::Modified), ("b.txt", ChangeKind::Added), ("new.txt", ChangeKind::Untracked)]
    );
    assert_eq!(changes.files[2].insertions, Some(2));
    let committed: Vec<bool> = changes.files.iter().map(|f| f.committed).collect();
    assert_eq!(committed, vec![false, true, false]);
    assert_eq!((changes.insertions, changes.deletions), (4, 1));

    let diff = read_file_diff(&folder, true, None, None, &project(&root), "a.txt").unwrap();
    let DiffBody::Text { hunks } = diff.body else { panic!("not text") };
    assert!(hunks[0].lines.iter().any(|l| l.kind == LineKind::Added && l.text == "TWO"));
    let untracked = read_file_diff(&folder, true, None, None, &project(&root), "new.txt").unwrap();
    assert!(matches!(untracked.body, DiffBody::Text { .. }));
}

#[test]
fn a_project_session_shows_what_changed_since_it_started() {
    let (_dir, root) = repo();
    let start = git(&root, &["rev-parse", "HEAD"]);
    fs::write(root.join("a.txt"), "changed\n").unwrap();
    git(&root, &["commit", "-q", "-am", "session commit"]);
    fs::write(root.join("c.txt"), "c\n").unwrap();
    git(&root, &["add", "c.txt"]);

    let changes = read_changes(&root, false, None, Some(&start), None, &project(&root)).unwrap();
    assert_eq!(changes.base_kind, BaseKind::SessionStart);
    assert_eq!(changes.base.as_deref(), Some(&start[..SHORT_HASH]));
    assert_eq!(paths(&changes), vec![("a.txt", ChangeKind::Modified), ("c.txt", ChangeKind::Added)]);
}

#[test]
fn without_a_start_commit_only_uncommitted_work_shows() {
    let (_dir, root) = repo();
    fs::write(root.join("a.txt"), "committed\n").unwrap();
    git(&root, &["commit", "-q", "-am", "before the view"]);
    fs::write(root.join("d.txt"), "d\n").unwrap();

    // A record saved before the start commit was kept.
    let legacy = read_changes(&root, false, None, None, None, &project(&root)).unwrap();
    assert_eq!(legacy.base_kind, BaseKind::Head);
    assert_eq!(paths(&legacy), vec![("d.txt", ChangeKind::Untracked)]);

    // A start commit the repository no longer has, or one that is not a hash.
    let gone = read_changes(&root, false, None, Some(&"0".repeat(40)), None, &project(&root)).unwrap();
    assert_eq!(gone.base_kind, BaseKind::Head);
    let junk = read_changes(&root, false, None, Some("--output=/tmp/x"), None, &project(&root)).unwrap();
    assert_eq!(junk.base_kind, BaseKind::Head);
}

#[test]
fn only_listed_files_can_be_diffed() {
    let (_dir, root) = repo();
    fs::write(root.join("a.txt"), "edited\n").unwrap();
    let project = project(&root);
    // `a.txt` is listed; an unchanged file, a path outside and a pattern are not.
    assert!(read_file_diff(&root, false, None, None, &project, "a.txt").is_ok());
    fs::write(root.join(".git/secret"), "s").unwrap();
    for path in ["b.txt", "../etc/passwd", ".git/secret", "*.txt", "/etc/passwd"] {
        let err = read_file_diff(&root, false, None, None, &project, path).unwrap_err();
        assert!(err.contains("not one of the files"), "{path}: {err}");
    }
}

#[test]
fn binary_large_and_linked_untracked_files_are_not_shown() {
    let (_dir, root) = repo();
    fs::write(root.join("bin.dat"), b"a\0b").unwrap();
    fs::write(root.join("big.txt"), "x\n".repeat((MAX_UNTRACKED_BYTES as usize / 2) + 1)).unwrap();
    let project = project(&root);
    let changes = read_changes(&root, false, None, None, None, &project).unwrap();
    assert!(changes.files.iter().all(|f| f.insertions.is_none()));
    assert_eq!(read_file_diff(&root, false, None, None, &project, "bin.dat").unwrap().body, DiffBody::Binary);
    assert_eq!(read_file_diff(&root, false, None, None, &project, "big.txt").unwrap().body, DiffBody::TooLarge);

    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("key"), "secret\n").unwrap();
        std::os::unix::fs::symlink(outside.path().join("key"), root.join("link")).unwrap();
        let body = read_file_diff(&root, false, None, None, &project, "link").unwrap().body;
        assert_eq!(body, DiffBody::Binary);
    }
}

#[test]
fn a_folder_that_is_not_a_repository_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let changes = read_changes(dir.path(), false, None, None, None, &project(dir.path())).unwrap();
    assert!(!changes.available);
    let missing = dir.path().join("gone");
    assert!(!read_changes(&missing, true, None, None, None, &project(dir.path())).unwrap().available);
}

#[test]
fn a_repository_with_no_commits_lists_untracked_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    fs::write(root.join("first.txt"), "1\n").unwrap();
    let changes = read_changes(&root, false, None, None, None, &project(&root)).unwrap();
    assert_eq!(changes.base_kind, BaseKind::NoCommits);
    assert_eq!(paths(&changes), vec![("first.txt", ChangeKind::Untracked)]);
    assert_eq!(head_now(&root), None);
}

#[test]
fn head_now_reads_the_current_commit() {
    let (_dir, root) = repo();
    assert_eq!(head_now(&root), Some(git(&root, &["rev-parse", "HEAD"])));
}

#[test]
fn committed_and_uncommitted_files_are_told_apart() {
    let (_dir, root) = repo();
    // The user's own edits, before the session starts.
    fs::write(root.join("todo.txt"), "mine\n").unwrap();
    fs::write(root.join("edited.txt"), "x\n").unwrap();
    git(&root, &["add", "edited.txt"]);
    git(&root, &["commit", "-q", "-m", "edited"]);
    let start_after = git(&root, &["rev-parse", "HEAD"]);
    fs::write(root.join("edited.txt"), "user\n").unwrap();
    let project = project(&root);
    let install = git_install().unwrap();
    let guarded = GuardedGit::open(install, &root, PURPOSE).unwrap();
    let at_start = crate::agent_sessions::before_session::read_dirty(&guarded, &root, &project).unwrap().unwrap();

    // The session commits one file, and edits one of the user's files.
    fs::write(root.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    git(&root, &["commit", "-q", "-m", "session", "--", "a.txt"]);
    fs::write(root.join("new.txt"), "n\n").unwrap();

    let changes = read_changes(&root, false, None, Some(&start_after), Some(&at_start), &project).unwrap();
    let flags: Vec<(&str, bool, bool)> =
        changes.files.iter().map(|f| (f.path.as_str(), f.committed, f.before_session)).collect();
    assert_eq!(
        flags,
        vec![("a.txt", true, false), ("edited.txt", false, true), ("new.txt", false, false), ("todo.txt", false, true)]
    );
    assert_eq!(changes.head.as_deref(), Some(&git(&root, &["rev-parse", "HEAD"])[..SHORT_HASH]));

    // The session edits a file the user had changed: it is the session's now.
    fs::write(root.join("todo.txt"), "mine\nand the session's\n").unwrap();
    let changes = read_changes(&root, false, None, Some(&start_after), Some(&at_start), &project).unwrap();
    let todo = changes.files.iter().find(|f| f.path == "todo.txt").unwrap();
    assert!(!todo.committed && !todo.before_session);

    // Without the record, nothing is marked as before the session.
    let legacy = read_changes(&root, false, None, Some(&start_after), None, &project).unwrap();
    assert!(legacy.files.iter().all(|f| !f.before_session));
}

#[test]
fn a_session_record_carries_its_start_into_the_list() {
    let (_dir, root) = repo();
    let project = project(&root);
    fs::write(root.join("todo.txt"), "mine\n").unwrap();
    let mut record = crate::agent_sessions::transcript::SessionRecord::new(
        "00000000-0000-4000-8000-000000000000",
        crate::agent_sessions::AgentKind::Claude,
        "demo",
        &root.to_string_lossy(),
        &Default::default(),
        Default::default(),
        "2026-12-14T00:00:00Z",
    );
    record.head_at_start = Some(git(&root, &["rev-parse", "HEAD"]));
    record.dirty_at_start = crate::agent_sessions::before_session::dirty_in(&root, &project).unwrap();
    fs::write(root.join("a.txt"), "session\n").unwrap();
    git(&root, &["commit", "-q", "-am", "session"]);

    let changes = changes_for(&record, &project).unwrap();
    assert_eq!(changes.base_kind, BaseKind::SessionStart);
    let flags: Vec<(&str, bool, bool)> =
        changes.files.iter().map(|f| (f.path.as_str(), f.committed, f.before_session)).collect();
    assert_eq!(flags, vec![("a.txt", true, false), ("todo.txt", false, true)]);
}

#[test]
fn a_worktree_forks_from_the_merge_into_branch_then_the_recorded_start() {
    let (_dir, root) = repo();
    // dev is one commit ahead of main; the session forks from dev.
    git(&root, &["switch", "-q", "-c", "dev"]);
    fs::write(root.join("dev.txt"), "d\n").unwrap();
    git(&root, &["add", "dev.txt"]);
    git(&root, &["commit", "-q", "-m", "dev work"]);
    let dev = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["switch", "-q", "main"]);
    let folder = root.join(".automatic/worktrees/fix");
    git(&root, &["worktree", "add", "-q", "-b", "fix", &folder.to_string_lossy(), "dev"]);
    fs::write(folder.join("b.txt"), "b\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "add b"]);
    let short = |hash: &str| hash.chars().take(SHORT_HASH).collect::<String>();

    // The setting names dev: dev.txt is not the session's work.
    let mut p = project(&root);
    p.merge_branch = Some("dev".into());
    let changes = read_changes(&folder, true, None, None, None, &p).unwrap();
    assert_eq!((changes.base_kind, changes.main_branch.as_deref()), (BaseKind::ForkPoint, Some("dev")));
    assert_eq!(changes.base, Some(short(&dev)));
    assert_eq!(paths(&changes), vec![("b.txt", ChangeKind::Added)]);

    // No setting: the start branch the record holds.
    let changes = read_changes(&folder, true, Some("dev"), None, None, &project(&root)).unwrap();
    assert_eq!(changes.main_branch.as_deref(), Some("dev"));
    assert_eq!(paths(&changes), vec![("b.txt", ChangeKind::Added)]);

    // A configured branch that is missing gives no fork point, and the
    // next base is used.
    p.merge_branch = Some("gone".into());
    let changes = read_changes(&folder, true, None, None, None, &p).unwrap();
    assert_eq!((changes.base_kind, changes.main_branch), (BaseKind::Head, None));
}

#[test]
fn a_session_record_carries_its_start_branch_into_the_fork_point() {
    let (_dir, root) = repo();
    git(&root, &["switch", "-q", "-c", "dev"]);
    fs::write(root.join("dev.txt"), "d\n").unwrap();
    git(&root, &["add", "dev.txt"]);
    git(&root, &["commit", "-q", "-m", "dev work"]);
    git(&root, &["switch", "-q", "main"]);
    let folder = root.join(".automatic/worktrees/fix");
    git(&root, &["worktree", "add", "-q", "-b", "fix", &folder.to_string_lossy(), "dev"]);
    // The repository config names main, as an agent could have set it.
    git(&root, &["config", "--local", "branch.fix.automaticBase", "main"]);
    let mut record = crate::agent_sessions::transcript::SessionRecord::new(
        "00000000-0000-4000-8000-000000000000",
        crate::agent_sessions::AgentKind::Claude,
        "demo",
        &folder.to_string_lossy(),
        &Default::default(),
        Default::default(),
        "2026-12-21T00:00:00Z",
    );
    record.worktree_branch = Some("fix".into());
    record.worktree_start_branch = Some("dev".into());

    let changes = changes_for(&record, &project(&root)).unwrap();

    assert_eq!((changes.base_kind, changes.main_branch.as_deref()), (BaseKind::ForkPoint, Some("dev")));
    assert!(paths(&changes).is_empty(), "dev.txt is not the session's work: {:?}", paths(&changes));
}
