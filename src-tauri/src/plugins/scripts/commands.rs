use std::path::PathBuf;

use super::types::{SavedScript, ScriptDraft, ScriptList};
use super::{registry, script_list};

/// The project's folder, or why it has none.
fn project_folder(project: &str) -> Result<PathBuf, String> {
    let raw = crate::core::read_project(project)?;
    let parsed: crate::core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Corrupt project '{project}': {e}"))?;
    if parsed.directory.trim().is_empty() {
        return Err("This project has no folder, so it has no scripts to run.".into());
    }
    Ok(PathBuf::from(parsed.directory))
}

/// The scripts of `project`, read in `folder`: a session's working folder,
/// or the project's own when null.
#[tauri::command(async)]
pub fn list_project_scripts(project: String, folder: Option<String>) -> Result<ScriptList, String> {
    let folder = folder.map_or_else(|| project_folder(&project), |folder| Ok(PathBuf::from(folder)))?;
    script_list(&crate::core::project_store_local_key(&project)?, &folder)
}

/// Why a script must not run in `subdirectory` of `folder` (the project's own
/// when null). The app asks before each run, because a link may have
/// replaced the folder since the script was saved.
#[tauri::command(async)]
pub fn check_project_script_folder(project: String, folder: Option<String>, subdirectory: String) -> Result<(), String> {
    let folder = folder.map_or_else(|| project_folder(&project), |folder| Ok(PathBuf::from(folder)))?;
    registry::check_run_folder(&folder, &subdirectory)
}

/// Save the user's own script. A blank `id` adds one.
#[tauri::command(async)]
pub fn save_project_script(project: String, script: ScriptDraft) -> Result<SavedScript, String> {
    let folder = project_folder(&project)?;
    registry::save(&crate::core::project_store_local_key(&project)?, &folder, &script)
}

#[tauri::command(async)]
pub fn delete_project_script(project: String, id: String) -> Result<(), String> {
    registry::delete(&crate::core::project_store_local_key(&project)?, &id)
}

/// Hide the found script that runs `command` from the project's list and
/// from agents, or show it again.
#[tauri::command(async)]
pub fn set_project_script_hidden(project: String, command: String, hidden: bool) -> Result<(), String> {
    registry::set_hidden(&crate::core::project_store_local_key(&project)?, &command, hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(command: &str) -> ScriptDraft {
        ScriptDraft { id: String::new(), name: String::new(), command: command.into(), subdirectory: String::new() }
    }

    /// A private Automatic home with a project `site` whose folder has a
    /// Makefile. Passes the project's `local_key` and folder.
    fn with_site(test: impl FnOnce(&str, &std::path::Path)) {
        let home = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("Makefile"), "build:\n\ttrue\nclean:\n\ttrue\n").unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let mut project = crate::core::Project {
                name: "site".into(),
                directory: folder.path().to_string_lossy().into_owned(),
                ..Default::default()
            };
            crate::core::fill_missing_project_keys(&mut project);
            crate::core::save_project("site", &serde_json::to_string(&project).unwrap()).unwrap();
            test(&project.local_key, folder.path());
        });
    }

    fn listed(project: &str) -> Vec<String> {
        let list = list_project_scripts(project.into(), None).unwrap();
        list.scripts.into_iter().map(|script| script.command).collect()
    }

    #[test]
    fn scripts_are_stored_under_the_key_and_survive_a_rename_but_not_a_delete() {
        with_site(|key, _| {
            assert_eq!(listed("site"), ["make build", "make clean"]);
            save_project_script("site".into(), draft("make all")).unwrap();
            set_project_script_hidden(key.into(), "make clean".into(), true).unwrap();
            assert_eq!(listed(key), ["make all", "make build"]);

            crate::commands::rename_project("site", "renamed").unwrap();
            assert_eq!(listed("renamed"), ["make all", "make build"]);

            crate::commands::delete_project(key).unwrap();
            assert_eq!(registry::read(key).unwrap(), registry::StoredScripts::default());
        });
    }

    #[test]
    fn a_session_folder_gives_that_folders_scripts() {
        with_site(|key, _| {
            let worktree = tempfile::tempdir().unwrap();
            std::fs::write(worktree.path().join("Makefile"), "fresh:\n\ttrue\n").unwrap();
            let folder = worktree.path().to_string_lossy().into_owned();
            let list = list_project_scripts(key.into(), Some(folder.clone())).unwrap();
            assert_eq!(list.scripts.len(), 1);
            assert_eq!((list.scripts[0].command.as_str(), &list.scripts[0].folder), ("make fresh", &folder));
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_replaced_by_a_link_out_of_the_project_is_reported_and_refused() {
        with_site(|key, folder| {
            let sub = folder.join("web");
            std::fs::create_dir(&sub).unwrap();
            let check = |folder: Option<String>| check_project_script_folder(key.into(), folder, "web".into());
            save_project_script(key.into(), ScriptDraft { subdirectory: "web".into(), ..draft("git clean -fdx") }).unwrap();
            check(None).unwrap();
            assert_eq!(list_project_scripts(key.into(), None).unwrap().problems, Vec::<String>::new());

            let other = tempfile::tempdir().unwrap();
            std::fs::remove_dir(&sub).unwrap();
            std::os::unix::fs::symlink(other.path(), &sub).unwrap();
            assert!(check(None).unwrap_err().contains("inside the project"));
            let problems = list_project_scripts(key.into(), None).unwrap().problems;
            assert_eq!(problems.len(), 1);
            assert!(problems[0].contains("\"git clean -fdx\" cannot run"), "{}", problems[0]);

            let worktree = tempfile::tempdir().unwrap();
            std::fs::create_dir(worktree.path().join("web")).unwrap();
            check(Some(worktree.path().to_string_lossy().into_owned())).expect("each run folder is checked on its own");
        });
    }

    /// Both projects may be called `site`: names are labels. One without a
    /// key keeps its files under its name.
    #[test]
    fn a_rename_leaves_another_projects_scripts_alone() {
        with_site(|key, folder| {
            let keyless = crate::core::Project { name: "site".into(), ..Default::default() };
            let path = crate::core::get_projects_dir().unwrap().join("site.json");
            std::fs::write(path, serde_json::to_string(&keyless).unwrap()).unwrap();
            registry::save("site", folder, &draft("make theirs")).unwrap();
            crate::commands::rename_project(key, "renamed").unwrap();
            assert_eq!(registry::read("site").unwrap().saved.len(), 1);
            assert!(registry::read(key).unwrap().saved.is_empty());
        });
    }

    #[test]
    fn an_unknown_project_is_an_error() {
        with_site(|_, _| assert!(list_project_scripts("ghost".into(), None).is_err()));
    }
}
