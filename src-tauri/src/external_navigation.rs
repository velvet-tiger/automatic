//! Keeps web pages out of the app's window.
//!
//! Links in the interface open in the system browser through their click
//! handlers. The webview's own right-click menu ("Open Link") skips those
//! handlers. It loads the page over the app, or asks for a new window when
//! the link has `target="_blank"`. Tauri reports the two separately, so
//! [`init`] guards page loads and [`open_main_window`] guards new windows.
//! Both hand web links to the browser.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::webview::{NewWindowResponse, WebviewWindowBuilder};
use tauri::{AppHandle, Manager, Runtime, Url};
use tauri_plugin_opener::OpenerExt;

use crate::window_fit::MAIN_WINDOW;

/// What to do with a page load the webview asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Navigation {
    /// The app's own page: load it in the window.
    Stay,
    /// A web or mail link: open it in the browser or mail client.
    OpenOutside,
    /// Anything else, such as `file:`: do nothing.
    Refuse,
}

/// Decides where `url` may load. `dev_url` is the dev server the app's own
/// pages come from, and is `None` in a built app. The schemes that open
/// outside match `ALLOWED_SCHEMES` in `src/lib/externalLinks.ts`.
fn decide(url: &Url, dev_url: Option<&Url>) -> Navigation {
    if is_app_page(url, dev_url) {
        return Navigation::Stay;
    }
    match url.scheme() {
        "http" | "https" | "mailto" => Navigation::OpenOutside,
        _ => Navigation::Refuse,
    }
}

/// Whether `url` is served by the app itself. The dev server is compared by
/// origin, port included, because users open other localhost servers.
fn is_app_page(url: &Url, dev_url: Option<&Url>) -> bool {
    if dev_url.is_some_and(|dev| dev.origin() == url.origin()) {
        return true;
    }
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        // Windows serves the app's own pages from this host.
        "http" | "https" => cfg!(windows) && url.host_str() == Some("tauri.localhost"),
        "about" => url.path() == "blank",
        _ => false,
    }
}

/// Applies [`decide`] to `url`, opening it outside when it belongs there.
/// Returns whether it is one of the app's own pages.
fn guard<R: Runtime>(app: &AppHandle<R>, url: &Url) -> bool {
    let dev_url = if tauri::is_dev() {
        app.config().build.dev_url.as_ref()
    } else {
        None
    };
    match decide(url, dev_url) {
        Navigation::Stay => true,
        Navigation::OpenOutside => {
            open_outside(app.clone(), url.clone());
            false
        }
        Navigation::Refuse => {
            eprintln!("[automatic] refused to open a {}: link", url.scheme());
            false
        }
    }
}

/// Opens `url` in the browser or mail client from its own thread. The
/// webview asks on the main thread while Tauri holds its plugin lock, and
/// the system opener can block until the browser has started.
fn open_outside<R: Runtime>(app: AppHandle<R>, url: Url) {
    let spawned = std::thread::Builder::new()
        .name("open-link".into())
        .spawn(move || {
            if let Err(e) = app.opener().open_url(url.as_str(), None::<&str>) {
                eprintln!("[automatic] could not open {url} outside the app: {e}");
            }
        });
    if let Err(e) = spawned {
        eprintln!("[automatic] could not start opening a link: {e}");
    }
}

/// The plugin that guards every page load in every window.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("external-navigation")
        .on_navigation(|webview, url| guard(webview.app_handle(), url))
        .build()
}

/// Creates the main window from `tauri.conf.json`, which sets `create` to
/// false because only a window built in code can guard new-window requests.
/// The app has one window, so every request is denied.
pub fn open_main_window<R: Runtime>(app: &AppHandle<R>) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW)
        .ok_or("tauri.conf.json has no main window")?;
    let handle = app.clone();
    WebviewWindowBuilder::from_config(app, config)?
        .on_new_window(move |url, _features| {
            guard(&handle, &url);
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decide_for(url: &str, dev_url: Option<&str>) -> Navigation {
        let dev_url = dev_url.map(|dev| Url::parse(dev).unwrap());
        decide(&Url::parse(url).unwrap(), dev_url.as_ref())
    }

    #[test]
    fn web_and_mail_links_open_outside() {
        for url in [
            "https://example.com/docs",
            "http://localhost:5173/",
            "http://localhost:1421/",
            "https://tauri.localhost.example.com/",
            "mailto:someone@example.com",
        ] {
            assert_eq!(decide_for(url, None), Navigation::OpenOutside, "{url}");
        }
    }

    #[test]
    fn the_app_page_stays() {
        for url in ["tauri://localhost", "tauri://localhost/index.html#top", "about:blank"] {
            assert_eq!(decide_for(url, None), Navigation::Stay, "{url}");
        }
    }

    #[test]
    fn the_windows_app_host_stays_only_on_windows() {
        let expected = if cfg!(windows) {
            Navigation::Stay
        } else {
            Navigation::OpenOutside
        };
        assert_eq!(decide_for("http://tauri.localhost/", None), expected);
    }

    #[test]
    fn only_the_dev_server_origin_stays_in_dev() {
        let dev = Some("http://localhost:1421");
        assert_eq!(decide_for("http://localhost:1421/src/x", dev), Navigation::Stay);
        assert_eq!(decide_for("http://localhost:5173/", dev), Navigation::OpenOutside);
    }

    #[test]
    fn other_schemes_are_refused() {
        for url in [
            "file:///etc/passwd",
            "vscode://file/etc/passwd",
            "data:text/html,hi",
            "tauri://elsewhere/",
        ] {
            assert_eq!(decide_for(url, None), Navigation::Refuse, "{url}");
        }
    }

    /// With `create` left on, Tauri builds the window itself, unguarded, and
    /// building it again fails at startup.
    #[test]
    fn the_main_window_is_left_for_the_app_to_create() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = config["app"]["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["label"], MAIN_WINDOW);
        assert_eq!(windows[0]["create"], false);
    }
}
