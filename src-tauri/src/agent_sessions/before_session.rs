//! Files that were already uncommitted when a session started.
//!
//! When a session starts, Automatic records each uncommitted file in the
//! session folder with a fingerprint of its content
//! ([`SessionRecord::dirty_at_start`]). Later, a file counts as "before
//! session" only while it is still in that record and its fingerprint has
//! not changed. If the session edits it again, it is the session's work.
//!
//! The Next Step bar leaves these files out of its count, so it does not
//! offer to commit the user's own edits. The Changes view tags them.
//!
//! Read-only. Git runs through [`guarded_git`](super::guarded_git).
//! Comparing fingerprints is pure and tested without git.
//!
//! [`SessionRecord::dirty_at_start`]: crate::agent_sessions::transcript::SessionRecord::dirty_at_start

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path};

use crate::agent_sessions::guarded_git::GuardedGit;
use crate::agent_sessions::next_step::agent_config_paths;
use crate::core::git_guard::git_install;
use crate::core::Project;

/// Ends the "Update git to ..." sentence when git is too old.
const PURPOSE: &str = "record which files were uncommitted when a session started";
/// Uncommitted files above which no record is kept. The session then counts
/// every uncommitted file, as sessions saved before the record existed do.
pub const MAX_DIRTY_FILES: usize = 500;
/// The fingerprint of a file that is deleted in the working tree.
const DELETED: &str = "deleted";
/// The start of a symbolic link's fingerprint. Its target follows.
const LINK: &str = "link:";

/// Path, relative to the session folder, to the fingerprint of its content.
pub type FileFingerprints = BTreeMap<String, String>;

/// The uncommitted files in `folder` now, with their fingerprints, for a
/// new session's record. The files are the ones the Next Step bar counts.
/// `None` when git is missing, the folder is not a repository, there are
/// more than [`MAX_DIRTY_FILES`], or a read fails. The session can still
/// start, and then counts every uncommitted file as its own.
pub fn dirty_now(folder: &Path, project_ident: &str) -> Option<FileFingerprints> {
    let read = || -> Result<Option<FileFingerprints>, String> {
        let ident = crate::core::canonical_project_ident(project_ident)?;
        let project = crate::agent_sessions::rail::read_project(&ident)?;
        dirty_in(folder, &project)
    };
    match read() {
        Ok(found) => found,
        Err(e) => {
            eprintln!(
                "[automatic] could not record the uncommitted files in {} for a new session: {}",
                folder.display(),
                e
            );
            None
        }
    }
}

/// [`dirty_now`] for a project already read. `Ok(None)` when git is
/// missing, the folder is not a repository, or there are more than
/// [`MAX_DIRTY_FILES`].
pub(crate) fn dirty_in(folder: &Path, project: &Project) -> Result<Option<FileFingerprints>, String> {
    let Some(install) = git_install() else {
        return Ok(None);
    };
    if !folder.is_dir() {
        return Ok(None);
    }
    let git = GuardedGit::open(install, folder, PURPOSE)?;
    if !git.is_work_tree()? {
        return Ok(None);
    }
    read_dirty(&git, folder, project)
}

/// The uncommitted files in `folder` with their fingerprints. `None` over
/// [`MAX_DIRTY_FILES`].
pub(crate) fn read_dirty(git: &GuardedGit, folder: &Path, project: &Project) -> Result<Option<FileFingerprints>, String> {
    let paths = git.uncommitted_paths(&agent_config_paths(folder, project))?;
    if paths.len() > MAX_DIRTY_FILES {
        return Ok(None);
    }
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    fingerprints(git, folder, &refs).map(Some)
}

/// What sits at a path inside the session folder, without following links.
enum Entry {
    File,
    Link,
    Missing,
    /// A directory, such as an untracked nested repository, or anything
    /// else that is not a file or a link. Also a path under a folder that
    /// is a link: it is outside the session folder, so it is never read.
    Unrecorded,
}

/// What is at `relative` inside `folder`. Each folder on the way must be a
/// real folder, so a link in the middle cannot lead outside `folder`.
fn entry_at(folder: &Path, relative: &Path) -> Result<Entry, String> {
    let mut current = folder.to_path_buf();
    let components: Vec<Component> = relative.components().collect();
    let Some((_, parents)) = components.split_last() else {
        return Ok(Entry::Unrecorded);
    };
    for part in parents {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_dir() => {}
            Ok(_) => return Ok(Entry::Unrecorded),
            // The folder is gone, so the file in it is deleted.
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Entry::Missing),
            Err(e) => return Err(format!("Could not read {}: {}", current.display(), e)),
        }
    }
    let full = folder.join(relative);
    match fs::symlink_metadata(&full) {
        Ok(meta) if meta.file_type().is_file() => Ok(Entry::File),
        Ok(meta) if meta.file_type().is_symlink() => Ok(Entry::Link),
        Ok(_) => Ok(Entry::Unrecorded),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Entry::Missing),
        Err(e) => Err(format!("Could not read {}: {}", full.display(), e)),
    }
}

