//! System notifications for the desktop app.
//!
//! On macOS, a bundled app posts through `UNUserNotificationCenter`. That
//! path asks the user for permission, and it reports when macOS blocks
//! Automatic. The notification plugin cannot do either: on macOS it drops the
//! result of every send, and on desktop it always reports permission as
//! granted. Unbundled builds, such as `tauri dev`, and other platforms keep
//! using the plugin.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Whether macOS lets Automatic show notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// macOS has not asked the user yet. The first alert shows the prompt.
    NotAsked,
    /// Alerts may show.
    Allowed,
    /// macOS blocks alerts from Automatic until the user allows them in System Settings.
    Denied,
    /// This build cannot ask macOS: it is not on macOS, or it is not a bundled app.
    Unavailable,
}

/// Maps the raw `UNAuthorizationStatus` value. Values 2 to 4 are the
/// authorized, provisional and ephemeral states, which all let alerts show.
pub fn permission_from_status(raw: isize) -> Result<Permission, String> {
    match raw {
        0 => Ok(Permission::NotAsked),
        1 => Ok(Permission::Denied),
        2..=4 => Ok(Permission::Allowed),
        other => Err(format!("macOS reported an unknown notification permission ({})", other)),
    }
}

/// Whether Automatic is the active app. macOS does not show a banner for the
/// active app, so a caller should not post one then.
pub fn app_is_active() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::app_is_active()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Reads the permission macOS gives Automatic. Waits for macOS to answer, so
/// call it from a blocking thread.
pub fn permission() -> Result<Permission, String> {
    #[cfg(target_os = "macos")]
    {
        if macos::bundled() {
            return macos::permission();
        }
    }
    Ok(Permission::Unavailable)
}

/// Shows one notification. `id` must be unique for each alert, so that a
/// later alert does not replace one still on screen.
///
/// On macOS, an alert that has not been asked for yet starts the prompt and
/// shows once the user allows it. The call returns before the answer.
pub fn post(app: &AppHandle, id: &str, title: &str, body: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if macos::bundled() {
            return macos::post(id, title, body);
        }
    }
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| format!("the system refused the notification: {}", e))
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ptr::NonNull;
    use std::sync::mpsc;
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotificationRequest,
        UNNotificationSettings, UNUserNotificationCenter,
    };

    use super::{permission_from_status, Permission};

    /// Longest wait for macOS to answer a settings read. macOS answers in
    /// milliseconds, so this only stops a call that never returns from
    /// holding its thread.
    const ANSWER_WAIT: Duration = Duration::from_secs(10);

    /// Says what the user can do when macOS blocks the alert.
    const DENIED: &str = "macOS does not allow notifications from Automatic. Turn them on in System Settings > Notifications.";

    /// Whether this process is a bundled app. Only a bundled app has a
    /// notification center. Calling it from anything else raises an
    /// Objective-C exception, which Rust cannot catch, so check first.
    pub fn bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    pub fn permission() -> Result<Permission, String> {
        permission_from_status(status()?.0)
    }

    pub fn app_is_active() -> bool {
        NSRunningApplication::currentApplication().isActive()
    }

    pub fn post(id: &str, title: &str, body: &str) -> Result<(), String> {
        match permission()? {
            Permission::Allowed => {
                deliver(id, title, body);
                Ok(())
            }
            Permission::NotAsked => {
                ask(id, title, body);
                Ok(())
            }
            Permission::Denied => Err(DENIED.into()),
            Permission::Unavailable => Err("macOS notifications are not available in this build".into()),
        }
    }

    /// Reads the raw authorization status. Waits for the completion handler,
    /// which macOS runs on its own queue.
    fn status() -> Result<UNAuthorizationStatus, String> {
        let (answer, received) = mpsc::channel();
        let settings_read = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
            // The settings object is only valid for the length of this call.
            let status = unsafe { settings.as_ref() }.authorizationStatus();
            let _ = answer.send(status);
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationSettingsWithCompletionHandler(&settings_read);
        received
            .recv_timeout(ANSWER_WAIT)
            .map_err(|e| format!("macOS did not report the notification permission: {}", e))
    }

    /// Starts the permission prompt. Shows the alert if the user allows it.
    fn ask(id: &str, title: &str, body: &str) {
        let (id, title, body) = (id.to_string(), title.to_string(), body.to_string());
        let answer = RcBlock::new(move |granted: Bool, error: *mut NSError| {
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("[automatic] macOS did not answer the notification prompt: {}", error.localizedDescription());
            } else if granted.as_bool() {
                deliver(&id, &title, &body);
            }
        });
        UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &answer,
        );
    }

    /// Adds the alert to the notification center. macOS reports a refusal in
    /// the completion handler, which logs it.
    fn deliver(id: &str, title: &str, body: &str) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(id),
            &content,
            None,
        );
        let delivered = RcBlock::new(|error: *mut NSError| {
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("[automatic] macOS refused a notification: {}", error.localizedDescription());
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, Some(&delivered));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_each_macos_status_to_a_permission() {
        assert_eq!(permission_from_status(0), Ok(Permission::NotAsked));
        assert_eq!(permission_from_status(1), Ok(Permission::Denied));
        assert_eq!(permission_from_status(2), Ok(Permission::Allowed));
        assert_eq!(permission_from_status(3), Ok(Permission::Allowed));
        assert_eq!(permission_from_status(4), Ok(Permission::Allowed));
    }

    #[test]
    fn an_unknown_status_is_an_error_not_a_guess() {
        assert!(permission_from_status(9).is_err());
        assert!(permission_from_status(-1).is_err());
    }

    /// The test binary is not a bundled app. The check must answer without
    /// touching the notification center, which would abort the test run.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_unbundled_process_reports_unavailable() {
        assert_eq!(permission(), Ok(Permission::Unavailable));
    }

    /// Alerts are posted from blocking worker threads, not the main thread,
    /// so the active-app check must answer from one.
    #[test]
    fn the_active_app_check_answers_off_the_main_thread() {
        assert!(std::thread::spawn(app_is_active).join().is_ok());
    }
}
