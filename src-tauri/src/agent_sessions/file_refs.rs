//! File chips in a session's chat: find the file a reply names.
//!
//! A reply names files as the agent wrote them, relative to the session's
//! folder or absolute. The chat can show a named file in the file manager or
//! open it in an editor. Both act only on files inside the session's folder,
//! so a reply cannot point the app at anything else on disk.
//!
//! The folder comes from the session's saved record, never from the page.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::agent_sessions::transcript::TranscriptStore;

/// A file a reply named, found inside its session's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFile {
    /// The session's folder, canonicalised.
    pub folder: PathBuf,
    /// The file, canonicalised. Always inside `folder`.
    pub file: PathBuf,
}

/// The refusal for a path that leads outside the session's folder.
fn outside(written: &str) -> String {
    format!("{} is outside the session's folder, so Automatic will not open it.", written)
}

/// Refuse a path that leads outside the folder by its text alone, before any
/// file system call. Touching such a path could mount a network share
/// (`/net/<host>` on macOS) or send credentials to a host (`\\host\share` on
/// Windows). Refuses any `..`, a root or drive on a relative path, and an
/// absolute path that does not start with the folder as given or as
/// canonicalised.
fn check_lexically(folder: &Path, root: &Path, named: &Path, written: &str) -> Result<(), String> {
    if named.components().any(|c| c == Component::ParentDir) {
        return Err(outside(written));
    }
    if named.is_absolute() {
        if named.starts_with(folder) || named.starts_with(root) {
            return Ok(());
        }
        return Err(outside(written));
    }
    if named.components().any(|c| matches!(c, Component::Prefix(_) | Component::RootDir)) {
        return Err(outside(written));
    }
    Ok(())
}

/// The file `written` names, as an absolute path inside `folder`.
///
/// The path is first checked by its text (see [`check_lexically`]). Then a
/// relative path is joined onto `folder`, and both are canonicalised, so
/// symlinks resolve before the final containment check. A relative path
/// that is not at the root, such as a bare `App.tsx`, is found by its end
/// when exactly one file in `folder` matches (see [`find_by_suffix`]).
/// Refuses an empty path, a path that matches no file or several, and a
/// path that leads outside `folder`. The errors are user-facing sentences.
/// Reads the file system and may run git, but changes nothing.
pub fn resolve_session_file(folder: &Path, written: &str) -> Result<SessionFile, String> {
    let written = written.trim();
    if written.is_empty() {
        return Err("The reply does not name a file.".into());
    }
    let root = folder.canonicalize().map_err(|e| {
        format!("The session's folder {} cannot be read: {}", folder.display(), e)
    })?;
    let named = Path::new(written);
    check_lexically(folder, &root, named, written)?;
    let joined = if named.is_absolute() { named.to_path_buf() } else { root.join(named) };
    let resolved = match joined.canonicalize() {
        Ok(path) => path,
        // Agents often write a bare name or a shortened path, so a relative
        // path that is not at the folder's root is looked for by its end.
        Err(e) if e.kind() == ErrorKind::NotFound && !named.is_absolute() => {
            return find_by_suffix(&root, named, written);
        }
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(missing(written)),
        Err(e) => return Err(format!("{} cannot be read: {}", written, e)),
    };
    if !resolved.starts_with(&root) {
        return Err(outside(written));
    }
    Ok(SessionFile { folder: root, file: resolved })
}

/// The refusal for a path that matches no file.
fn missing(written: &str) -> String {
    format!("{} does not exist in the session's folder.", written)
}

/// Most matching files a refusal for an ambiguous name lists.
const MAX_LISTED_MATCHES: usize = 5;

/// Most entries the walk in [`walked_files`] visits, so a huge folder that is
/// not a git repository cannot stall a click.
const MAX_WALKED_ENTRIES: usize = 50_000;

/// Folders the walk in [`walked_files`] skips, besides dot-folders.
const SKIPPED_FOLDERS: &[&str] = &["node_modules", "target"];

/// Why the folder's file list is read through git.
const GIT_PURPOSE: &str = "find the files a session's chat names";

