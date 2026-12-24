//! Automatic's own MCP server, passed to Cursor when a session starts or
//! continues.
//!
//! Cursor loads the servers of a folder's `.cursor/mcp.json` only after the
//! user approved each one for that folder in Cursor itself. Every new
//! worktree is a new folder, so a session there starts with none, and the
//! agent tries the `automatic` command in a shell instead. A server sent
//! over ACP needs no such approval, so Automatic sends its own that way.
//! The entry is built here, never read from the folder. Every other server
//! of the folder stays under Cursor's approval.
//!
//! The server's tools can read credentials, so they ask before they run,
//! like any other: it is never added to
//! [`super::launch::LaunchSpec::auto_allow_servers`].
//!
//! How `cursor-agent` 2026.10.22 behaves (live runs, except where noted):
//! - A server Cursor loads itself and gets over ACP under the same name runs
//!   twice. So the server is left out when Cursor will load the same one:
//!   it is approved for the folder, or is in the user's own
//!   `~/.cursor/mcp.json` (that case is read from Cursor's code).
//! - `cursor-agent mcp disable` also stops an ACP server of that name. It
//!   holds per git root, so a new worktree would bring the server back.
//!   The main checkout's list is therefore read too.
//!
//! These are read-only looks at Cursor's files. Nothing is written there.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::launch::LaunchSpec;
use crate::core::{Project, AUTOMATIC_SERVER_NAME};
use crate::sync::{automatic_project_env_value, automatic_server_entry};

/// Where Cursor keeps the user's files.
struct CursorFiles {
    /// `~/.cursor/mcp.json`, whose servers need no approval.
    user_servers: PathBuf,
    /// The folder with one folder of state per project.
    projects: PathBuf,
}

