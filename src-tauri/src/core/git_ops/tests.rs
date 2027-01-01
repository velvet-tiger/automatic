//! The Git area's reads against real temporary repositories. Each test
//! returns early when git is not installed.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::diff::{DiffBody, DiffSource};
use super::log::LogScope;
use super::status::{EntryKind, Operation};
use super::GitRepo;
use crate::core::git_guard::git_available;

/// Run git in `dir` with a fixed identity and no signing, and return its
/// trimmed output. Panics when git fails.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(["-c", "init.defaultBranch=main"])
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

fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", &format!("change {file}")]);
    git(dir, &["rev-parse", "HEAD"])
}

/// A repository on `main` with one commit of `a.txt`. Returns the temp dir
/// and the repository's canonical path.
fn repo() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap().join("app");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    commit(&root, "a.txt", "one\ntwo\n");
    (tmp, root)
}

fn open(dir: &Path) -> GitRepo {
    GitRepo::open(dir).unwrap().expect("a repository")
}

#[test]
fn a_folder_outside_a_repository_opens_as_none() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let inside = Command::new("git")
        .arg("-C")
        .arg(tmp.path())
        .args(["rev-parse", "--git-dir"])
        .output()
        .unwrap();
    if inside.status.success() {
        return;
    }
    assert!(GitRepo::open(tmp.path()).unwrap().is_none());
    assert!(GitRepo::open(&tmp.path().join("missing")).is_err());
}

#[test]
fn status_lists_staged_unstaged_and_untracked_files() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("a.txt"), "one\nTWO\n").unwrap();
    std::fs::write(root.join("b.txt"), "new\n").unwrap();
    git(&root, &["add", "b.txt"]);
    std::fs::create_dir(root.join("dir")).unwrap();
    std::fs::write(root.join("dir/c.txt"), "c\n").unwrap();

    let status = open(&root).status().unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.root, root.to_string_lossy());
    assert!(status.head.is_some());
    assert_eq!(status.upstream, None);
    assert_eq!(status.operation, None);
    assert_eq!(status.last_fetch_secs, None);
    assert_eq!(
        status
            .staged
            .iter()
            .map(|e| (e.path.as_str(), e.kind))
            .collect::<Vec<_>>(),
        [("b.txt", EntryKind::Added)]
    );
    assert_eq!(
        status
            .unstaged
            .iter()
            .map(|e| (e.path.as_str(), e.kind))
            .collect::<Vec<_>>(),
        [("a.txt", EntryKind::Modified)]
    );
    assert_eq!(
        status
            .untracked
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        ["dir/c.txt"]
    );
}

#[test]
fn status_from_a_subfolder_covers_the_whole_repository() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/s.txt"), "s\n").unwrap();
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    let repo = open(&root.join("sub"));
    let status = repo.status().unwrap();
    assert_eq!(status.root, root.to_string_lossy());
    assert_eq!(status.unstaged[0].path, "a.txt");
    // Paths are from the top, so a diff from the subfolder still finds them.
    let diff = repo.file_diff("a.txt", &DiffSource::Unstaged).unwrap();
    assert!(
        matches!(diff.body, DiffBody::Text { .. }),
        "{:?}",
        diff.body
    );
    let untracked = repo.file_diff("sub/s.txt", &DiffSource::Untracked).unwrap();
    assert!(matches!(untracked.body, DiffBody::Text { .. }));
}

#[test]
fn a_merge_conflict_shows_the_operation_and_the_conflicted_file() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["checkout", "-q", "-b", "other"]);
    commit(&root, "a.txt", "other\n");
    git(&root, &["checkout", "-q", "main"]);
    commit(&root, "a.txt", "main\n");
    let merge = Command::new("git")
        .args([
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@e",
            "merge",
            "other",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!merge.status.success(), "the merge should conflict");

    let repo = open(&root);
    let status = repo.status().unwrap();
    assert_eq!(status.operation, Some(Operation::Merge));
    assert_eq!(
        status
            .conflicted
            .iter()
            .map(|e| e.path.as_str())
            .collect::<Vec<_>>(),
        ["a.txt"]
    );
    let DiffBody::Text { hunks } = repo.file_diff("a.txt", &DiffSource::Unstaged).unwrap().body
    else {
        panic!("not text")
    };
    assert!(
        hunks
            .iter()
            .flat_map(|h| &h.lines)
            .any(|l| l.text.starts_with("<<<<<<<")),
        "the conflict markers show"
    );
}