/// The one file in `root` whose path ends with `named`, for a relative path
/// that is not at the root. Refuses no match, several matches (listing some),
/// and a match that leads outside `root` through a symlink. Reads the file
/// system and runs git, but changes nothing.
fn find_by_suffix(root: &Path, named: &Path, written: &str) -> Result<SessionFile, String> {
    let Some(wanted) = slash_path(named) else {
        return Err(missing(written));
    };
    let files = folder_files(root);
    let mut inside = Vec::new();
    let mut leads_outside = false;
    for relative in suffix_matches(&files, &wanted) {
        // A listed file can be gone (deleted but still tracked), and a
        // symlink can lead anywhere, so each match is checked again.
        let Ok(resolved) = root.join(relative).canonicalize() else { continue };
        if resolved.starts_with(root) {
            inside.push((relative, resolved));
        } else {
            leads_outside = true;
        }
    }
    match inside.len() {
        1 => {
            let (_, file) = inside.remove(0);
            Ok(SessionFile { folder: root.to_path_buf(), file })
        }
        0 if leads_outside => Err(outside(written)),
        0 => Err(missing(written)),
        count => Err(ambiguous(written, count, inside.iter().map(|(relative, _)| *relative))),
    }
}

/// The refusal for a name that matches `count` files, listing the first few.
fn ambiguous<'a>(written: &str, count: usize, matches: impl Iterator<Item = &'a str>) -> String {
    let listed: Vec<&str> = matches.take(MAX_LISTED_MATCHES).collect();
    let more = count - listed.len();
    let tail = if more > 0 { format!(", and {} more", more) } else { String::new() };
    format!(
        "{} matches {} files in the session's folder, so Automatic cannot tell which one the \
         reply means: {}{}.",
        written,
        count,
        listed.join(", "),
        tail
    )
}

/// `path` with `/` between its parts and any `.` parts dropped, as git lists
/// paths. None for a path with no named parts. Callers have already refused
/// `..`, roots and drives.
fn slash_path(path: &Path) -> Option<String> {
    let parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() { None } else { Some(parts.join("/")) }
}

/// The paths in `files` that are `wanted` or end with `/` and `wanted`, in
/// their listed order. `files` and `wanted` use `/` between parts.
fn suffix_matches<'a>(files: &'a [String], wanted: &str) -> Vec<&'a str> {
    let tail = format!("/{}", wanted);
    files
        .iter()
        .map(String::as_str)
        .filter(|file| *file == wanted || file.ends_with(&tail))
        .collect()
}

/// The files in `root`, relative to it, with `/` between parts. Uses git's
/// list of tracked and untracked files, which leaves out ignored ones such
/// as `node_modules`. Walks the folder when git cannot list it, for example
/// when it is not a repository.
fn folder_files(root: &Path) -> Vec<String> {
    match git_files(root) {
        Ok(files) => files,
        Err(e) => {
            eprintln!("[automatic] file chips: listing {} with git failed, walking it: {}", root.display(), e);
            walked_files(root)
        }
    }
}

/// The tracked and untracked, not ignored, files under `dir`, relative to
/// it, from git through `git_guard`.
fn git_files(dir: &Path) -> Result<Vec<String>, String> {
    use crate::core::git_guard;
    let install = git_guard::git_install().ok_or("git is not installed")?;
    let config = git_guard::read_checked_repo_config(install, dir, GIT_PURPOSE)?;
    let output = git_guard::isolated_git_command(install, dir, &config)?
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .output()
        .map_err(|e| format!("cannot run git: {}", e))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| String::from_utf8_lossy(entry).into_owned())
        .collect())
}

/// The files under `root`, relative to it, found by walking it. Skips
/// dot-folders and [`SKIPPED_FOLDERS`], does not follow folder symlinks, and
/// stops after [`MAX_WALKED_ENTRIES`] entries. Unreadable folders are
/// skipped, because a partial list still finds most names.
fn walked_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    let mut visited = 0usize;
    while let Some((dir, prefix)) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_WALKED_ENTRIES {
                return files;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() { name.clone() } else { format!("{}/{}", prefix, name) };
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIPPED_FOLDERS.contains(&name.as_str()) {
                    pending.push((entry.path(), relative));
                }
            } else {
                files.push(relative);
            }
        }
    }
    files
}

