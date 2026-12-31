use std::path::{Path, PathBuf};

use super::types::{DevServerStatus, LogLine, PackageManager, ScriptSuggestion, ServerConfig};
use super::{detect, process, registry, suggestions, Checkout};
use crate::node_runtime::{self, NodeSelection};

fn resolve_dir(project_dir: &str, subdirectory: Option<&str>) -> PathBuf {
    match subdirectory {
        Some(sub) if !sub.trim().is_empty() => Path::new(project_dir).join(sub),
        _ => Path::new(project_dir).to_path_buf(),
    }
}

/// Show each status by project name and fill its `local_key`, reading the
/// registry once per call. Dev servers are keyed by `local_key` (stage 3b
/// step 2); a legacy status tagged with a name keeps it, and one no project
/// claims is unchanged with no key.
fn with_local_keys(mut statuses: Vec<DevServerStatus>) -> Result<Vec<DevServerStatus>, String> {
    let index = crate::core::ProjectKeyIndex::load()?;
    for status in &mut statuses {
        let (name, local_key) = index.display_checkout_row(&status.project);
        status.project = name;
        status.local_key = local_key;
    }
    Ok(statuses)
}

fn with_local_key(status: DevServerStatus) -> Result<DevServerStatus, String> {
    with_local_keys(vec![status])?
        .pop()
        .ok_or_else(|| "Dev server status vanished while its key was looked up".to_string())
}

pub(crate) fn project_directory(project: &str) -> Result<String, String> {
    let raw = crate::core::read_project(project)?;
    let parsed: crate::core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Corrupt project '{}': {}", project, e))?;
    Ok(parsed.directory)
}

// ── Config CRUD ──────────────────────────────────────────────────────────────
//
// Each command resolves its `project` identifier to the checkout's
// `local_key` with `project_store_local_key`; an unregistered identifier
// passes through unchanged, so an orphaned config stays reachable.

#[tauri::command]
pub fn list_dev_server_configs(project: String) -> Result<Vec<ServerConfig>, String> {
    let project = crate::core::project_store_local_key(&project)?;
    registry::list_configs(&project)
}

#[tauri::command]
pub fn save_dev_server_config(project: String, config: ServerConfig) -> Result<ServerConfig, String> {
    let project = crate::core::project_store_local_key(&project)?;
    registry::save_config(&project, config)
}

#[tauri::command]
pub fn delete_dev_server_config(project: String, id: String) -> Result<(), String> {
    let project = crate::core::project_store_local_key(&project)?;
    process::forget(&id)?;
    registry::delete_config(&project, &id)
}

// ── Detection ────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn detect_dev_server_package_manager(
    project_dir: String,
    subdirectory: Option<String>,
) -> Result<Option<PackageManager>, String> {
    let dir = resolve_dir(&project_dir, subdirectory.as_deref());
    Ok(detect::detect_package_manager(&dir))
}

/// What `package_manager` can run in the folder. Always empty for a custom
/// command, which must only ever come from the user.
#[tauri::command]
pub fn list_dev_server_scripts(
    project_dir: String,
    subdirectory: Option<String>,
    package_manager: PackageManager,
) -> Result<Vec<ScriptSuggestion>, String> {
    let dir = resolve_dir(&project_dir, subdirectory.as_deref());
    suggestions::list_suggestions(&dir, package_manager)
}

// ── Process control ────────────────────────────────────────────────────────

/// `process::start` watches the new server's output for a few seconds and
/// blocks while it does. Tauri runs plain commands on the main thread, so
/// the work is moved to a blocking task to keep the window responsive.
#[tauri::command]
pub async fn start_dev_server(project: String, id: String) -> Result<DevServerStatus, String> {
    let project = crate::core::project_store_local_key(&project)?;
    tokio::task::spawn_blocking(move || {
        let config = registry::find_config(&project, &id)?;
        start_in(&project, &config, Checkout::from(project_directory(&project)?.as_str()))
    })
    .await
    .map_err(|e| format!("start_dev_server task join error: {e}"))?
}

