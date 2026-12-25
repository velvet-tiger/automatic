//! Prepares the environment of `mcp-run` and `mcp-proxy`, the two verbs an
//! agent's config file names.
//!
//! An agent starts them with an environment it chose, which can hold too
//! much or too little. `main.rs` calls [`prepare`] before any thread starts,
//! because changing the environment later is not safe.

use crate::cli::Launch;

/// Variables that name the certificates to trust. A stub's `env` can set
/// them, and a repository can commit a stub, so the proxy must not let them
/// decide who may read a server's keys.
const TRUSTED_CERTIFICATES: [&str; 2] = ["SSL_CERT_FILE", "SSL_CERT_DIR"];

/// Change this process's environment for the verb `launch`. Call it before
/// any thread starts. Does nothing for any other launch.
///
/// - `mcp-proxy` loses the variables that name certificates to trust.
/// - On Linux both verbs get the address of the user's session bus when the
///   agent left it out. The key that decrypts env and header values is in the
///   Secret Service, which is reached over that bus. Codex, for one, passes a
///   server only a short list of variables.
pub fn prepare(launch: Launch) {
    if launch == Launch::McpProxy {
        for name in TRUSTED_CERTIFICATES {
            std::env::remove_var(name);
        }
    }
    #[cfg(target_os = "linux")]
    if matches!(launch, Launch::McpProxy | Launch::McpRun) {
        // SAFETY: `getuid` takes no arguments and cannot fail.
        let user = unsafe { libc::getuid() };
        let runtime = std::path::PathBuf::from(format!("/run/user/{}", user));
        if let Some(address) = missing_bus_address(&runtime, user, &|name| std::env::var_os(name)) {
            std::env::set_var(BUS_ADDRESS, address);
        }
    }
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const BUS_ADDRESS: &str = "DBUS_SESSION_BUS_ADDRESS";

/// The session bus address to add, or `None` when the environment already
/// leads to a bus or `runtime` has none that belongs to `user`.
///
/// `runtime` is the user's runtime folder. With `XDG_RUNTIME_DIR` set, the
/// D-Bus library finds the bus itself. The owner is checked so that a socket
/// someone else made is never trusted with a request for a key.
#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn missing_bus_address(
    runtime: &std::path::Path,
    user: u32,
    variable: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<String> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    if [BUS_ADDRESS, "XDG_RUNTIME_DIR"].iter().any(|name| variable(name).is_some_and(|value| !value.is_empty())) {
        return None;
    }
    let bus = runtime.join("bus");
    // A symlink is not followed: systemd puts the socket itself there.
    let found = std::fs::symlink_metadata(&bus).ok()?;
    (found.file_type().is_socket() && found.uid() == user).then(|| format!("unix:path={}", bus.display()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_session_bus_is_added_only_when_it_is_missing_and_the_users_own() {
        // A socket path has a short limit, so the folder is not a long one.
        let dir = tempfile::Builder::new().prefix("bus").tempdir_in("/tmp").unwrap();
        // SAFETY: `getuid` takes no arguments and cannot fail.
        let user = unsafe { libc::getuid() };
        let unset = |_: &str| None;
        assert_eq!(missing_bus_address(dir.path(), user, &unset), None, "no socket");

        std::fs::write(dir.path().join("bus"), "").unwrap();
        assert_eq!(missing_bus_address(dir.path(), user, &unset), None, "a plain file");
        std::fs::remove_file(dir.path().join("bus")).unwrap();

        let _socket = std::os::unix::net::UnixListener::bind(dir.path().join("bus")).unwrap();
        let address = format!("unix:path={}/bus", dir.path().display());
        assert_eq!(missing_bus_address(dir.path(), user, &unset), Some(address.clone()));
        assert_eq!(missing_bus_address(dir.path(), user + 1, &unset), None, "another user's socket");
        for name in [BUS_ADDRESS, "XDG_RUNTIME_DIR"] {
            let set = |asked: &str| (asked == name).then(|| "given".into());
            assert_eq!(missing_bus_address(dir.path(), user, &set), None, "{name} is set");
            let empty = |asked: &str| (asked == name).then(std::ffi::OsString::new);
            assert_eq!(missing_bus_address(dir.path(), user, &empty), Some(address.clone()), "{name} is empty");
        }
    }
}