#[test]
fn fetch_time_comes_from_fetch_head() {
    if !git_available() {
        return;
    }
    let (_tmp, source) = repo();
    let clone = source.parent().unwrap().join("clone");
    git(
        source.parent().unwrap(),
        &[
            "clone",
            "-q",
            source.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    git(&clone, &["fetch", "-q"]);
    let status = open(&clone).status().unwrap();
    assert!(status.last_fetch_secs.is_some());
    assert_eq!(status.upstream.as_deref(), Some("origin/main"));
    assert_eq!((status.ahead, status.behind), (Some(0), Some(0)));
}

#[test]
fn diffs_for_each_source() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let first = git(&root, &["rev-parse", "HEAD"]);
    let second = commit(&root, "a.txt", "one\nthree\n");
    std::fs::write(root.join("a.txt"), "one\nfour\n").unwrap();
    std::fs::write(root.join("bin.dat"), [0u8, 1, 2]).unwrap();
    std::fs::write(root.join("staged.txt"), "s\n").unwrap();
    git(&root, &["add", "staged.txt"]);
    std::fs::write(root.join(".gitignore"), "secret.env\n").unwrap();
    std::fs::write(root.join("secret.env"), "TOKEN=x\n").unwrap();
    let repo = open(&root);

    let text_lines = |body: DiffBody| match body {
        DiffBody::Text { hunks } => hunks
            .into_iter()
            .flat_map(|h| h.lines)
            .map(|l| l.text)
            .collect::<Vec<_>>(),
        other => panic!("not text: {other:?}"),
    };
    assert!(
        text_lines(repo.file_diff("a.txt", &DiffSource::Unstaged).unwrap().body)
            .contains(&"four".to_string())
    );
    assert_eq!(
        text_lines(
            repo.file_diff("staged.txt", &DiffSource::Staged)
                .unwrap()
                .body
        ),
        ["s"]
    );
    assert_eq!(
        repo.file_diff("a.txt", &DiffSource::Staged).unwrap().body,
        DiffBody::Empty
    );
    assert_eq!(
        repo.file_diff("bin.dat", &DiffSource::Untracked)
            .unwrap()
            .body,
        DiffBody::Binary
    );
    assert!(text_lines(
        repo.file_diff("a.txt", &DiffSource::Commit(second.clone()))
            .unwrap()
            .body
    )
    .contains(&"three".to_string()));
    // A root commit is compared with nothing.
    assert_eq!(
        text_lines(
            repo.file_diff("a.txt", &DiffSource::Commit(first[..8].to_string()))
                .unwrap()
                .body
        ),
        ["one", "two"]
    );

    // Only files git lists as untracked can be read that way.
    assert!(
        repo.file_diff("secret.env", &DiffSource::Untracked)
            .is_err(),
        "an ignored file"
    );
    assert!(
        repo.file_diff("a.txt", &DiffSource::Untracked).is_err(),
        "a tracked file"
    );
    assert!(repo
        .file_diff("../outside", &DiffSource::Untracked)
        .is_err());
    assert!(repo
        .file_diff("/etc/passwd", &DiffSource::Unstaged)
        .is_err());
}

#[test]
fn a_path_that_looks_like_a_pattern_is_read_literally() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    let repo = open(&root);
    // `*` would match a.txt as a pattern.
    assert_eq!(
        repo.file_diff("*", &DiffSource::Unstaged).unwrap().body,
        DiffBody::Empty
    );
}

