//! File chips in a session's chat: find the file a reply names.
//!
//! A reply names files as the agent wrote them, relative to the session's
//! folder or absolute. The chat can show a named file in the file manager or
//! open it in an editor. The user makes that click, so the file may be
//! anywhere on this computer. The limits on where an agent may work do not
//! apply here. Only network share paths are refused (see [`names_network_share`]).
//!
//! The folder comes from the session's saved record, never from the page.

use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::agent_sessions::transcript::TranscriptStore;

/// A file a reply named, and the folder of its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionFile {
    /// The session's folder, canonicalised.
    pub folder: PathBuf,
    /// The file, canonicalised. It can be outside `folder`.
    pub file: PathBuf,
}

/// `path` with `.` and `..` parts worked out from its text alone, without
/// touching the file system.
fn normalised(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            // At the root, `pop` does nothing, as `/..` is `/`.
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// Whether the text of `path`, absolute and normalised, names a network
/// share. Only looking at such a path can contact the host it names:
/// `/net/<host>` mounts a share on macOS and Linux, and `\\host\share` sends
/// the user's credentials on Windows. A chip shows only the file name, so a
/// click does not show that the user meant to contact that host. Symlinks are
/// not checked: planting one already needs write access to this computer.
fn names_network_share(path: &Path) -> bool {
    use std::path::Prefix;
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        return !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_));
    }
    // macOS also reaches `/net` through its data volume. Its default file
    // system ignores case. On Linux, links such as `/proc/self/root` lead back
    // to `/`, and so to `/net`.
    let text = path.to_string_lossy().to_lowercase();
    let text = text.strip_prefix("/system/volumes/data").unwrap_or(&text);
    cfg!(unix) && ["/net/", "/network/servers/", "/proc/"].iter().any(|share| text.starts_with(share))
}

/// `written` as a path, with a leading `~/` replaced by the home folder.
fn expand_home(written: &str) -> Result<PathBuf, String> {
    match written.strip_prefix("~/") {
        Some(rest) => Ok(crate::core::home_dir()?.join(rest)),
        None => Ok(PathBuf::from(written)),
    }
}