/// Stop a server and start it again in the checkout it ran in, so one an
/// agent started in its worktree stays there. When that worktree is gone,
/// it starts in the project folder.
#[tauri::command]
pub async fn restart_dev_server(project: String, id: String) -> Result<DevServerStatus, String> {
    let project = crate::core::project_store_local_key(&project)?;
    tokio::task::spawn_blocking(move || {
        let config = registry::find_config(&project, &id)?;
        let checkout = match process::checkout_of(&id).filter(|checkout| checkout.root().is_dir()) {
            Some(checkout) => checkout,
            None => Checkout::from(project_directory(&project)?.as_str()),
        };
        process::stop(&id)?;
        start_in(&project, &config, checkout)
    })
    .await
    .map_err(|e| format!("restart_dev_server task join error: {e}"))?
}

/// Start `config`, a server of the project with the store key `project`, in
/// `checkout`. Blocks for a few seconds, see [`process::start`].
pub(crate) fn start_in(project: &str, config: &ServerConfig, checkout: Checkout) -> Result<DevServerStatus, String> {
    let node = select_node(&checkout, config)?;
    with_local_key(process::start(project, checkout, config, &node)?)
}

/// The Node to run a server with. Only consults nvm when the user has turned
/// on Settings → App → "Use nvm for Dev Servers".
///
/// Settings that cannot be read count as nvm off, so a damaged settings file
/// does not stop servers from starting. The app's banner reports the file.
fn select_node(checkout: &Checkout, config: &ServerConfig) -> Result<NodeSelection, String> {
    let nvm_enabled = match crate::core::read_settings() {
        Ok(settings) => settings.nvm_enabled,
        Err(e) => {
            eprintln!("[automatic] dev servers run without nvm: {}", e);
            false
        }
    };
    if !nvm_enabled || checkout.root().as_os_str().is_empty() {
        return Ok(NodeSelection::NotRequested);
    }
    let working_dir = checkout.folder_for(&config.subdirectory)?;
    let selected = node_runtime::default_nvm_dir()
        .ok_or_else(|| {
            "Could not find the home directory to locate nvm. Set NVM_DIR before starting Automatic.".to_string()
        })
        .and_then(|nvm_dir| node_runtime::select_node(&working_dir, checkout.root(), &nvm_dir));
    node_for_runner(config.package_manager, selected)
}

/// Let a runner that does not use Node itself start when no Node could be
/// selected. The reason goes in its log, since a make target may still run
/// npm. Runners that need Node keep the error.
fn node_for_runner(
    package_manager: PackageManager,
    selected: Result<NodeSelection, String>,
) -> Result<NodeSelection, String> {
    match selected {
        Err(reason) if !package_manager.needs_node() => Ok(NodeSelection::Unavailable(reason)),
        selected => selected,
    }
}

#[tauri::command]
pub fn stop_dev_server(id: String) -> Result<DevServerStatus, String> {
    with_local_key(process::stop(&id)?)
}

/// Statuses for one project's configured servers, or (when `project` is
/// omitted) across every project that has any server configured — used by
/// the global Tools "Servers" view.
#[tauri::command]
pub fn list_dev_server_statuses(project: Option<String>) -> Result<Vec<DevServerStatus>, String> {
    match project {
        Some(project) => {
            let keys = crate::core::project_store_keys(&project)?;
            let configs = registry::list_configs(&keys.local_key)?;
            with_local_keys(process::list_statuses(&keys.local_key, &[keys.name.as_str()], &configs))
        }
        None => with_local_keys(process::list_all_statuses()?),
    }
}