#[test]
fn branches_show_upstream_merged_and_worktrees() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["branch", "merged-one"]);
    git(&root, &["checkout", "-q", "-b", "ahead"]);
    commit(&root, "b.txt", "b\n");
    git(&root, &["checkout", "-q", "main"]);
    let session = root.join(".automatic/worktrees/session-1");
    std::fs::create_dir_all(session.parent().unwrap()).unwrap();
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "session/1",
            session.to_str().unwrap(),
        ],
    );

    let branches = open(&root).branches().unwrap();
    assert_eq!(branches.current.as_deref(), Some("main"));
    assert_eq!(branches.main_branch.as_deref(), Some("main"));
    let find = |name: &str| {
        branches
            .local
            .iter()
            .find(|b| b.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    assert!(find("main").current);
    assert!(find("merged-one").merged);
    assert!(!find("ahead").merged);
    let in_session = find("session/1");
    assert!(in_session.session_worktree, "{in_session:?}");
    assert!(
        find("main").worktree.is_none(),
        "this folder's branch is current, not elsewhere"
    );
    assert!(branches.remote.is_empty());
}

#[test]
fn remotes_name_their_github_repository() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(
        &root,
        &[
            "remote",
            "add",
            "origin",
            "git@github.com:velvet-tiger/automatic.git",
        ],
    );
    git(&root, &["remote", "add", "up", "https://example.com/x.git"]);
    git(
        &root,
        &["config", "remote.up.pushurl", "ssh://example.com/x.git"],
    );
    let remotes = open(&root).remotes().unwrap();
    assert_eq!(remotes.len(), 2);
    assert_eq!(
        remotes[0].github.as_ref().map(|g| g.name.as_str()),
        Some("automatic")
    );
    assert_eq!(
        remotes[1].push_url.as_deref(),
        Some("ssh://example.com/x.git")
    );
}

#[test]
fn history_pages_scopes_and_find() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["checkout", "-q", "-b", "feature"]);
    let feature = commit(&root, "f.txt", "f\n");
    git(&root, &["checkout", "-q", "main"]);
    commit(&root, "m.txt", "m\n");
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "Merge feature", "feature"],
    );
    git(&root, &["tag", "-a", "v1", "-m", "Release one"]);
    let repo = open(&root);

    let all = repo.log(&LogScope::All, None, 0, 100, None).unwrap();
    assert_eq!(all.commits.len(), 4);
    assert!(!all.has_more);
    assert_eq!(all.commits[0].subject, "Merge feature");
    assert_eq!(all.commits[0].parents.len(), 2);
    let labels: Vec<_> = all.commits[0]
        .refs
        .iter()
        .map(|r| (r.name.as_str(), r.head))
        .collect();
    assert!(labels.contains(&("main", true)), "{labels:?}");
    assert!(labels.contains(&("v1", false)), "{labels:?}");

    let first = repo.log(&LogScope::All, None, 0, 2, None).unwrap();
    assert_eq!(first.commits.len(), 2);
    assert!(first.has_more);
    let rest = repo.log(&LogScope::All, None, 2, 2, None).unwrap();
    assert_eq!(rest.commits.len(), 2);
    assert!(!rest.has_more);
    let hashes: Vec<_> = first
        .commits
        .iter()
        .chain(&rest.commits)
        .map(|c| c.hash.clone())
        .collect();
    assert_eq!(
        hashes,
        all.commits
            .iter()
            .map(|c| c.hash.clone())
            .collect::<Vec<_>>(),
        "pages join in order"
    );

    let branch = repo
        .log(&LogScope::Branch("refs/heads/feature".into()), None, 0, 100, None)
        .unwrap();
    assert_eq!(branch.commits.len(), 4, "the branch plus main");
    git(&root, &["tag", "-a", "on-feature", "-m", "Feature", "feature"]);
    let tag = repo
        .log(&LogScope::Tag("refs/tags/on-feature".into()), None, 0, 100, None)
        .unwrap();
    assert_eq!(tag.commits.len(), 2, "the tag's commits without main's");
    assert_eq!(tag.commits[0].hash, feature);
    let found = repo.log(&LogScope::All, Some("change f"), 0, 100, None).unwrap();
    assert_eq!(
        found
            .commits
            .iter()
            .map(|c| c.hash.as_str())
            .collect::<Vec<_>>(),
        [feature.as_str()]
    );
    let by_path = repo.log(&LogScope::All, Some("m.txt"), 0, 100, None).unwrap();
    assert_eq!(by_path.commits.len(), 1);
    assert!(repo
        .log(&LogScope::All, Some(&"x".repeat(500)), 0, 10, None)
        .is_err());
}