/// The file `written` names, as an absolute path.
///
/// Accepts an absolute path, a path from the home folder (`~/`), and a path
/// relative to `folder`. The file may be outside `folder`. A relative path
/// that is not at the root, such as a bare `App.tsx`, is found by its end
/// when exactly one file in `folder` matches (see [`find_by_suffix`]).
/// Refuses an empty path, a path that matches no file or several, and a
/// network share outside `folder`. The share check reads only the text, so
/// it runs before any file system call on the path. The errors are
/// user-facing sentences. Reads the file system and may run git, but changes
/// nothing.
pub fn resolve_session_file(folder: &Path, written: &str) -> Result<SessionFile, String> {
    let written = written.trim();
    if written.is_empty() {
        return Err("The reply does not name a file.".into());
    }
    let root = folder.canonicalize().map_err(|e| {
        format!("The session's folder {} cannot be read: {}", folder.display(), e)
    })?;
    let named = expand_home(written)?;
    // Joining an absolute path replaces `root`.
    let joined = root.join(&named);
    let target = normalised(&joined);
    let in_folder = target.starts_with(folder) || target.starts_with(&root);
    if !in_folder && names_network_share(&target) {
        return Err(format!("{} can lead to a network share, so Automatic will not open it.", written));
    }
    match joined.canonicalize() {
        Ok(file) => Ok(SessionFile { folder: root, file }),
        // Agents often write a bare name or a shortened path, so a relative
        // path that is not at the folder's root is looked for by its end.
        Err(e) if e.kind() == ErrorKind::NotFound && in_folder && !named.is_absolute() => {
            find_by_suffix(&root, &named, written)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Err(format!("{} does not exist.", written)),
        Err(e) => Err(format!("{} cannot be read: {}", written, e)),
    }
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
/// that is not at the root. Refuses no match and several matches (listing
/// some). Reads the file system and runs git, but changes nothing.
fn find_by_suffix(root: &Path, named: &Path, written: &str) -> Result<SessionFile, String> {
    let Some(wanted) = slash_path(&normalised(named)) else {
        return Err(missing(written));
    };
    let files = folder_files(root);
    let mut found = Vec::new();
    for relative in suffix_matches(&files, &wanted) {
        // A listed file can be gone: deleted but still tracked.
        if let Ok(resolved) = root.join(relative).canonicalize() {
            found.push((relative, resolved));
        }
    }
    match found.len() {
        1 => {
            let (_, file) = found.remove(0);
            Ok(SessionFile { folder: root.to_path_buf(), file })
        }
        0 => Err(missing(written)),
        count => Err(ambiguous(written, count, found.iter().map(|(relative, _)| *relative))),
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
/// paths. None for a path with no named parts. Callers pass a relative path
/// that stays inside the session's folder.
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
        fs::write(tmp.path().join("outside.txt"), "x").unwrap();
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
    fn resolves_a_dot_dot_that_stays_inside() {
        let (_tmp, folder) = fixture();
        let found = resolve_session_file(&folder, "src/../src/App.tsx").unwrap();
        assert_eq!(found.file, folder.canonicalize().unwrap().join("src/App.tsx"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_network_share_before_reading_it() {
        let (_tmp, folder) = fixture();
        // A missing path would say "does not exist" if it were read first.
        for share in [
            "/net/some-host/share/x.txt",
            "/NET/some-host/share/x.txt",
            "/tmp/../net/some-host/share/x.txt",
            "/System/Volumes/Data/net/some-host/x.txt",
            "/Network/Servers/some-host/x.txt",
            "/proc/self/root/net/some-host/x.txt",
        ] {
            let err = resolve_session_file(&folder, share).unwrap_err();
            assert!(err.contains("network share"), "{share}: {err}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn refuses_a_windows_network_share_before_reading_it() {
        let (_tmp, folder) = fixture();
        let err = resolve_session_file(&folder, r"\\some-host\share\x.txt").unwrap_err();
        assert!(err.contains("network share"), "{err}");
    }

    #[test]
    fn says_an_outside_file_is_missing() {
        let (tmp, folder) = fixture();
        let gone = tmp.path().join("gone.txt");
        for written in [gone.to_str().unwrap(), "../gone.txt"] {
            let err = resolve_session_file(&folder, written).unwrap_err();
            assert!(err.ends_with("gone.txt does not exist."), "{err}");
        }
    }

    #[test]
    fn expands_the_home_folder() {
        let home = crate::core::home_dir().unwrap();
        assert_eq!(expand_home("~/shots/a.png").unwrap(), home.join("shots/a.png"));
        assert_eq!(expand_home("src/a.png").unwrap(), PathBuf::from("src/a.png"));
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
    }

    #[test]
    fn resolves_a_relative_path_outside_the_folder() {
        let (tmp, folder) = fixture();
        let found = resolve_session_file(&folder, "../outside.txt").unwrap();
        assert_eq!(found.file, tmp.path().canonicalize().unwrap().join("outside.txt"));
    }

    #[test]
    fn resolves_an_absolute_path_outside_the_folder() {
        let (tmp, folder) = fixture();
        let outside = tmp.path().join("outside.txt");
        let found = resolve_session_file(&folder, outside.to_str().unwrap()).unwrap();
        assert_eq!(found.file, tmp.path().canonicalize().unwrap().join("outside.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn follows_a_symlink_that_leads_outside() {
        let (tmp, folder) = fixture();
        std::os::unix::fs::symlink(tmp.path().join("outside.txt"), folder.join("src/link.txt")).unwrap();
        for written in ["src/link.txt", "link.txt"] {
            let found = resolve_session_file(&folder, written).unwrap();
            assert_eq!(found.file, tmp.path().canonicalize().unwrap().join("outside.txt"));
        }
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
