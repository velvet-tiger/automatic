//! Puts a project's saved and found scripts into one list.

use std::path::{Path, PathBuf};

use super::found::{find_scripts, FoundScript};
use super::registry::{self, StoredScripts};
use super::types::{SavedScript, ScriptEntry, ScriptList, ScriptOrigin};
use crate::core::SESSION_WORKTREE_DIR;

/// The scripts of `project` (a `local_key`), to run in `folder`: the project
/// folder, or a session's worktree of it. Reads the store and the files in
/// `folder`. Errors when the store cannot be read.
pub fn script_list(project: &str, folder: &Path) -> Result<ScriptList, String> {
    let stored = registry::read(project)?;
    let (found, mut problems) = find_scripts(folder);
    problems.extend(stored.saved.iter().filter(|script| registry::check_run_folder(folder, &script.subdirectory).is_err()).map(
        |script| {
            let name = if script.name.is_empty() { &script.command } else { &script.name };
            format!("\"{name}\" cannot run: its folder {} is not inside {}.", script.subdirectory, folder.display())
        },
    ));
    Ok(merged(stored, found, problems, folder))
}

/// Pure part of [`script_list`]. A found script that a saved one repeats in
/// the same folder is left out.
fn merged(stored: StoredScripts, found: Vec<FoundScript>, problems: Vec<String>, folder: &Path) -> ScriptList {
    let is_saved = |command: &str| stored.saved.iter().any(|s| s.subdirectory.is_empty() && s.command == command);
    let (hidden, shown): (Vec<_>, Vec<_>) = found
        .into_iter()
        .filter(|script| !is_saved(&script.command))
        .map(|script| found_entry(script, folder))
        .partition(|entry| stored.hidden.contains(&entry.command));
    let saved = stored.saved.iter().map(|script| saved_entry(script, folder));
    ScriptList { scripts: saved.chain(shown).collect(), hidden, problems }
}

fn saved_entry(script: &SavedScript, folder: &Path) -> ScriptEntry {
    let run_in = if script.subdirectory.is_empty() { folder.to_path_buf() } else { folder.join(&script.subdirectory) };
    ScriptEntry {
        origin: ScriptOrigin::Saved,
        id: Some(script.id.clone()),
        name: if script.name.is_empty() { script.command.clone() } else { script.name.clone() },
        command: script.command.clone(),
        detail: None,
        file: None,
        subdirectory: script.subdirectory.clone(),
        folder: run_in.to_string_lossy().into_owned(),
    }
}

fn found_entry(script: FoundScript, folder: &Path) -> ScriptEntry {
    ScriptEntry {
        origin: ScriptOrigin::Found,
        id: None,
        name: script.name,
        command: script.command,
        detail: script.detail,
        file: Some(script.file),
        subdirectory: String::new(),
        folder: folder.to_string_lossy().into_owned(),
    }
}

/// The folder whose scripts an agent working in `working_dir` should see:
/// the session worktree it is in, else the project folder.
pub fn agent_folder(project_dir: &Path, working_dir: Option<&Path>) -> PathBuf {
    let worktree = working_dir.and_then(|dir| {
        let root = std::fs::canonicalize(project_dir).ok()?;
        let worktrees = root.join(SESSION_WORKTREE_DIR);
        let dir = std::fs::canonicalize(dir).ok()?;
        dir.ancestors()
            .take_while(|dir| dir.starts_with(&worktrees) && *dir != worktrees)
            // A linked worktree has a `.git` file where a clone has a folder.
            .find(|dir| dir.join(".git").is_file())
            .map(Path::to_path_buf)
    });
    worktree.unwrap_or_else(|| project_dir.to_path_buf())
}

/// The list as agents read it: name, command, folder and file of each script
/// the user did not hide, and any file that could not be read.
pub fn agent_script_list(list: &ScriptList) -> serde_json::Value {
    let scripts: Vec<_> = list
        .scripts
        .iter()
        .map(|script| {
            serde_json::json!({
                "name": script.name,
                "command": script.command,
                "folder": script.folder,
                "file": script.file,
            })
        })
        .collect();
    serde_json::json!({ "scripts": scripts, "problems": list.problems })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(name: &str, command: &str, subdirectory: &str) -> SavedScript {
        SavedScript {
            id: format!("id-{command}"),
            name: name.into(),
            command: command.into(),
            subdirectory: subdirectory.into(),
            created_at: String::new(),
        }
    }

    fn found(name: &str) -> FoundScript {
        FoundScript { name: name.into(), command: format!("make {name}"), detail: None, file: "Makefile".into() }
    }

    #[test]
    fn saved_scripts_come_first_and_hidden_ones_are_apart() {
        let stored = StoredScripts {
            saved: vec![saved("", "make deploy", ""), saved("Web tests", "npm test", "apps/web")],
            hidden: vec!["make clean".into(), "make gone".into()],
        };
        let list = merged(stored, vec![found("build"), found("clean"), found("deploy")], vec![], Path::new("/work/a"));
        let rows: Vec<_> = list.scripts.iter().map(|s| (s.name.as_str(), s.command.as_str(), s.folder.as_str())).collect();
        assert_eq!(
            rows,
            vec![
                ("make deploy", "make deploy", "/work/a"),
                ("Web tests", "npm test", "/work/a/apps/web"),
                ("build", "make build", "/work/a"),
            ]
        );
        assert_eq!(list.hidden.len(), 1, "a hidden script the files no longer define is not listed");
        assert_eq!(list.hidden[0].command, "make clean");
    }

    #[test]
    fn the_same_command_saved_for_another_folder_does_not_hide_the_found_one() {
        let stored = StoredScripts { saved: vec![saved("", "make build", "sub")], hidden: vec![] };
        assert_eq!(merged(stored, vec![found("build")], vec![], Path::new("/work/a")).scripts.len(), 2);
    }

    #[test]
    fn agents_do_not_see_hidden_scripts() {
        let stored = StoredScripts { saved: vec![], hidden: vec!["make clean".into()] };
        let list = merged(stored, vec![found("build"), found("clean")], vec!["Invalid x".into()], Path::new("/work/a"));
        assert_eq!(
            agent_script_list(&list),
            serde_json::json!({
                "scripts": [{ "name": "build", "command": "make build", "folder": "/work/a", "file": "Makefile" }],
                "problems": ["Invalid x"],
            })
        );
    }

    #[test]
    fn an_agent_in_a_session_worktree_gets_that_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        let worktree = root.join(SESSION_WORKTREE_DIR).join("session-1");
        std::fs::create_dir_all(worktree.join("src")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        assert_eq!(agent_folder(&root, Some(&worktree)), root, "a folder without .git is no worktree");
        std::fs::write(worktree.join(".git"), "gitdir: x").unwrap();
        assert_eq!(agent_folder(&root, Some(&worktree.join("src"))), worktree);
        assert_eq!(agent_folder(&root, Some(&root.join("src"))), root);
        assert_eq!(agent_folder(&root, None), root);
    }
}
