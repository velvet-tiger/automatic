//! File chips in a session's chat: find the file a reply names.
//!
//! A reply names files as the agent wrote them, relative to the session's
//! folder or absolute. The chat can show a named file in the file manager or
//! open it in an editor. Both act only on files inside the session's folder,
//! so a reply cannot point the app at anything else on disk.
//!
//! The folder comes from the session's saved record, never from the page.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The file `written` names, as an absolute path inside `folder`.
///
/// A relative `written` is joined onto `folder`. Both are canonicalised, so
/// `..` segments and symlinks resolve before the containment check. Refuses
/// an empty path, a path that does not exist, and a path that resolves
/// outside `folder`. The errors are user-facing sentences. Reads the file
/// system but changes nothing.
pub fn resolve_session_file(folder: &Path, written: &str) -> Result<PathBuf, String> {
    let written = written.trim();
    if written.is_empty() {
        return Err("The reply does not name a file.".into());
    }
    let root = folder.canonicalize().map_err(|e| {
        format!("The session's folder {} cannot be read: {}", folder.display(), e)
    })?;
    let named = Path::new(written);
    let joined = if named.is_absolute() { named.to_path_buf() } else { root.join(named) };
    let resolved = match joined.canonicalize() {
        Ok(path) => path,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(format!("{} does not exist in the session's folder.", written));
        }
        Err(e) => return Err(format!("{} cannot be read: {}", written, e)),
    };
    if !resolved.starts_with(&root) {
        return Err(format!(
            "{} is outside the session's folder, so Automatic will not open it.",
            written
        ));
    }
    Ok(resolved)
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
        let path = resolve_session_file(&folder, "src/App.tsx").unwrap();
        assert_eq!(path, folder.canonicalize().unwrap().join("src/App.tsx"));
    }

    #[test]
    fn resolves_an_absolute_path_inside_the_folder() {
        let (_tmp, folder) = fixture();
        let absolute = folder.join("src/App.tsx");
        let path = resolve_session_file(&folder, absolute.to_str().unwrap()).unwrap();
        assert_eq!(path, absolute.canonicalize().unwrap());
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
