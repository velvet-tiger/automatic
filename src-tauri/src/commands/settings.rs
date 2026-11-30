use crate::agent;
use crate::core;

// ── Settings ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn read_settings() -> Result<core::Settings, String> {
    core::read_settings()
}

/// Write the settings the Settings page edits. `core::write_settings` keeps
/// the stored writable-folders choices, which change only through their own
/// commands.
///
/// A change to the rules folder default re-syncs the projects that follow
/// it, so their instruction files and `.automatic/rules/` match at once.
#[tauri::command]
pub fn write_settings(settings: core::Settings) -> Result<(), String> {
    // Unreadable settings count as changed: a re-sync is safe to repeat.
    let previous_default = core::read_settings()
        .ok()
        .map(|current| current.rules_folder_default);
    let new_default = settings.rules_folder_default;
    core::write_settings(&settings)?;
    if previous_default != Some(new_default) {
        crate::commands::project_sweeps::queue_sweep(
            Some("settings:rules_folder_default".to_string()),
            "rules folder default".to_string(),
            crate::commands::projects::sync_projects_following_rules_folder_default,
        );
    }
    Ok(())
}

#[tauri::command]
pub fn reset_settings() -> Result<(), String> {
    core::reset_settings()
}

#[tauri::command(async)]
pub fn reinstall_defaults() -> Result<(), String> {
    let label = "reinstalled defaults".to_string();
    crate::commands::project_sweeps::run_sweep_and_wait(label, |progress| {
        core::reinstall_defaults()?;
        // Bundled skills/rules/instructions/subagents were just force-overwritten
        // in the library. Propagate them to every configured project so the update
        // never surfaces as drift.
        crate::commands::projects::resync_all_projects(progress);
        Ok(())
    })
}

#[tauri::command]
pub fn erase_app_data() -> Result<core::ClearedCustomGateway, String> {
    core::erase_app_data()
}

#[tauri::command]
pub fn dismiss_welcome() -> Result<(), String> {
    core::dismiss_welcome()
}

#[tauri::command]
pub fn clear_opencode_cache() -> Result<agent::ClearCacheResult, String> {
    agent::clear_opencode_cache()
}

#[tauri::command]
pub fn clean_opencode_snapshots() -> Result<agent::CleanSnapshotsResult, String> {
    agent::clean_opencode_snapshots()
}
