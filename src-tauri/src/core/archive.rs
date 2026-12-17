//! Archived projects.
//!
//! An archived project is one this machine no longer works on. Automatic
//! does not sync it, and project lists hide it unless the user asks to see
//! archived projects. Archiving deletes nothing: files already synced into
//! the folder stay, and the MCP service still reads the project.
//!
//! The flag is per machine. It lives only in the registry pointer
//! (`local_archived` in `~/.automatic/projects/<local_key>.json`), so
//! archiving writes nothing into the folder. Every pointer write keeps the
//! stored value (see `core::profile_confirmation`), so only
//! [`set_project_archived`] changes it.

use super::*;

/// Why a sync of an archived project was refused, and how to allow it.
pub fn archived_error(project_name: &str) -> String {
    format!(
        "Project '{}' is archived, so Automatic does not sync it. Unarchive it to sync.",
        project_name
    )
}

/// Whether a parsed registry pointer marks its project archived.
pub(crate) fn pointer_is_archived(pointer: &serde_json::Value) -> bool {
    pointer
        .get("local_archived")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Whether the project with identifier `ident` (a `local_key` or a name) is
/// archived on this machine, as its registry pointer stores it. An unknown
/// project is not archived. A pointer that cannot be parsed is an error, so
/// a damaged entry never lets a sync through.
pub fn is_project_archived(ident: &str) -> Result<bool, String> {
    let Some(entry) = resolve_registry_entry(ident)? else {
        return Ok(false);
    };
    let contents = entry.contents.as_ref().map_err(|e| {
        format!(
            "Could not tell whether project '{}' is archived: {}",
            entry.name, e
        )
    })?;
    Ok(pointer_is_archived(contents))
}

/// Whether `project` is archived. Checks its own flag, then its stored
/// registry pointer, since `project` may have been read before it was
/// archived.
pub fn project_is_archived(project: &Project) -> Result<bool, String> {
    Ok(project.local_archived
        || (!project.local_key.is_empty() && is_project_archived(&project.local_key)?))
}

/// `Ok` when Automatic may sync `project`, or the archived error. Every
/// sync entry point in the engine calls this, so a direct sync from the
/// app, the MCP service or the CLI gets the same refusal.
pub fn ensure_project_syncable(project: &Project) -> Result<(), String> {
    if project_is_archived(project)? {
        return Err(archived_error(&project.name));
    }
    Ok(())
}

/// Archive or unarchive the project with identifier `ident` on this
/// machine. Edits only the registry pointer, so it is allowed while the
/// project is read-only and never touches the folder. Idempotent.
pub fn set_project_archived(ident: &str, archived: bool) -> Result<(), String> {
    if !is_valid_name(ident) {
        return Err("Invalid project name".into());
    }
    let _writes = super::hold_library_writes();
    let entry =
        resolve_registry_entry(ident)?.ok_or_else(|| format!("Project '{}' not found", ident))?;
    let mut value = entry
        .contents
        .clone()
        .map_err(|e| format!("Invalid project registry data for '{}': {}", entry.name, e))?;
    let map = value.as_object_mut().ok_or_else(|| {
        format!("{} does not contain a JSON object", entry.path.display())
    })?;
    if archived {
        map.insert("local_archived".into(), true.into());
    } else {
        map.remove("local_archived");
    }
    let pretty = serde_json::to_string_pretty(&value).map_err(|e| {
        format!(
            "Failed to serialize registry entry for '{}': {}",
            entry.name, e
        )
    })?;
    write_registry_file(&entry.path, &pretty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::with_test_home;
    use std::fs;

    /// Save a keyed project with a Claude agent in `<home>/<name>` and
    /// return its `local_key` and folder.
    fn keyed_project(home: &std::path::Path, name: &str) -> (String, std::path::PathBuf) {
        let dir = home.join(name);
        fs::create_dir_all(&dir).expect("mkdir");
        let mut project = Project {
            name: name.into(),
            directory: dir.display().to_string(),
            agents: vec!["claude".into()],
            ..Default::default()
        };
        prepare_new_project_keys(&mut project).expect("keys");
        save_project(name, &serde_json::to_string(&project).unwrap()).expect("save");
        (project.local_key, dir)
    }

    fn load(ident: &str) -> Project {
        serde_json::from_str(&read_project(ident).expect("read")).expect("parse")
    }

    fn pointer(ident: &str) -> serde_json::Value {
        let path = resolve_registry_entry(ident).unwrap().unwrap().path;
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn archiving_edits_only_the_pointer_and_is_idempotent() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (key, dir) = keyed_project(home.path(), "repo");
            let config_before = fs::read(dir.join(CONFIG_FILE_NAME)).unwrap();
            let state_path = dir.join(".automatic").join("project.json");
            let state_before = fs::read(&state_path).unwrap();

            set_project_archived(&key, true).expect("archive");
            set_project_archived(&key, true).expect("archive again");
            assert!(is_project_archived(&key).unwrap());
            assert_eq!(pointer(&key)["local_archived"], true);
            assert!(load(&key).local_archived);
            assert_eq!(fs::read(dir.join(CONFIG_FILE_NAME)).unwrap(), config_before);
            assert_eq!(fs::read(&state_path).unwrap(), state_before);

            let summary = get_project_summaries()
                .unwrap()
                .into_iter()
                .find(|s| s.local_key == key)
                .unwrap();
            assert!(summary.archived, "the summary reports the archive");

            set_project_archived(&key, false).expect("unarchive");
            set_project_archived(&key, false).expect("unarchive again");
            assert!(!is_project_archived(&key).unwrap());
            assert!(pointer(&key).get("local_archived").is_none());
            let summary = get_project_summaries()
                .unwrap()
                .into_iter()
                .find(|s| s.local_key == key)
                .unwrap();
            assert!(!summary.archived);
        });
    }

    #[test]
    fn a_read_only_project_can_be_archived() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (key, _dir) = keyed_project(home.path(), "repo");
            set_project_read_only(&key, true).expect("read only");
            set_project_archived(&key, true).expect("archive");
            assert!(is_project_archived(&key).unwrap());
            assert!(is_project_read_only(&key).unwrap(), "read-only mode is kept");
        });
    }

    #[test]
    fn save_and_pointer_writes_keep_the_stored_flag() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (key, dir) = keyed_project(home.path(), "repo");
            // Read before another process archives it.
            let stale = load(&key);
            set_project_archived(&key, true).expect("archive");

            let mut edited = stale.clone();
            edited.description = "edited".into();
            save_project(&key, &serde_json::to_string(&edited).unwrap()).expect("save");
            assert!(is_project_archived(&key).unwrap(), "a save cannot unarchive it");
            assert_eq!(load(&key).description, "edited");
            let config: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(dir.join(CONFIG_FILE_NAME)).unwrap())
                    .unwrap();
            assert!(config.get("local_archived").is_none(), "never written to the folder");

            let entry = resolve_registry_entry(&key).unwrap().unwrap();
            write_registry_pointer(&entry.path, &stale).expect("stale pointer write");
            assert!(is_project_archived(&key).unwrap(), "a stale pointer write keeps it");

            set_project_archived(&key, false).expect("unarchive");
            let mut claims = load(&key);
            claims.local_archived = true;
            save_project(&key, &serde_json::to_string(&claims).unwrap()).expect("save");
            assert!(!is_project_archived(&key).unwrap(), "a save cannot archive it");

            rename_project(&key, "renamed").expect("rename");
            set_project_archived(&key, true).expect("archive");
            rename_project(&key, "again").expect("rename again");
            assert!(is_project_archived(&key).unwrap(), "a rename keeps it");
        });
    }

    #[test]
    fn a_new_project_never_starts_archived_from_its_data() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let dir = home.path().join("fresh");
            fs::create_dir_all(&dir).expect("mkdir");
            let mut project = Project {
                name: "fresh".into(),
                directory: dir.display().to_string(),
                local_archived: true,
                ..Default::default()
            };
            prepare_new_project_keys(&mut project).expect("keys");
            save_project("fresh", &serde_json::to_string(&project).unwrap()).expect("save");
            assert!(!is_project_archived(&project.local_key).unwrap());
        });
    }

    #[test]
    fn a_direct_sync_of_an_archived_project_is_refused() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (key, dir) = keyed_project(home.path(), "repo");
            set_project_archived(&key, true).expect("archive");
            let before: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();

            let err = crate::sync::sync_project(&load(&key)).expect_err("engine sync refused");
            assert!(err.contains("is archived"), "{}", err);
            let mut project = load(&key);
            let err = crate::sync::sync_project_without_autodetect(&mut project)
                .expect_err("sync without autodetect refused");
            assert!(err.contains("is archived"), "{}", err);
            let err = crate::commands::sync_project(&key).expect_err("command refused");
            assert_eq!(err, archived_error("repo"));

            // A project read before it was archived hits the stored flag.
            let mut stale = load(&key);
            stale.local_archived = false;
            assert!(ensure_project_syncable(&stale).is_err());

            let after: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
            assert_eq!(before, after, "nothing was written into the folder");

            set_project_archived(&key, false).expect("unarchive");
            crate::commands::sync_project(&key).expect("an unarchived project syncs");
        });
    }

    #[test]
    fn a_damaged_pointer_is_not_treated_as_syncable() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (key, _dir) = keyed_project(home.path(), "repo");
            let path = resolve_registry_entry(&key).unwrap().unwrap().path;
            fs::write(&path, "{ not json").expect("damage");
            let err = is_project_archived(&key).expect_err("a damaged pointer is an error");
            assert!(err.contains("Could not tell whether project"), "{}", err);
            let stale = Project {
                name: "repo".into(),
                local_key: key.clone(),
                ..Default::default()
            };
            assert!(ensure_project_syncable(&stale).is_err());
        });
    }
}