/// The fingerprint of each of `paths`, relative to `folder`. A regular file
/// gets its git blob hash. A deleted file and a link get a marker, so they
/// compare without being read. Anything else gets no fingerprint, so it
/// never counts as unchanged: a directory's content is not hashed, and a
/// path under a linked folder is outside the session folder.
pub(crate) fn fingerprints(git: &GuardedGit, folder: &Path, paths: &[&str]) -> Result<FileFingerprints, String> {
    let mut found = FileFingerprints::new();
    let mut files: Vec<&str> = Vec::new();
    for path in paths {
        let relative = Path::new(path);
        if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err(format!("'{}' is not a path inside the session folder", path));
        }
        match entry_at(folder, relative)? {
            Entry::File => files.push(path),
            Entry::Link => {
                let full = folder.join(relative);
                let target = fs::read_link(&full).map_err(|e| format!("Could not read {}: {}", full.display(), e))?;
                found.insert(path.to_string(), format!("{LINK}{}", target.to_string_lossy()));
            }
            Entry::Missing => {
                found.insert(path.to_string(), DELETED.to_string());
            }
            Entry::Unrecorded => {}
        }
    }
    for (path, hash) in files.iter().zip(git.hash_files(&files)?) {
        found.insert(path.to_string(), hash);
    }
    Ok(found)
}

/// The paths in `at_start` whose fingerprint in `now` is the same. A path
/// missing from `now` is not unchanged.
pub fn unchanged_since_start(at_start: &FileFingerprints, now: &FileFingerprints) -> BTreeSet<String> {
    at_start
        .iter()
        .filter(|(path, fingerprint)| now.get(*path) == Some(*fingerprint))
        .map(|(path, _)| path.clone())
        .collect()
}

/// `uncommitted`, split into the session's files and the files that were
/// already uncommitted before the session and have not changed since. Both
/// keep `uncommitted`'s order.
pub fn split_before_session(uncommitted: Vec<String>, before: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    uncommitted.into_iter().partition(|path| !before.contains(path))
}