#[test]
fn a_repository_with_no_commits_has_no_history() {
    if !git_available() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "-q", "-b", "main"]);
    let repo = open(tmp.path());
    assert!(repo
        .log(&LogScope::All, None, 0, 10, None)
        .unwrap()
        .commits
        .is_empty());
    let status = repo.status().unwrap();
    assert_eq!(status.head, None);
    assert!(repo.branches().unwrap().local.is_empty());
    assert!(repo.stashes().unwrap().is_empty());
    assert!(repo.tags().unwrap().is_empty());
}

#[test]
fn commit_detail_names_parents_message_and_files() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    std::fs::remove_file(root.join("a.txt")).unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "Swap files\n\nWith a body."]);
    let hash = git(&root, &["rev-parse", "HEAD"]);
    let repo = open(&root);
    let detail = repo.commit_detail(&hash[..10]).unwrap();
    assert_eq!(detail.hash, hash);
    assert_eq!(detail.parents.len(), 1);
    assert_eq!(detail.message, "Swap files\n\nWith a body.");
    assert_eq!(detail.author, "Test");
    let files: Vec<_> = detail
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.kind))
        .collect();
    assert_eq!(
        files,
        [("a.txt", EntryKind::Deleted), ("b.txt", EntryKind::Added)]
    );
    let root_commit = repo.commit_detail(&detail.parents[0]).unwrap();
    assert_eq!(root_commit.files.len(), 1, "a root commit lists its files");
    assert!(repo.commit_detail("--all").is_err());
    assert!(repo.commit_detail("abcdef12").is_err(), "no such commit");
}

#[test]
fn stashes_are_named_by_hash_with_their_file_count() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    std::fs::write(root.join("new.txt"), "n\n").unwrap();
    git(
        &root,
        &["stash", "push", "-q", "-u", "-m", "WIP before rebase"],
    );
    std::fs::write(root.join("a.txt"), "again\n").unwrap();
    git(&root, &["stash", "push", "-q"]);
    let stashes = open(&root).stashes().unwrap();
    assert_eq!(stashes.len(), 2);
    assert!(
        stashes[0].message.starts_with("WIP on main:"),
        "{:?}",
        stashes[0]
    );
    assert_eq!(stashes[0].files, 1);
    assert_eq!(stashes[1].message, "WIP before rebase");
    assert_eq!(stashes[1].branch.as_deref(), Some("main"));
    assert_eq!(stashes[1].files, 2, "the untracked file counts");
    assert_eq!(stashes[1].hash, git(&root, &["rev-parse", "stash@{1}"]));
}

#[test]
fn tags_say_whether_they_are_annotated() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    let head = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["tag", "light"]);
    git(&root, &["tag", "-a", "v1", "-m", "Release one"]);
    let tags = open(&root).tags().unwrap();
    let find = |name: &str| tags.iter().find(|t| t.name == name).unwrap();
    assert!(find("v1").annotated);
    assert_eq!(find("v1").target, head);
    assert_eq!(find("v1").subject, "Release one");
    assert!(!find("light").annotated);
    assert_eq!(find("light").target, head);
}

#[test]
fn reads_never_run_the_repository_fsmonitor() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    let marker = tmp.path().join("ran");
    let script = tmp.path().join("payload.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(
        &root,
        &["config", "core.fsmonitor", script.to_str().unwrap()],
    );
    git(
        &root,
        &["config", "diff.external", script.to_str().unwrap()],
    );
    std::fs::write(root.join("a.txt"), "changed\n").unwrap();
    let repo = open(&root);
    repo.status().unwrap();
    repo.file_diff("a.txt", &DiffSource::Unstaged).unwrap();
    repo.log(&LogScope::All, None, 0, 10, None).unwrap();
    assert!(
        !marker.exists(),
        "a program from the repository's config ran"
    );
}

