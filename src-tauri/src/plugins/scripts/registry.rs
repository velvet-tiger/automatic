//! Stores each project's saved scripts, and which found scripts are hidden,
//! in `~/.automatic/scripts/<local_key>.json`. The file is on this machine
//! only, so a cloned repository cannot add a script to the list.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::types::{SavedScript, ScriptDraft};
use crate::sync::project_write_refusal;
use crate::terminal::shell::checked_command;

/// The longest script name, in characters.
const MAX_NAME_CHARS: usize = 100;

/// Held while the file is read, changed and written back, so two changes at
/// once cannot lose one.
static CHANGES: Mutex<()> = Mutex::new(());

fn hold_changes() -> MutexGuard<'static, ()> {
    // The lock guards no data of its own, so a panic elsewhere spoils nothing.
    CHANGES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a project's scripts file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredScripts {
    #[serde(default)]
    pub saved: Vec<SavedScript>,
    /// The command lines of found scripts the user hid.
    #[serde(default)]
    pub hidden: Vec<String>,
}

fn scripts_dir() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("scripts"))
}

fn file_for(project: &str) -> Result<PathBuf, String> {
    if !crate::core::is_valid_name(project) {
        return Err("Invalid project name".into());
    }
    Ok(scripts_dir()?.join(format!("{project}.json")))
}

/// What is stored for `project`, a `local_key`. Empty when nothing is.
pub fn read(project: &str) -> Result<StoredScripts, String> {
    let path = file_for(project)?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(StoredScripts::default()),
        Err(e) => return Err(format!("Could not read {}: {}", path.display(), e)),
    };
    serde_json::from_str(&text).map_err(|e| format!("The saved scripts in {} cannot be read: {}", path.display(), e))
}

/// Only the user may read the file, because a command can hold a secret.
fn write(project: &str, stored: &StoredScripts) -> Result<(), String> {
    let path = file_for(project)?;
    fs::create_dir_all(scripts_dir()?).map_err(|e| format!("Could not make the scripts folder: {e}"))?;
    let text = serde_json::to_string_pretty(stored).map_err(|e| e.to_string())?;
    crate::core::replace_private_via_temp(&path, &text)
}

/// `draft`'s name and command, cleaned, or why it cannot be saved. The
/// command must pass the terminal's own rules, or it could never run.
fn checked_text(draft: &ScriptDraft) -> Result<(String, String), String> {
    let name = draft.name.trim();
    if name.chars().any(char::is_control) {
        return Err("The name must be one line of plain text.".into());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("The name can be at most {MAX_NAME_CHARS} characters."));
    }
    if draft.command.trim().is_empty() {
        return Err("Enter the command to run.".into());
    }
    if draft.command.trim().contains(['\n', '\r']) {
        return Err("The command must fit on one line.".into());
    }
    Ok((name.to_string(), checked_command(&draft.command)?.to_string()))
}

const OUTSIDE: &str = "The folder must be inside the project. Give it relative to the project folder, such as apps/web.";

/// Refuses `subdirectory` when it leads out of `project_dir`, also through a
/// link on the way. A folder that does not exist passes when the part of its
/// path that does exist is inside: a run then says that it is missing.
///
/// Checked on save and again before each run, because the repository or an
/// agent can replace a folder with a link in between.
pub fn check_run_folder(project_dir: &Path, subdirectory: &str) -> Result<(), String> {
    if subdirectory.is_empty() {
        return Ok(());
    }
    if !project_dir.is_dir() {
        return Err(format!("The folder {} cannot be found.", project_dir.display()));
    }
    // A command that runs in a folder can write there, so the rule is the
    // one for writes.
    match project_write_refusal(project_dir, &project_dir.join(subdirectory)) {
        Some(_) => Err(OUTSIDE.into()),
        None => Ok(()),
    }
}

/// `subdirectory` with `/` between its parts, or why it cannot be used. See
/// [`check_run_folder`].
fn checked_subdirectory(project_dir: &Path, subdirectory: &str) -> Result<String, String> {
    let subdirectory = subdirectory.trim();
    if subdirectory.chars().any(char::is_control) {
        return Err(OUTSIDE.into());
    }
    let mut parts = Vec::new();
    for component in Path::new(subdirectory).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(OUTSIDE.into()),
        }
    }
    let relative = parts.join("/");
    check_run_folder(project_dir, &relative)?;
    Ok(relative)
}