/// The paths among `candidates` that were already uncommitted when the
/// session started and have not changed since. Only paths `at_start` holds
/// are read. Empty when there is no record.
pub(crate) fn before_session_paths(
    git: &GuardedGit,
    folder: &Path,
    at_start: Option<&FileFingerprints>,
    candidates: &[String],
) -> Result<BTreeSet<String>, String> {
    let Some(at_start) = at_start else {
        return Ok(BTreeSet::new());
    };
    let recorded: Vec<&str> = candidates
        .iter()
        .filter(|path| at_start.contains_key(path.as_str()))
        .map(String::as_str)
        .collect();
    if recorded.is_empty() {
        return Ok(BTreeSet::new());
    }
    Ok(unchanged_since_start(at_start, &fingerprints(git, folder, &recorded)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    fn prints(entries: &[(&str, &str)]) -> FileFingerprints {
        entries.iter().map(|(p, h)| (p.to_string(), h.to_string())).collect()
    }

    #[test]
    fn only_a_recorded_file_with_the_same_fingerprint_is_unchanged() {
        let at_start = prints(&[("a", "1"), ("b", "2"), ("gone", DELETED), ("committed", "4")]);
        let now = prints(&[("a", "1"), ("b", "changed"), ("gone", DELETED), ("new", "5")]);
        let unchanged: Vec<String> = unchanged_since_start(&at_start, &now).into_iter().collect();
        assert_eq!(unchanged, vec!["a", "gone"]);
    }

    #[test]
    fn splitting_keeps_order_and_puts_unknown_paths_with_the_session() {
        let before: BTreeSet<String> = ["b".to_string()].into();
        let (session, earlier) = split_before_session(vec!["a".into(), "b".into(), "c".into()], &before);
        assert_eq!(session, vec!["a", "c"]);
        assert_eq!(earlier, vec!["b"]);
    }

    // ── Against a real repository ──

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    }

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/a.txt"), "a\n").unwrap();
        fs::write(root.join("gone.txt"), "g\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "first"]);
        (dir, root)
    }

    fn project(dir: &Path) -> Project {
        Project { name: "demo".into(), directory: dir.to_string_lossy().into_owned(), ..Default::default() }
    }

    #[test]
    fn records_tracked_untracked_and_deleted_files() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        fs::write(root.join("src/a.txt"), "edited\n").unwrap();
        fs::write(root.join("new.txt"), "n\n").unwrap();
        fs::remove_file(root.join("gone.txt")).unwrap();
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &root, PURPOSE).unwrap();
        let found = read_dirty(&git, &root, &project(&root)).unwrap().unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), vec!["gone.txt", "new.txt", "src/a.txt"]);
        assert_eq!(found["gone.txt"], DELETED);
        assert_eq!(found["src/a.txt"].len(), 40);
    }

    #[test]
    fn paths_are_relative_to_a_folder_inside_the_repository() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        fs::write(root.join("src/a.txt"), "edited\n").unwrap();
        fs::write(root.join("outside.txt"), "o\n").unwrap();
        let folder = root.join("src");
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &folder, PURPOSE).unwrap();
        let found = read_dirty(&git, &folder, &project(&folder)).unwrap().unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), vec!["a.txt"]);
    }

    #[test]
    fn a_file_edited_again_is_no_longer_before_the_session() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        fs::write(root.join("src/a.txt"), "user edit\n").unwrap();
        fs::write(root.join("notes.txt"), "user notes\n").unwrap();
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &root, PURPOSE).unwrap();
        let at_start = read_dirty(&git, &root, &project(&root)).unwrap().unwrap();

        let candidates = vec!["notes.txt".to_string(), "src/a.txt".to_string()];
        let before = before_session_paths(&git, &root, Some(&at_start), &candidates).unwrap();
        assert_eq!(before.iter().collect::<Vec<_>>(), vec!["notes.txt", "src/a.txt"]);

        // The session edits one of them: it is the session's work now.
        fs::write(root.join("src/a.txt"), "session edit\n").unwrap();
        let before = before_session_paths(&git, &root, Some(&at_start), &candidates).unwrap();
        assert_eq!(before.iter().collect::<Vec<_>>(), vec!["notes.txt"]);
        // No record: nothing is before the session.
        assert!(before_session_paths(&git, &root, None, &candidates).unwrap().is_empty());
    }

    #[test]
    fn a_nested_repository_is_never_before_the_session() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        let nested = root.join("vendor");
        fs::create_dir_all(&nested).unwrap();
        git(&nested, &["init", "-q", "-b", "main"]);
        fs::write(nested.join("lib.txt"), "v1\n").unwrap();
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &root, PURPOSE).unwrap();
        let candidates = git.uncommitted_paths(&[]).unwrap();
        assert_eq!(candidates, vec!["vendor/"]);
        let at_start = read_dirty(&git, &root, &project(&root)).unwrap().unwrap();
        assert!(at_start.is_empty());
        // Its content is not hashed, so it always counts as the session's.
        fs::write(nested.join("lib.txt"), "v2\n").unwrap();
        assert!(before_session_paths(&git, &root, Some(&at_start), &candidates).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_path_under_a_linked_folder_is_not_read() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("a.txt"), "secret\n").unwrap();
        // `src/a.txt` is in the index; `src` now links outside the folder.
        fs::remove_dir_all(root.join("src")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("src")).unwrap();
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &root, PURPOSE).unwrap();
        let found = fingerprints(&git, &root, &["src/a.txt"]).unwrap();
        assert!(found.is_empty());
        // A file in a folder that is gone is deleted.
        let found = fingerprints(&git, &root, &["gone/b.txt"]).unwrap();
        assert_eq!(found["gone/b.txt"], DELETED);
    }

    #[test]
    fn a_rename_staged_before_the_session_names_both_paths() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        git(&root, &["mv", "gone.txt", "kept.txt"]);
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &root, PURPOSE).unwrap();
        let found = read_dirty(&git, &root, &project(&root)).unwrap().unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), vec!["gone.txt", "kept.txt"]);
        assert_eq!(found["gone.txt"], DELETED);
    }

    #[test]
    fn no_record_outside_a_repository() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(dirty_in(dir.path(), &project(dir.path())).unwrap(), None);
        assert_eq!(dirty_in(&dir.path().join("gone"), &project(dir.path())).unwrap(), None);
    }

    #[test]
    fn too_many_files_keep_no_record() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_dir, root) = repo();
        for i in 0..=MAX_DIRTY_FILES {
            fs::write(root.join(format!("f{i}.txt")), "x").unwrap();
        }
        let install = git_install().unwrap();
        let git = GuardedGit::open(install, &root, PURPOSE).unwrap();
        assert_eq!(read_dirty(&git, &root, &project(&root)).unwrap(), None);
    }
}
