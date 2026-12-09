use serde::{Deserialize, Serialize};

/// How a dev server is launched: a `package.json` script through one of the
/// Node package managers, or a free-form command line run through the shell
/// (e.g. `make serve`). The variant name is kept as `package_manager` on the
/// config so existing files load unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    /// `ServerConfig::script` holds a whole command line, run through the
    /// user's `$SHELL -c` (see `path_env::user_shell`), or `cmd /S /C` on
    /// Windows. The line is run as written, so it must only ever come from
    /// the user typing it in the app. Never fill it from repository,
    /// synced or other remote data.
    Command,
}

impl PackageManager {
    /// The package manager executable to resolve on `$PATH`. `None` for a
    /// custom command, which the shell resolves itself.
    pub fn binary(&self) -> Option<&'static str> {
        match self {
            PackageManager::Npm => Some("npm"),
            PackageManager::Pnpm => Some("pnpm"),
            PackageManager::Yarn => Some("yarn"),
            PackageManager::Command => None,
        }
    }
}

/// A configured dev server for a project: which script to run, with which
/// package manager, from which directory. Persisted independently of the
/// running process — a config can exist (and be edited) whether or not the
/// server is currently running.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Stable identifier, generated on first save.
    pub id: String,
    /// Display name (e.g. "web", "api"). May be empty: the server is then
    /// shown by its command line. Read it through `display_name`.
    pub name: String,
    pub package_manager: PackageManager,
    /// The npm script to run (e.g. "dev"), or for
    /// `PackageManager::Command` the full command line (e.g. "make serve").
    pub script: String,
    /// Directory the server runs from, relative to the project directory.
    /// Empty string means the project root — used for monorepos where a
    /// server lives in a subpackage.
    #[serde(default)]
    pub subdirectory: String,
    /// Optional port the server is expected to listen on, used only to show
    /// an "Open" link once running. Not passed to the process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default)]
    pub created_at: String,
}

impl ServerConfig {
    /// The command line this server runs, as the user would type it
    /// (e.g. `npm run dev`, or a custom command as written).
    pub fn command_line(&self) -> String {
        match self.package_manager.binary() {
            Some(binary) => format!("{} run {}", binary, self.script.trim()),
            None => self.script.trim().to_string(),
        }
    }

    /// The name shown for this server: its own name, or its command line
    /// when the name is blank (VEL-508). Derived rather than stored, so a
    /// nameless server keeps showing its current command after an edit.
    pub fn display_name(&self) -> String {
        let name = self.name.trim();
        if name.is_empty() {
            self.command_line()
        } else {
            name.to_string()
        }
    }
}

/// A single captured line of process output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLine {
    pub stream: LogStream,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Stdout,
    Stderr,
}

/// A `ServerConfig` combined with its current runtime state. Returned to the
/// frontend for both the per-project tab and the cross-project Tools view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevServerStatus {
    pub id: String,
    pub project: String,
    /// The `local_key` of the project named by `project`. Filled by the
    /// commands from the registry; `None` for an unregistered project or one
    /// with no key yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_key: Option<String>,
    pub name: String,
    pub package_manager: PackageManager,
    pub script: String,
    pub subdirectory: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    /// When the server was first configured (RFC 3339), copied from its
    /// `ServerConfig`. Lets the Tools "Servers" view sort by recency for a
    /// server that has not been started this session. `None` when the
    /// config predates the field or has an empty value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// URLs the server has printed to stdout/stderr that point back at this
    /// machine (e.g. `http://localhost:5173/`), in first-seen order. Detected
    /// from output rather than configured, so it reflects the port the
    /// server actually bound to even if that differs from `port`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub urls: Vec<String>,
    /// Most recent line of output that looks like a crash (e.g. an
    /// `EADDRINUSE` listen failure). Set while a watch-mode supervisor keeps
    /// the process tree alive after the real server died, so `running` alone
    /// would misreport it. Cleared once the server prints a local URL again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// A single script found in a project's `package.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NpmScriptEntry {
    pub name: String,
    pub command: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(name: &str, package_manager: PackageManager, script: &str) -> ServerConfig {
        ServerConfig {
            id: "id".into(),
            name: name.into(),
            package_manager,
            script: script.into(),
            subdirectory: String::new(),
            port: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn display_name_uses_the_name_when_set() {
        assert_eq!(config(" web ", PackageManager::Npm, "dev").display_name(), "web");
    }

    #[test]
    fn display_name_falls_back_to_the_command_line() {
        assert_eq!(config("", PackageManager::Npm, "dev").display_name(), "npm run dev");
        assert_eq!(config("   ", PackageManager::Pnpm, "start").display_name(), "pnpm run start");
        assert_eq!(config("", PackageManager::Command, "make serve").display_name(), "make serve");
    }
}
