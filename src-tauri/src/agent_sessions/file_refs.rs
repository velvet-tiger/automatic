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
/// symlinks resolve before the final containment check. Refuses an empty
/// path, a path that does not exist, and a path that leads outside
/// `folder`. The errors are user-facing sentences. Reads the file system
/// but changes nothing.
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
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(format!("{} does not exist in the session's folder.", written));
        }
        Err(e) => return Err(format!("{} cannot be read: {}", written, e)),
    };
    if !resolved.starts_with(&root) {
        return Err(outside(written));
    }
    Ok(SessionFile { folder: root, file: resolved })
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
    fn refuses_an_empty_path() {
        let (_tmp, folder) = fixture();
        assert!(resolve_session_file(&folder, "").is_err());
        assert!(resolve_session_file(&folder, "   ").is_err());
    }
}
