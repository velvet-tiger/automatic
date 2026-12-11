//! Paths of a project's Markdown notes, kept in `<project>/.automatic/docs`.
//!
//! Note names reach the backend from `.automatic/docs.json`, which comes from
//! the project's repository. A repository can be untrusted, so a note name is
//! checked to be one plain file name, and the notes folder and the note are
//! resolved without following symbolic links out of the project.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The notes folder, relative to the project folder.
fn notes_dir(directory: &Path) -> PathBuf {
    directory.join(".automatic").join("docs")
}

/// Refuse a note name that is not one plain file name: empty, `.` or `..`,
/// or holding a separator, a root, a drive prefix or a null character.
pub fn check_note_name(note_name: &str) -> Result<(), String> {
    let refuse = || Err(format!("'{}' is not a note name", note_name));
    if note_name.is_empty() || note_name.contains(['/', '\\', ':', '\0']) {
        return refuse();
    }
    let mut parts = Path::new(note_name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => refuse(),
    }
}

/// The path of note `note_name` in the project at `directory`, or `None`
/// when the project has no notes folder yet.
///
/// The notes folder must resolve to exactly `<canonical project>/.automatic/docs`,
/// so neither `.automatic` nor `docs` can be a link out of the project. The
/// note itself must not be a link, and must be a regular file when it
/// exists. A note that does not exist yet resolves to its path inside the
/// canonical notes folder, for saving.
pub fn resolve_note(directory: &str, note_name: &str) -> Result<Option<PathBuf>, String> {
    check_note_name(note_name)?;
    if directory.trim().is_empty() {
        return Err("Project has no directory configured".into());
    }
    let project = fs::canonicalize(directory)
        .map_err(|e| format!("Could not read the project folder {}: {}", directory, e))?;
    let docs = notes_dir(Path::new(directory));
    match fs::symlink_metadata(&docs) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Could not read the notes folder: {}", e)),
        Ok(_) => {}
    }
    let docs = fs::canonicalize(&docs).map_err(|e| format!("Could not read the notes folder: {}", e))?;
    if docs != notes_dir(&project) {
        return Err("The notes folder leads out of the project folder, so notes are not read or written.".into());
    }
    let note = docs.join(note_name);
    match fs::symlink_metadata(&note) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!("The note {} is a link, so it is not used.", note_name)),
        Ok(meta) if !meta.is_file() => Err(format!("The note {} is not a file.", note_name)),
        Ok(_) => Ok(Some(note)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Some(note)),
        Err(e) => Err(format!("Could not read the note {}: {}", note_name, e)),
    }
}

/// Create the notes folder for saving. Refuses when `.automatic` is a link,
/// so nothing is created outside the project folder.
pub fn ensure_notes_dir(directory: &str) -> Result<(), String> {
    let automatic = Path::new(directory).join(".automatic");
    if let Ok(meta) = fs::symlink_metadata(&automatic) {
        if meta.file_type().is_symlink() {
            return Err("The project's .automatic folder is a link, so notes are not written.".into());
        }
    }
    fs::create_dir_all(notes_dir(Path::new(directory))).map_err(|e| format!("Failed to create docs directory: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".automatic/docs")).unwrap();
        dir
    }

    fn dir_str(dir: &tempfile::TempDir) -> &str {
        dir.path().to_str().unwrap()
    }

    #[test]
    fn accepts_a_plain_note_inside_the_notes_folder() {
        let dir = project();
        fs::write(dir.path().join(".automatic/docs/plan.md"), "x").unwrap();
        let path = resolve_note(dir_str(&dir), "plan.md").unwrap().unwrap();
        assert_eq!(path, fs::canonicalize(dir.path()).unwrap().join(".automatic/docs/plan.md"));
        // A note that does not exist yet resolves for saving.
        assert!(resolve_note(dir_str(&dir), "new.md").unwrap().is_some());
    }

    #[test]
    fn refuses_names_that_are_not_one_file_name() {
        for name in ["", ".", "..", "../x.md", "a/b.md", "a\\b.md", "/etc/passwd", "C:x.md", "x\0.md"] {
            assert!(check_note_name(name).is_err(), "{name:?}");
        }
        assert!(check_note_name("release-checklist.md").is_ok());
    }

    #[test]
    fn has_no_path_without_a_notes_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(resolve_note(dir_str(&dir), "plan.md").unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_linked_notes_folder_and_a_linked_note() {
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.md"), "s").unwrap();

        let linked_dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(linked_dir.path().join(".automatic")).unwrap();
        std::os::unix::fs::symlink(outside.path(), linked_dir.path().join(".automatic/docs")).unwrap();
        assert!(resolve_note(dir_str(&linked_dir), "secret.md").is_err());

        let dir = project();
        std::os::unix::fs::symlink(outside.path().join("secret.md"), dir.path().join(".automatic/docs/leak.md")).unwrap();
        assert!(resolve_note(dir_str(&dir), "leak.md").is_err());
        // A dangling link would make a save write outside the project.
        std::os::unix::fs::symlink(outside.path().join("new.md"), dir.path().join(".automatic/docs/dangling.md")).unwrap();
        assert!(resolve_note(dir_str(&dir), "dangling.md").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_create_notes_through_a_linked_automatic_folder() {
        let outside = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".automatic")).unwrap();
        assert!(ensure_notes_dir(dir_str(&dir)).is_err());
        assert!(!outside.path().join("docs").exists());
    }

    #[test]
    fn refuses_a_folder_named_as_a_note() {
        let dir = project();
        fs::create_dir_all(dir.path().join(".automatic/docs/sub.md")).unwrap();
        assert!(resolve_note(dir_str(&dir), "sub.md").is_err());
    }
}