/// Save `draft` for `project`, whose folder is `project_dir`. A blank id adds
/// a script; any other id replaces the script that has it.
pub fn save(project: &str, project_dir: &Path, draft: &ScriptDraft) -> Result<SavedScript, String> {
    let (name, command) = checked_text(draft)?;
    let subdirectory = checked_subdirectory(project_dir, &draft.subdirectory)?;
    let _changes = hold_changes();
    let mut stored = read(project)?;
    let script = if draft.id.is_empty() {
        let script = SavedScript {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            command,
            subdirectory,
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        stored.saved.push(script.clone());
        script
    } else {
        let existing = stored.saved.iter_mut().find(|s| s.id == draft.id).ok_or("That script no longer exists.")?;
        existing.name = name;
        existing.command = command;
        existing.subdirectory = subdirectory;
        existing.clone()
    };
    write(project, &stored)?;
    Ok(script)
}

/// Delete the saved script `id`. Deleting one that is already gone succeeds.
pub fn delete(project: &str, id: &str) -> Result<(), String> {
    let _changes = hold_changes();
    let mut stored = read(project)?;
    let before = stored.saved.len();
    stored.saved.retain(|script| script.id != id);
    if stored.saved.len() == before {
        return Ok(());
    }
    write(project, &stored)
}

/// Hide the found script that runs `command`, or show it again.
pub fn set_hidden(project: &str, command: &str, hidden: bool) -> Result<(), String> {
    let _changes = hold_changes();
    let mut stored = read(project)?;
    if stored.hidden.iter().any(|c| c == command) == hidden {
        return Ok(());
    }
    if hidden {
        stored.hidden.push(command.to_string());
    } else {
        stored.hidden.retain(|c| c != command);
    }
    write(project, &stored)
}

/// Move a file still stored under a project's old name to `new`. Files are
/// keyed by `local_key`, which a rename does not change, so this only
/// matters for a project that has no key. Does nothing when there is no file.
pub fn rename_project(old: &str, new: &str) -> Result<(), String> {
    let (from, to) = (file_for(old)?, file_for(new)?);
    if old == new || !from.exists() {
        return Ok(());
    }
    // On a file system that ignores case, a case-only rename finds itself.
    let is_same_file = matches!((from.canonicalize(), to.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if to.exists() && !is_same_file {
        return Err(format!("{} already exists", to.display()));
    }
    fs::rename(&from, &to).map_err(|e| format!("Could not rename {} to {}: {}", from.display(), to.display(), e))
}

/// Delete the project's scripts file. Does nothing when there is none.
pub fn remove_project(project: &str) -> Result<(), String> {
    let path = file_for(project)?;
    match fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Could not delete {}: {}", path.display(), e)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "key-1";

    fn draft(command: &str) -> ScriptDraft {
        ScriptDraft { id: String::new(), name: " Check ".into(), command: command.into(), subdirectory: String::new() }
    }

    /// Runs `test` with a private Automatic home and an empty project folder.
    fn with_project(test: impl FnOnce(&Path)) {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || test(project.path()));
    }

    #[test]
    fn a_saved_script_is_read_back_edited_and_deleted() {
        with_project(|dir| {
            let saved = save(KEY, dir, &draft(" make check ")).unwrap();
            assert_eq!((saved.name.as_str(), saved.command.as_str()), ("Check", "make check"));
            assert_eq!(read(KEY).unwrap().saved, vec![saved.clone()]);

            let edit = ScriptDraft { id: saved.id.clone(), name: "".into(), ..draft("make test") };
            let edited = save(KEY, dir, &edit).unwrap();
            assert_eq!((edited.id, edited.created_at), (saved.id.clone(), saved.created_at));
            assert_eq!(read(KEY).unwrap().saved.len(), 1);
            assert_eq!(read(KEY).unwrap().saved[0].command, "make test");

            delete(KEY, &saved.id).unwrap();
            delete(KEY, &saved.id).expect("deleting twice is fine");
            assert!(read(KEY).unwrap().saved.is_empty());
        });
    }

    #[test]
    fn editing_a_script_that_is_gone_fails() {
        with_project(|dir| {
            let edit = ScriptDraft { id: "gone".into(), ..draft("make") };
            assert_eq!(save(KEY, dir, &edit).unwrap_err(), "That script no longer exists.");
        });
    }

    #[test]
    fn a_command_the_terminal_would_refuse_is_not_saved() {
        with_project(|dir| {
            for (command, reason) in [
                ("  ", "Enter the command"),
                ("make\nrm x", "one line"),
                ("make caf\u{e9}", "printable ASCII"),
                ("> file", "starts with >"),
                (&"x".repeat(501), "501 characters"),
            ] {
                let error = save(KEY, dir, &draft(command)).unwrap_err();
                assert!(error.contains(reason), "{command:?}: {error}");
            }
            assert_eq!(read(KEY).unwrap(), StoredScripts::default(), "nothing was written");
            assert!(save(KEY, dir, &draft(&"x".repeat(500))).is_ok());
        });
    }

    #[test]
    fn a_name_must_be_short_plain_text() {
        with_project(|dir| {
            for name in ["a\nb", &"n".repeat(101)] {
                assert!(save(KEY, dir, &ScriptDraft { name: name.into(), ..draft("make") }).is_err(), "{name:?}");
            }
        });
    }

    #[test]
    fn the_folder_must_be_inside_the_project() {
        with_project(|dir| {
            let with = |sub: &str| save(KEY, dir, &ScriptDraft { subdirectory: sub.into(), ..draft("make") });
            for outside in ["..", "../other", "apps/../../x", "/etc", "a\nb"] {
                assert!(with(outside).unwrap_err().contains("inside the project"), "{outside:?}");
            }
            assert_eq!(with(" ./apps//web/ ").unwrap().subdirectory, "apps/web");
            assert_eq!(with("").unwrap().subdirectory, "");
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_project_is_refused() {
        with_project(|dir| {
            let other = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(other.path(), dir.join("out")).unwrap();
            std::os::unix::fs::symlink(other.path().join("gone"), dir.join("dangling")).unwrap();
            for subdirectory in ["out", "out/not-there-yet", "dangling"] {
                let linked = ScriptDraft { subdirectory: subdirectory.into(), ..draft("make") };
                assert!(save(KEY, dir, &linked).unwrap_err().contains("inside the project"), "{subdirectory}");
            }
            fs::create_dir_all(dir.join("apps/web")).unwrap();
            std::os::unix::fs::symlink("apps/web", dir.join("web")).unwrap();
            for subdirectory in ["web", "apps/not-there-yet"] {
                let inside = ScriptDraft { subdirectory: subdirectory.into(), ..draft("make") };
                assert!(save(KEY, dir, &inside).is_ok(), "{subdirectory}");
            }
        });
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        with_project(|dir| {
            save(KEY, dir, &draft("make")).unwrap();
            let mode = fs::metadata(file_for(KEY).unwrap()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        });
    }

    #[test]
    fn hiding_is_remembered_once_and_undone() {
        with_project(|_| {
            set_hidden(KEY, "make build", true).unwrap();
            set_hidden(KEY, "make build", true).unwrap();
            assert_eq!(read(KEY).unwrap().hidden, ["make build"]);
            set_hidden(KEY, "make build", false).unwrap();
            assert!(read(KEY).unwrap().hidden.is_empty());
        });
    }

    #[test]
    fn a_damaged_file_is_an_error_and_is_kept() {
        with_project(|dir| {
            fs::create_dir_all(scripts_dir().unwrap()).unwrap();
            let path = file_for(KEY).unwrap();
            fs::write(&path, "{ nope").unwrap();
            assert!(read(KEY).unwrap_err().contains("cannot be read"));
            assert!(save(KEY, dir, &draft("make")).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "{ nope");
        });
    }

    #[test]
    fn a_project_cannot_name_a_path() {
        with_project(|_| assert!(read("../settings").is_err()));
    }

    #[test]
    fn a_keyless_project_keeps_its_scripts_through_a_rename() {
        with_project(|dir| {
            save("old", dir, &draft("make")).unwrap();
            rename_project("old", "new").unwrap();
            assert_eq!(read("new").unwrap().saved.len(), 1);
            assert!(read("old").unwrap().saved.is_empty());
            rename_project("old", "new").expect("nothing left to move");
            save("other", dir, &draft("make")).unwrap();
            assert!(rename_project("other", "new").is_err(), "never replaces another project's file");
            remove_project("new").unwrap();
            remove_project("new").expect("removing twice is fine");
            assert!(read("new").unwrap().saved.is_empty());
        });
    }
}
