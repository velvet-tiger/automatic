// ── Agent CLI update commands ────────────────────────────────────────────────
//
// Thin wrappers over `crate::agent_sessions::cli_updates`. Each change of the
// update state also reaches every window as `agent-cli-updates-changed`, with
// the same `CliUpdates` these commands return.

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::agent_sessions::cli_updates::{self, CliUpdateCache, CliUpdates, CLI_UPDATES_CHANGED};
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::AgentKind;

/// The cached state with the saved auto-update setting.
fn snapshot(cache: &CliUpdateCache) -> Result<CliUpdates, String> {
    let settings = crate::core::read_settings()?;
    Ok(cache.snapshot(settings.auto_update_agent_clis))
}

/// Send the current state to every window. A failure to read settings or
/// to emit is logged: the windows read the state again when they open.
fn announce(app: &AppHandle, cache: &CliUpdateCache) {
    match snapshot(cache) {
        Ok(state) => {
            if let Err(e) = app.emit(CLI_UPDATES_CHANGED, state) {
                eprintln!("[automatic] could not send the agent CLI update state: {}", e);
            }
        }
        Err(e) => eprintln!("[automatic] could not read settings for the agent CLI update state: {}", e),
    }
}

/// A `notify` for the engine that announces the state of `app`'s cache.
fn notifier(app: AppHandle) -> Arc<dyn Fn() + Send + Sync> {
    Arc::new(move || {
        let cache = app.state::<CliUpdateCache>();
        announce(&app, cache.inner());
    })
}

/// Start the background check-and-update loop. See
/// [`cli_updates::run_background`]. Call once, at app start.
pub fn start_cli_update_loop(app: AppHandle) {
    let cache = app.state::<CliUpdateCache>().inner().clone();
    let registry = app.state::<SessionRegistry>().inner().clone();
    let notify = notifier(app);
    tauri::async_runtime::spawn(async move {
        cli_updates::run_background(cache, move || registry.busy_kinds(), notify).await;
    });
}

/// The last versions read and each CLI's update state. Runs no check.
#[tauri::command]
pub fn get_cli_updates(cache: State<'_, CliUpdateCache>) -> Result<CliUpdates, String> {
    snapshot(cache.inner())
}

/// Read the installed and latest versions now, and return the new state.
#[tauri::command]
pub async fn check_cli_updates(app: AppHandle, cache: State<'_, CliUpdateCache>) -> Result<CliUpdates, String> {
    let cache = cache.inner().clone();
    cli_updates::check(&cache, false).await?;
    announce(&app, &cache);
    snapshot(&cache)
}

/// Update `agent`'s CLI now, and return the new state. A failed update is
/// in the returned state, not an error. Refused while it already updates.
#[tauri::command]
pub async fn update_agent_cli(app: AppHandle, cache: State<'_, CliUpdateCache>, agent: String) -> Result<CliUpdates, String> {
    let kind = AgentKind::parse(&agent)?;
    let cache = cache.inner().clone();
    let notify = notifier(app);
    cli_updates::update(&cache, kind, &*notify).await?;
    snapshot(&cache)
}

/// Update every CLI with a newer version, one after another, and return
/// the new state. Each failure is in the returned state.
#[tauri::command]
pub async fn update_all_agent_clis(app: AppHandle, cache: State<'_, CliUpdateCache>) -> Result<CliUpdates, String> {
    let cache = cache.inner().clone();
    let notify = notifier(app);
    for kind in cache.pending() {
        // Another window or the background loop may have started it since.
        if let Err(e) = cli_updates::update(&cache, kind, &*notify).await {
            eprintln!("[automatic] agent CLI update skipped: {}", e);
        }
    }
    snapshot(&cache)
}

/// Save whether Automatic updates the agent CLIs by itself. Nothing else
/// changes.
#[tauri::command]
pub fn set_auto_update_agent_clis(app: AppHandle, cache: State<'_, CliUpdateCache>, enabled: bool) -> Result<(), String> {
    crate::core::update_settings(crate::core::SettingsRead::Strict, |settings| crate::core::Settings {
        auto_update_agent_clis: enabled,
        ..settings
    })?;
    announce(&app, cache.inner());
    Ok(())
}
