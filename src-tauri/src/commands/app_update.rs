use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

use crate::core::app_update::{self, AnnouncedUpdate};

/// Sent when a newer version is found, before its download starts, so the
/// UI can show which version is downloading.
const UPDATE_FOUND_EVENT: &str = "app-update-found";

/// A newer version from the update feed.
#[derive(Debug, Clone, Serialize)]
pub struct AppUpdateInfo {
    /// The announced version.
    pub version: String,
    /// The release notes from the feed, if any.
    pub notes: Option<String>,
}

/// Checks for a newer app version and, if there is one, downloads, checks
/// and installs it (VEL-745). Returns `None` when the app is up to date.
///
/// The plugin checks the Ed25519 signature while downloading. The app's own
/// checks (signed version, ML-DSA-65 bundle) run before `install`, and a
/// failed check means `install` is never called. Emits `app-update-found`
/// with an `AppUpdateInfo` once a newer version is found. The webview has no
/// updater permission, so this command is the only way to install.
///
/// On Windows a successful install starts the installer and exits the app.
/// On macOS and Linux the user restarts to finish (`restart_app`).
#[tauri::command]
pub async fn install_app_update(app: AppHandle) -> Result<Option<AppUpdateInfo>, String> {
    let updater = app
        .updater()
        .map_err(|e| format!("Could not start the updater: {}", e))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("Could not check for updates: {}", e))?
    else {
        return Ok(None);
    };

    let info = AppUpdateInfo {
        version: update.version.clone(),
        notes: update.body.clone(),
    };
    if let Err(e) = app.emit(UPDATE_FOUND_EVENT, info.clone()) {
        // The download still runs. The UI shows the version when it ends.
        eprintln!("[app-update] could not emit {}: {}", UPDATE_FOUND_EVENT, e);
    }

    let package = update
        .download(|_chunk, _total| {}, || {})
        .await
        .map_err(|e| format!("Could not download version {}: {}", update.version, e))?;

    let announced = AnnouncedUpdate {
        version: &update.version,
        download_url: update.download_url.as_str(),
        signature: &update.signature,
        raw_json: &update.raw_json,
    };
    app_update::verify_then_install(&announced, &package, app_update::updater_keys()?, |bytes| {
        update.install(bytes).map_err(|e| e.to_string())
    })
    .map_err(|e| format!("Version {} was not installed: {}", update.version, e))?;

    Ok(Some(info))
}