#[test]
fn the_work_tree_must_be_where_git_found_the_repository() {
    use super::work_tree_holds;
    let has = |p: &Path| p == Path::new("/home/me/app");
    assert!(work_tree_holds(
        Path::new("/home/me/app"),
        Path::new("/home/me/app"),
        has
    ));
    assert!(work_tree_holds(
        Path::new("/home/me/app"),
        Path::new("/home/me/app/sub"),
        has
    ));
    assert!(
        !work_tree_holds(Path::new("/home"), Path::new("/home/me/app"), has),
        "a folder further up"
    );
    assert!(
        !work_tree_holds(Path::new("/home/me/other"), Path::new("/home/me/app"), has),
        "a sibling"
    );
}

#[test]
fn a_core_worktree_outside_the_project_is_refused() {
    if !git_available() {
        return;
    }
    let (tmp, root) = repo();
    let outside = tmp.path().canonicalize().unwrap().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "s\n").unwrap();
    // A relative value is from the .git folder, so ../.. is the folder above the project.
    for target in [outside.to_str().unwrap().to_string(), "../..".to_string()] {
        git(&root, &["config", "core.worktree", &target]);
        let err = GitRepo::open(&root)
            .err()
            .unwrap_or_else(|| panic!("core.worktree={target} was not refused"));
        assert!(err.contains("outside the project folder"), "{err}");
    }
    git(&root, &["config", "--unset", "core.worktree"]);
    assert!(GitRepo::open(&root).unwrap().is_some());
}

#[test]
fn huge_output_is_cut_off_rather_than_read_whole() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    // A few lines, each very long: under the line limit, over the byte cap.
    let long = "x".repeat(super::diff::MAX_PATCH_BYTES);
    std::fs::write(root.join("a.txt"), format!("{long}\n{long}\n")).unwrap();
    let repo_handle = open(&root);
    assert_eq!(
        repo_handle
            .file_diff("a.txt", &DiffSource::Unstaged)
            .unwrap()
            .body,
        DiffBody::TooLarge
    );

    let message = format!(
        "Subject line\n\n{}",
        "y".repeat(super::log::MAX_MESSAGE_BYTES)
    );
    std::fs::write(root.join("m.txt"), "m\n").unwrap();
    git(&root, &["add", "m.txt"]);
    std::fs::write(root.join("msg.txt"), &message).unwrap();
    git(&root, &["commit", "-q", "-F", "msg.txt"]);
    let hash = git(&root, &["rev-parse", "HEAD"]);
    let detail = repo_handle.commit_detail(&hash).unwrap();
    assert!(
        detail.message.starts_with("Subject line\n\n(The rest"),
        "{}",
        &detail.message[..60]
    );
}

#[test]
fn a_branch_scope_shows_the_merge_into_branch_in_place_of_main() {
    if !git_available() {
        return;
    }
    let (_tmp, root) = repo();
    git(&root, &["checkout", "-q", "-b", "dev"]);
    let dev = commit(&root, "d.txt", "d\n");
    git(&root, &["checkout", "-q", "main"]);
    let main = commit(&root, "m.txt", "m\n");
    git(&root, &["checkout", "-q", "-b", "feature"]);
    let repo = open(&root);
    let hashes = |setting: Option<&str>| -> Vec<String> {
        repo.log(&LogScope::Branch("refs/heads/feature".into()), None, 0, 100, setting)
            .unwrap()
            .commits
            .into_iter()
            .map(|c| c.hash)
            .collect()
    };
    let with_dev = hashes(Some("dev"));
    assert!(with_dev.contains(&dev), "{with_dev:?}");
    let detected = hashes(None);
    assert!(!detected.contains(&dev) && detected.contains(&main), "{detected:?}");
}