/// [`resolve_session_file`] for the saved session `session_id` in `store`.
/// The folder comes from the saved record, never from the page.
pub fn resolve_saved_session_file(
    store: &TranscriptStore,
    session_id: &str,
    written: &str,
) -> Result<SessionFile, String> {
    let record = store.load_record(session_id)?;
    resolve_session_file(Path::new(&record.folder), written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A session folder holding `src/App.tsx`, next to a file outside it.
    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("project");
        fs::create_dir_all(folder.join("src")).unwrap();
        fs::write(folder.join("src/App.tsx"), "x").unwrap();
        fs::write(tmp.path().join("secret.txt"), "x").unwrap();
        (tmp, folder)
    }

    #[test]
    fn resolves_a_relative_path_inside_the_folder() {
        let (_tmp, folder) = fixture();
        let found = resolve_session_file(&folder, "src/App.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("src/App.tsx"));
        assert_eq!(found.folder, folder.canonicalize().unwrap());
    }

    #[test]
    fn resolves_an_absolute_path_inside_the_folder() {
        let (_tmp, folder) = fixture();
        let absolute = folder.join("src/App.tsx");
        let found = resolve_session_file(&folder, absolute.to_str().unwrap()).unwrap();
        assert_eq!(found.file, absolute.canonicalize().unwrap());
    }

    #[test]
    fn resolves_an_absolute_path_written_in_canonical_form() {
        let (_tmp, folder) = fixture();
        let canonical = folder.canonicalize().unwrap().join("src/App.tsx");
        let found = resolve_session_file(&folder, canonical.to_str().unwrap()).unwrap();
        assert_eq!(found.file, canonical);
    }

    #[test]
    fn refuses_a_dot_dot_even_when_it_stays_inside() {
        let (_tmp, folder) = fixture();
        let err = resolve_session_file(&folder, "src/../src/App.tsx").unwrap_err();
        assert!(err.contains("outside the session's folder"), "{err}");
    }

    #[test]
    fn refuses_an_outside_absolute_path_before_reading_it() {
        let (_tmp, folder) = fixture();
        // A missing path would say "does not exist" if it were read first.
        let err = resolve_session_file(&folder, "/net/some-host/share/x.txt").unwrap_err();
        assert!(err.contains("outside the session's folder"), "{err}");
    }

    #[test]
    fn resolves_against_the_saved_records_folder() {
        let (tmp, folder) = fixture();
        let store = TranscriptStore::at(tmp.path().join("transcripts"));
        let id = "00000000-0000-4000-8000-000000000001";
        let record = crate::agent_sessions::transcript::SessionRecord::new(
            id,
            crate::agent_sessions::AgentKind::Claude,
            "demo",
            &folder.to_string_lossy(),
            &Default::default(),
            Default::default(),
            "2026-12-16T00:00:00Z",
        );
        store.save_record(&record).unwrap();
        let found = resolve_saved_session_file(&store, id, "src/App.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("src/App.tsx"));
        assert!(resolve_saved_session_file(&store, id, "../secret.txt").is_err());
    }

    #[test]
    fn refuses_a_dot_dot_escape() {
        let (_tmp, folder) = fixture();
        let err = resolve_session_file(&folder, "../secret.txt").unwrap_err();
        assert!(err.contains("outside the session's folder"), "{err}");
    }

    #[test]
    fn refuses_an_absolute_path_outside_the_folder() {
        let (tmp, folder) = fixture();
        let outside = tmp.path().join("secret.txt");
        let err = resolve_session_file(&folder, outside.to_str().unwrap()).unwrap_err();
        assert!(err.contains("outside the session's folder"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlink_that_leads_outside() {
        let (tmp, folder) = fixture();
        std::os::unix::fs::symlink(tmp.path().join("secret.txt"), folder.join("link.txt")).unwrap();
        let err = resolve_session_file(&folder, "link.txt").unwrap_err();
        assert!(err.contains("outside the session's folder"), "{err}");
    }

    #[test]
    fn refuses_a_missing_file() {
        let (_tmp, folder) = fixture();
        let err = resolve_session_file(&folder, "src/Missing.tsx").unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
    }

    #[test]
    fn finds_a_bare_name_by_its_end() {
        let (_tmp, folder) = fixture();
        let found = resolve_session_file(&folder, "App.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("src/App.tsx"));
    }

    #[test]
    fn finds_a_shortened_path_by_its_end() {
        let (_tmp, folder) = fixture();
        fs::create_dir_all(folder.join("src/pages/sessions")).unwrap();
        fs::write(folder.join("src/pages/sessions/Bar.tsx"), "x").unwrap();
        let found = resolve_session_file(&folder, "sessions/Bar.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("src/pages/sessions/Bar.tsx"));
        let found = resolve_session_file(&folder, "./sessions/Bar.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("src/pages/sessions/Bar.tsx"));
    }

    #[test]
    fn matches_whole_name_parts_only() {
        let (_tmp, folder) = fixture();
        // "pp.tsx" is the end of "App.tsx" as text, not as a file name.
        let err = resolve_session_file(&folder, "pp.tsx").unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
    }

    #[test]
    fn refuses_a_name_that_matches_several_files() {
        let (_tmp, folder) = fixture();
        fs::create_dir_all(folder.join("lib")).unwrap();
        fs::write(folder.join("lib/App.tsx"), "x").unwrap();
        let err = resolve_session_file(&folder, "App.tsx").unwrap_err();
        assert!(err.contains("matches 2 files"), "{err}");
        assert!(err.contains("src/App.tsx") && err.contains("lib/App.tsx"), "{err}");
    }

    #[test]
    fn lists_only_the_first_few_of_many_matches() {
        let (_tmp, folder) = fixture();
        for n in 0..7 {
            fs::create_dir_all(folder.join(format!("m{n}"))).unwrap();
            fs::write(folder.join(format!("m{n}/mod.rs")), "x").unwrap();
        }
        let err = resolve_session_file(&folder, "mod.rs").unwrap_err();
        assert!(err.contains("matches 7 files") && err.contains("and 2 more"), "{err}");
    }

    #[test]
    fn walk_skips_dependency_and_dot_folders() {
        let (_tmp, folder) = fixture();
        for skipped in ["node_modules/pkg", "target/debug", ".cache"] {
            fs::create_dir_all(folder.join(skipped)).unwrap();
            fs::write(folder.join(skipped).join("Only.tsx"), "x").unwrap();
        }
        let err = resolve_session_file(&folder, "Only.tsx").unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_name_whose_only_match_leads_outside() {
        let (tmp, folder) = fixture();
        std::os::unix::fs::symlink(tmp.path().join("secret.txt"), folder.join("src/link.txt")).unwrap();
        let err = resolve_session_file(&folder, "link.txt").unwrap_err();
        assert!(err.contains("outside the session's folder"), "{err}");
    }

    #[test]
    fn git_list_leaves_out_ignored_files() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let (_tmp, folder) = fixture();
        let status = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&folder)
            .status()
            .unwrap();
        assert!(status.success());
        fs::write(folder.join(".gitignore"), "build/\n").unwrap();
        fs::create_dir_all(folder.join("build")).unwrap();
        fs::write(folder.join("build/Out.tsx"), "x").unwrap();
        fs::create_dir_all(folder.join("lib")).unwrap();
        fs::write(folder.join("lib/Out.tsx"), "x").unwrap();
        // Untracked files count; the ignored copy does not, so one match.
        let found = resolve_session_file(&folder, "Out.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("lib/Out.tsx"));
    }

    #[test]
    fn refuses_an_empty_path() {
        let (_tmp, folder) = fixture();
        assert!(resolve_session_file(&folder, "").is_err());
        assert!(resolve_session_file(&folder, "   ").is_err());
    }
}