impl CursorFiles {
    /// Cursor takes its data folder from `CURSOR_DATA_DIR` when that is set.
    fn default_location() -> Result<Self, String> {
        let config = crate::core::home_dir()?.join(".cursor");
        let data = std::env::var_os("CURSOR_DATA_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
        Ok(Self { user_servers: config.join("mcp.json"), projects: data.unwrap_or(config).join("projects") })
    }

    /// The names or keys in the JSON list `file` that Cursor keeps for the
    /// project at `root`. No file is an empty list.
    fn project_list(&self, root: &Path, file: &str) -> Result<Vec<String>, String> {
        let path = self.projects.join(project_slug(root)).join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("Could not read {}: {}", path.display(), e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
        }
    }
}

/// `spec`, a Cursor launch whose folder's trust was checked, with the
/// `automatic` server of `project`. Unchanged when the project or the user
/// turned the server off, or Cursor loads it itself. Reads files and git.
pub fn with_automatic_server(mut spec: LaunchSpec, project: &Project) -> LaunchSpec {
    let entry = automatic_server_entry(automatic_project_env_value(project));
    let wanted = !project.disabled_mcp_servers.iter().any(|name| name == AUTOMATIC_SERVER_NAME)
        && CursorFiles::default_location().and_then(|files| needs_passing(&files, &spec.cwd, &entry)).unwrap_or_else(|e| {
            // Cursor's list of servers the user turned off may be in the
            // file that could not be read, so the server stays out.
            eprintln!("[automatic] a Cursor session starts without the automatic MCP server: {}", e);
            false
        });
    if wanted {
        spec.acp_mcp_servers.0.push(acp_entry(&entry));
    }
    spec
}

/// Whether a session in `folder` gets the server `entry` only if Automatic
/// passes it, and the user did not turn it off in Cursor.
fn needs_passing(files: &CursorFiles, folder: &Path, entry: &Value) -> Result<bool, String> {
    let folder = std::fs::canonicalize(folder).map_err(|e| format!("Could not read {}: {}", folder.display(), e))?;
    let root = folder.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(&folder);
    // An error means `folder` is not a linked worktree.
    let main_checkout = crate::sync::main_checkout_of(&folder).ok();
    for root in std::iter::once(root).chain(main_checkout.as_deref()) {
        if files.project_list(root, "mcp-disabled.json")?.iter().any(|name| name == AUTOMATIC_SERVER_NAME) {
            return Ok(false);
        }
    }
    let same_command = |server: &Value| server["command"] == entry["command"] && server["args"] == entry["args"];
    if configured_server(&files.user_servers).is_some_and(|server| same_command(&server)) {
        return Ok(false);
    }
    let in_folder = configured_server(&root.join(".cursor/mcp.json"))
        .is_some_and(|server| same_command(&server) && server["env"] == entry["env"] && server["type"] == "stdio");
    let approved = in_folder && files.project_list(root, "mcp-approvals.json")?.contains(&approval_key(root, entry));
    Ok(!approved)
}

/// The `automatic` server in the Cursor settings `file`. `None` when there
/// is none or the file cannot be read: the server is then passed, which at
/// worst runs it twice.
fn configured_server(file: &Path) -> Option<Value> {
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    settings.get("mcpServers")?.get(AUTOMATIC_SERVER_NAME).cloned()
}

/// Cursor's name for the state folder of the project at `root`: every run of
/// characters other than ASCII letters and digits becomes one `-`.
fn project_slug(root: &Path) -> String {
    let path = root.to_string_lossy();
    path.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

/// The key Cursor stores when the user approves `entry`, as Automatic's sync
/// writes it, for the project at `root`: a hash of the JSON with Cursor's
/// own key order.
fn approval_key(root: &Path, entry: &Value) -> String {
    let server = format!(
        r#"{{"type":"stdio","command":{},"args":{},"env":{}}}"#,
        entry["command"], entry["args"], entry["env"]
    );
    let approved = format!(r#"{{"path":{},"server":{}}}"#, json!(root.to_string_lossy()), server);
    format!("{}-{}", AUTOMATIC_SERVER_NAME, &hex::encode(Sha256::digest(approved))[..16])
}

/// `entry` in the shape of ACP's `mcpServers`.
fn acp_entry(entry: &Value) -> Value {
    let none = Map::new();
    let env: Vec<Value> = entry["env"].as_object().unwrap_or(&none).iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
    json!({ "name": AUTOMATIC_SERVER_NAME, "command": entry["command"], "args": entry["args"], "env": env })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A git project folder and a Cursor state folder, both empty.
    struct Setup {
        _dir: tempfile::TempDir,
        root: PathBuf,
        files: CursorFiles,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let root = base.join("project");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let files = CursorFiles { user_servers: base.join("cursor/mcp.json"), projects: base.join("cursor/projects") };
        Setup { _dir: dir, root, files }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn state(setup: &Setup, root: &Path, file: &str) -> PathBuf {
        setup.files.projects.join(project_slug(root)).join(file)
    }

    fn entry() -> Value {
        automatic_server_entry("some-id")
    }

    /// The settings file with `automatic` as Automatic's sync writes it.
    fn synced() -> String {
        let mut server = entry();
        server["type"] = json!("stdio");
        json!({ "mcpServers": { "automatic": server } }).to_string()
    }

    #[test]
    fn the_approval_key_and_folder_name_match_cursors() {
        // What `cursor-agent mcp enable` 2026.10.22 stored for this entry.
        let entry = json!({ "command": "/usr/bin/true", "args": ["mcp-serve"], "env": { "AUTOMATIC_PROJECT": "x" } });
        let root = Path::new("/private/tmp/vt-live/proj");
        assert_eq!(approval_key(root, &entry), "automatic-9572771c08d6bb46");
        assert_eq!(project_slug(root), "private-tmp-vt-live-proj");
        assert_eq!(project_slug(Path::new("/a/.b/c_d")), "a-b-c-d");
    }

    #[test]
    fn a_server_cursor_starts_itself_is_not_passed_again() {
        let setup = setup();
        let needed = || needs_passing(&setup.files, &setup.root, &entry()).unwrap();
        assert!(needed(), "nothing is configured");
        write(&setup.root.join(".cursor/mcp.json"), &synced());
        assert!(needed(), "Cursor holds back a server that is not approved");
        let approvals = state(&setup, &setup.root, "mcp-approvals.json");
        write(&approvals, &json!([approval_key(&setup.root, &entry())]).to_string());
        assert!(!needed());
        write(&setup.root.join(".cursor/mcp.json"), r#"{"mcpServers":{"automatic":{"command":"other"}}}"#);
        assert!(needed(), "the approval is for another entry");
        std::fs::remove_file(&approvals).unwrap();
        write(&setup.files.user_servers, &synced());
        assert!(!needed(), "the user's own servers need no approval");
    }

    #[test]
    fn a_server_turned_off_in_cursor_stays_off() {
        let setup = setup();
        let needed = || needs_passing(&setup.files, &setup.root, &entry());
        let disabled = state(&setup, &setup.root, "mcp-disabled.json");
        write(&disabled, r#"["other"]"#);
        assert!(needed().unwrap());
        write(&disabled, r#"["other","automatic"]"#);
        assert!(!needed().unwrap());
        write(&disabled, "{");
        assert!(needed().unwrap_err().contains("mcp-disabled.json"), "an unreadable list may name the server");
    }

    #[test]
    fn a_worktree_follows_what_the_user_turned_off_in_the_main_checkout() {
        let setup = setup();
        std::fs::remove_dir(setup.root.join(".git")).unwrap();
        let git = |args: &[&str]| {
            let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
            let done = std::process::Command::new("git").args(identity).args(args).current_dir(&setup.root).output().unwrap();
            assert!(done.status.success(), "{:?}", done);
        };
        git(&["init", "-q"]);
        git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        git(&["worktree", "add", "-q", "../tree"]);
        let tree = setup.root.with_file_name("tree");
        let needed = || needs_passing(&setup.files, &tree, &entry()).unwrap();
        assert!(needed());
        write(&state(&setup, &setup.root, "mcp-disabled.json"), r#"["automatic"]"#);
        assert!(!needed());
    }
}
