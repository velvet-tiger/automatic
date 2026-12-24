use serde::Serialize;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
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
    let exiting = app.clone();
    let updater = app
        .updater_builder()
        // Windows only: the installer ends the process with no exit event.
        // This replaces the plugin's own hook, which only cleans up.
        .on_before_exit(move || {
            crate::end_agent_processes(&exiting);
            exiting.cleanup_before_exit();
        })
        .build()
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

    let candidates = plugin_platform_candidates()?;
    let announced = AnnouncedUpdate {
        version: &update.version,
        download_url: update.download_url.as_str(),
        signature: &update.signature,
        raw_json: &update.raw_json,
        platform_candidates: &candidates,
    };
    app_update::verify_then_install(&announced, &package, app_update::updater_keys()?, |bytes| {
        update.install(bytes).map_err(|e| e.to_string())
    })
    .map_err(|e| format!("Version {} was not installed: {}", update.version, e))?;

    Ok(Some(info))
}

/// The `platforms` keys the updater plugin tries for this build, in its
/// order. Mirrors the plugin's `get_urls` and `installer_for_bundle_type`
/// (tauri-plugin-updater 2.14), so the ML-DSA check looks up the same key
/// the plugin downloaded from. Recheck both when the plugin is upgraded.
fn plugin_platform_candidates() -> Result<Vec<String>, String> {
    let os_arch = tauri_plugin_updater::target()
        .ok_or_else(|| "This platform has no app update target.".to_string())?;
    let installer = match bundle_type() {
        Some(BundleType::Deb) => Some("deb"),
        Some(BundleType::Rpm) => Some("rpm"),
        Some(BundleType::AppImage) => Some("appimage"),
        Some(BundleType::Msi) => Some("msi"),
        Some(BundleType::Nsis) => Some("nsis"),
        // The plugin also maps a DMG install to `app`.
        Some(BundleType::App) => Some("app"),
        _ => None,
    };
    Ok(app_update::platform_candidates(&os_arch, installer))
}