#[tauri::command]
pub fn get_dev_server_log(id: String) -> Result<Vec<LogLine>, String> {
    Ok(process::get_log(&id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::dev_servers::types::PackageManager;

    fn sample() -> ServerConfig {
        ServerConfig {
            id: String::new(),
            name: "web".into(),
            package_manager: PackageManager::Npm,
            script: "dev".into(),
            subdirectory: String::new(),
            port: Some(3000),
            created_at: String::new(),
        }
    }

    /// A private Automatic home with one registered project, `site`.
    /// Passes the project's `local_key`.
    fn with_site(test: impl FnOnce(&str)) {
        let home = tempfile::tempdir().expect("temp home");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let mut project = crate::core::Project {
                name: "site".into(),
                ..Default::default()
            };
            crate::core::fill_missing_project_keys(&mut project);
            crate::core::save_project("site", &serde_json::to_string(&project).unwrap())
                .expect("save project");
            test(&project.local_key);
        });
    }

    #[test]
    fn a_missing_node_blocks_only_runners_that_need_it() {
        let missing = || Err("no Node 99".to_string());
        for pm in [
            PackageManager::Npm,
            PackageManager::Pnpm,
            PackageManager::Yarn,
            PackageManager::Bun,
            PackageManager::Command,
        ] {
            assert_eq!(node_for_runner(pm, missing()), missing(), "{pm:?}");
        }
        for pm in [
            PackageManager::Deno,
            PackageManager::Make,
            PackageManager::Just,
            PackageManager::Task,
            PackageManager::Composer,
            PackageManager::Cargo,
            PackageManager::Uv,
            PackageManager::Poetry,
        ] {
            let node = node_for_runner(pm, missing()).expect("runner starts without Node");
            assert!(node.describe().unwrap().contains("no Node 99"), "{pm:?}");
        }
    }

    /// The rule must hold for the function that `start_dev_server` calls,
    /// and not only for the helper above.
    #[test]
    fn selecting_a_node_nvm_does_not_have_stops_npm_but_not_make() {
        let home = tempfile::tempdir().expect("temp home");
        let project = tempfile::tempdir().expect("temp project");
        std::fs::write(project.path().join(".nvmrc"), "9999\n").unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let mut settings = crate::core::read_settings().unwrap();
            settings.nvm_enabled = true;
            crate::core::write_settings(&settings).unwrap();

            let dir = &Checkout::from(project.path().to_str().unwrap());
            let make = ServerConfig { package_manager: PackageManager::Make, ..sample() };
            assert!(matches!(select_node(dir, &make), Ok(NodeSelection::Unavailable(_))));
            assert!(select_node(dir, &sample()).is_err());
        });
    }

    #[test]
    fn a_selected_node_is_kept_for_every_runner() {
        let selected = NodeSelection::Nvm(node_runtime::NvmNode {
            version: semver::Version::new(24, 0, 0),
            bin_dir: PathBuf::from("/nvm/bin"),
            request: node_runtime::VersionRequest { file: PathBuf::from(".nvmrc"), spec: "24".into() },
        });
        assert_eq!(node_for_runner(PackageManager::Make, Ok(selected.clone())), Ok(selected));
    }

    #[test]
    fn config_saved_by_name_or_key_lands_under_the_key() {
        with_site(|key| {
            save_dev_server_config(key.to_string(), sample()).expect("save by key");
            save_dev_server_config("site".to_string(), sample()).expect("save by name");
            assert_eq!(registry::list_configs(key).unwrap().len(), 2);
            assert!(registry::list_configs("site").unwrap().is_empty());
            assert_eq!(list_dev_server_configs("site".to_string()).unwrap().len(), 2);
        });
    }

    #[test]
    fn statuses_show_the_name_and_key_and_orphans_carry_none() {
        with_site(|key| {
            registry::save_config(key, sample()).unwrap();
            let by_name = list_dev_server_statuses(Some("site".into())).expect("by name");
            assert_eq!(by_name.len(), 1);
            assert_eq!(by_name[0].project, "site", "the key is shown as the name");
            assert_eq!(by_name[0].local_key.as_deref(), Some(key));

            let all = list_dev_server_statuses(None).expect("all");
            assert_eq!(all.len(), 1, "a keyed config is live, not an orphan");
            assert_eq!(all[0].project, "site");

            registry::save_config("ghost", sample()).unwrap();
            let ghost = list_dev_server_statuses(Some("ghost".into())).expect("orphan");
            assert_eq!(ghost.len(), 1);
            assert_eq!(ghost[0].project, "ghost", "an unknown project passes through");
            assert_eq!(ghost[0].local_key, None);
        });
    }
}
