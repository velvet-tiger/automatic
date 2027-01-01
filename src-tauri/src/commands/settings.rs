use crate::agent;
use crate::core;

// ── Settings ─────────────────────────────────────────────────────────────────

#[tauri::command]
pub fn read_settings() -> Result<core::Settings, String> {
    core::read_settings()
}

/// Write the settings the Settings page edits, as [`save_page_settings`]
/// does. Turning agent sessions on goes on with the saved merge queues, and
/// the user's queues give turns again. They stop by themselves when it is
/// turned off.
#[tauri::command]
pub fn write_settings(app: tauri::AppHandle, settings: core::Settings) -> Result<(), String> {
    if save_page_settings(&settings)?.sessions_turned_on {
        tauri::async_runtime::spawn(async move {
            crate::commands::turn_on_turn_queues(&app).await;
            crate::commands::resume_merge_queues(&app).await;
        });
    }
    Ok(())
}

/// What a save of the Settings page changed that the app must act on.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PageSettingsChange {
    /// Agent sessions were off, or could not be read, and are on now.
    pub(crate) sessions_turned_on: bool,
}

/// Save the settings the Settings page edits. `core::write_settings` keeps
/// the stored writable-folders choices, which change only through their own
/// commands.
///
/// A change to the rules folder default re-syncs the projects that follow
/// it, so their instruction files and `.automatic/rules/` match at once.
pub(crate) fn save_page_settings(settings: &core::Settings) -> Result<PageSettingsChange, String> {
    // Unreadable settings count as changed: a re-sync is safe to repeat, and
    // so is resuming the merge queues.
    let previous = core::read_settings().ok();
    let previous_default = previous.as_ref().map(|current| current.rules_folder_default);
    let sessions_turned_on = settings.agent_sessions_enabled && !previous.is_some_and(|current| current.agent_sessions_enabled);
    let new_default = settings.rules_folder_default;
    core::write_settings(settings)?;
    if previous_default != Some(new_default) {
        crate::commands::project_sweeps::queue_sweep(
            Some("settings:rules_folder_default".to_string()),
            "rules folder default".to_string(),
            crate::commands::projects::sync_projects_following_rules_folder_default,
        );
    }
    Ok(PageSettingsChange { sessions_turned_on })
}

#[tauri::command]
pub fn reset_settings() -> Result<(), String> {
    core::reset_settings()
}

#[tauri::command(async)]
pub fn reinstall_defaults() -> Result<(), String> {
    let label = "reinstalled defaults".to_string();
    crate::commands::project_sweeps::run_sweep_and_wait(label, |progress| {
        // What was installed before a failure is in use, so projects follow it.
        let installed = core::reinstall_defaults();
        // First, because it can change which items projects list.
        crate::commands::follow_active_integrations(progress);
        // Bundled skills/rules/instructions/subagents were just force-overwritten
        // in the library. Propagate them to every configured project so the update
        // never surfaces as drift.
        crate::commands::projects::resync_all_projects(progress);
        installed
    })
}

#[tauri::command]
pub fn erase_app_data() -> Result<core::ClearedCustomGateway, String> {
    let _changed = super::integrations::IntegrationsChanged::on_finish();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_turning_agent_sessions_on_resumes_the_merge_queues() {
        let home = tempfile::tempdir().unwrap();
        core::with_test_home(home.path().to_path_buf(), || {
            let on = core::Settings { agent_sessions_enabled: true, ..Default::default() };
            let turned_on = |settings: &core::Settings| save_page_settings(settings).unwrap().sessions_turned_on;
            assert!(!turned_on(&core::Settings::default()));
            assert!(turned_on(&on));
            assert!(!turned_on(&on), "it was on already");
            assert!(!turned_on(&core::Settings::default()));
        });
    }
}
