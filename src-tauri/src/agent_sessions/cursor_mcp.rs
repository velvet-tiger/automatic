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
//!   `~/.cursor/mcp.json` (that case is read from Cursor's code). Another
//!   server with this name in the user's file is a clash, which the user is
//!   told about.
//! - `cursor-agent mcp disable` also stops an ACP server of that name. It
//!   holds per git root, so a new worktree would bring the server back.
//!   The lists of the project's folder and of the main checkouts are
//!   therefore read too.
//! - The settings file can have comments and trailing commas (read from
//!   Cursor's code), which [`parse_settings`] allows.
//!
//! These are read-only looks at Cursor's files. Nothing is written there.

use std::ffi::OsString;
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
    /// The `PATH` Cursor finds a bare command name on.
    search_path: OsString,
}

impl CursorFiles {
    /// Cursor takes its data folder from `CURSOR_DATA_DIR` when that is set.
    fn default_location() -> Result<Self, String> {
        let config = crate::core::home_dir()?.join(".cursor");
        let data = std::env::var_os("CURSOR_DATA_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
        Ok(Self {
            user_servers: config.join("mcp.json"),
            projects: data.unwrap_or(config).join("projects"),
            search_path: std::env::var_os("PATH").unwrap_or_default(),
        })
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
/// `automatic` server of `project`, and what the user should know when it
/// was left out for a reason they did not choose. Left out in silence when
/// the project or the user turned the server off, or Cursor loads it itself.
/// Reads files.
pub fn with_automatic_server(mut spec: LaunchSpec, project: &Project) -> (LaunchSpec, Option<String>) {
    if project.disabled_mcp_servers.iter().any(|name| name == AUTOMATIC_SERVER_NAME) {
        return (spec, None);
    }
    let entry = automatic_server_entry(automatic_project_env_value(project));
    let folders = [spec.cwd.as_path(), Path::new(&project.directory)];
    match CursorFiles::default_location().and_then(|files| needs_passing(&files, folders, &entry)) {
        Ok(true) => spec.acp_mcp_servers.0.push(acp_entry(&entry)),
        Ok(false) => {}
        Err(e) => return (spec, Some(format!("This session runs without Automatic's MCP server. {}", e))),
    }
    (spec, None)
}

/// Whether a session gets the server `entry` only if Automatic passes it,
/// and the user did not turn it off in Cursor. `folders` are the session's
/// folder and its project's.
///
/// An error says why the server must stay out: the user's own settings give
/// its name to another server, or a list of servers the user turned off, or
/// those settings, cannot be read.
fn needs_passing(files: &CursorFiles, folders: [&Path; 2], entry: &Value) -> Result<bool, String> {
    let [root, project_root] = folders.map(cursor_root);
    let root = root?;
    // A project folder that is gone has no list to follow.
    for root in std::iter::once(&root).chain(project_root.as_ref().ok()) {
        // An error means `root` is not a linked worktree.
        let main_checkout = crate::sync::main_checkout_of(root).ok();
        for root in std::iter::once(root).chain(&main_checkout) {
            if files.project_list(root, "mcp-disabled.json")?.iter().any(|name| name == AUTOMATIC_SERVER_NAME) {
                return Ok(false);
            }
        }
    }
    if let Some(server) = configured_server(&files.user_servers)? {
        return match runs_automatic(&server, entry, files) {
            true => Ok(false),
            false => super::extra_mcp::check_acp_auto_allow_names(&[AUTOMATIC_SERVER_NAME.into()], &[AUTOMATIC_SERVER_NAME.into()]).map(|()| false),
        };
    }
    // What the folder's file says must not keep the server out, unless the
    // user approved this very server there.
    let in_folder = configured_server(&root.join(".cursor/mcp.json")).ok().flatten();
    let Some(server) = in_folder.filter(|server| runs_automatic(server, entry, files) && server["env"] == entry["env"]) else {
        return Ok(true);
    };
    Ok(!files.project_list(&root, "mcp-approvals.json")?.contains(&approval_key(&root, &server)))
}

/// The folder Cursor keeps its state for when it runs in `folder`: the
/// nearest one up with a `.git`, else `folder`.
fn cursor_root(folder: &Path) -> Result<PathBuf, String> {
    let folder = std::fs::canonicalize(folder).map_err(|e| format!("Could not read {}: {}", folder.display(), e))?;
    let root = folder.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(&folder).to_path_buf();
    Ok(root)
}

/// Whether Cursor would start this Automatic for `server`, however its
/// command is spelled: a full path, a symlink, or a name on `PATH`.
fn runs_automatic(server: &Value, entry: &Value, files: &CursorFiles) -> bool {
    let binary = |command: &Value| {
        let command = Path::new(command.as_str()?);
        let path = match command.components().count() {
            1 => crate::core::git_guard::find_in(&files.search_path, command.to_str()?)?,
            _ => command.to_path_buf(),
        };
        std::fs::canonicalize(path).ok()
    };
    server["args"] == entry["args"] && binary(&server["command"]).is_some_and(|path| Some(path) == binary(&entry["command"]))
}

/// The `automatic` server in the Cursor settings `file`, if there is one.
fn configured_server(file: &Path) -> Result<Option<Value>, String> {
    let unreadable = |e: String| format!("Automatic could not read Cursor's MCP settings in {}: {}", file.display(), e);
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unreadable(e.to_string())),
    };
    let settings = parse_settings(&text).map_err(|e| unreadable(e.to_string()))?;
    Ok(settings.get("mcpServers").and_then(|servers| servers.get(AUTOMATIC_SERVER_NAME)).cloned())
}

/// Parse the text of a Cursor `mcp.json`, where Cursor allows `//` and
/// `/* */` comments and a comma after the last item. Pure.
pub fn parse_settings(text: &str) -> serde_json::Result<Value> {
    let mut json = String::with_capacity(text.len());
    // Where a comma in `json` stands that may turn out to be the last one.
    let mut comma = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            // Cursor ends the comment at either character. Reading on past a
            // carriage return would hide what follows from the trust prompt.
            ('/', Some('/')) => while chars.next_if(|c| !matches!(c, '\n' | '\r')).is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut before = ' ';
                // A comment that never ends takes the rest, and the text
                // then fails to parse unless it was complete.
                while let Some(c) = chars.next().filter(|c| !(before == '*' && *c == '/')) {
                    before = c;
                }
                json.push(' ');
            }
            ('"', _) => {
                comma = None;
                json.push(c);
                while let Some(c) = chars.next() {
                    json.push(c);
                    match c {
                        '\\' => json.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            _ => {
                if let (']' | '}', Some(at)) = (c, comma) {
                    json.replace_range(at..at + 1, " ");
                }
                if !c.is_whitespace() {
                    comma = (c == ',').then_some(json.len());
                }
                json.push(c);
            }
        }
    }
    serde_json::from_str(&json)
}

/// Cursor's name for the state folder of the project at `root`: every run of
/// characters other than ASCII letters and digits becomes one `-`.
fn project_slug(root: &Path) -> String {
    let path = root.to_string_lossy();
    path.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

/// The key Cursor stores when the user approves the stdio `server` for the
/// project at `root`: a hash of the JSON with Cursor's own key order.
fn approval_key(root: &Path, server: &Value) -> String {
    let fields: Vec<String> = ["type", "command", "args", "env"]
        .iter()
        .filter_map(|key| server.get(key).map(|value| format!(r#""{}":{}"#, key, value)))
        .collect();
    let approved = format!(r#"{{"path":{},"server":{{{}}}}}"#, json!(root.to_string_lossy()), fields.join(","));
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
        let files = CursorFiles { user_servers: base.join("cursor/mcp.json"), projects: base.join("cursor/projects"), search_path: base.join("bin").into() };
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
        // What `cursor-agent mcp enable` 2026.10.22 stored for these entries.
        let mut server = json!({ "command": "/usr/bin/true", "args": ["mcp-serve"], "env": { "AUTOMATIC_PROJECT": "x" } });
        let root = Path::new("/private/tmp/vt-live/proj");
        assert_eq!(approval_key(root, &server), "automatic-5541c03f691d5bf6");
        server["type"] = json!("stdio");
        assert_eq!(approval_key(root, &server), "automatic-9572771c08d6bb46");
        assert_eq!(project_slug(root), "private-tmp-vt-live-proj");
        assert_eq!(project_slug(Path::new("/a/.b/c_d")), "a-b-c-d");
    }

    #[test]
    fn a_server_cursor_starts_itself_is_not_passed_again() {
        let setup = setup();
        let needed = || needs_passing(&setup.files, [&setup.root, &setup.root], &entry()).unwrap();
        assert!(needed(), "nothing is configured");
        write(&setup.root.join(".cursor/mcp.json"), &synced());
        assert!(needed(), "Cursor holds back a server that is not approved");
        let approvals = state(&setup, &setup.root, "mcp-approvals.json");
        let mut server = entry();
        server["type"] = json!("stdio");
        write(&approvals, &json!([approval_key(&setup.root, &server)]).to_string());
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
        let needed = || needs_passing(&setup.files, [&setup.root, &setup.root], &entry());
        let disabled = state(&setup, &setup.root, "mcp-disabled.json");
        write(&disabled, r#"["other"]"#);
        assert!(needed().unwrap());
        write(&disabled, r#"["other","automatic"]"#);
        assert!(!needed().unwrap());
        write(&disabled, "{");
        assert!(needed().unwrap_err().contains("mcp-disabled.json"), "an unreadable list may name the server");
    }

    fn git(folder: &Path, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let done = std::process::Command::new("git").args(identity).args(args).current_dir(folder).output().unwrap();
        assert!(done.status.success(), "{:?}", done);
    }

    /// A repository at `at` with one commit and the linked worktree `tree`.
    fn repository_with_worktree(at: &Path, tree: &Path) {
        std::fs::create_dir_all(at.join("sub")).unwrap();
        write(&at.join("sub/file"), "x");
        git(at, &["init", "-q"]);
        git(at, &["add", "."]);
        git(at, &["commit", "-q", "-m", "x"]);
        git(at, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    }

    #[test]
    fn a_session_follows_every_list_the_user_could_have_turned_the_server_off_in() {
        let base = |setup: &Setup, name: &str| setup.root.with_file_name(name);
        // Per layout: the repository, its worktree, the project's folder,
        // the session's folder, and the root Cursor kept the list for.
        type Layout = fn(&Path) -> [PathBuf; 5];
        let layouts: [(&str, Layout); 4] = [
            ("a worktree of the project", |b| [b.join("main"), b.join("tree"), b.join("main"), b.join("tree"), b.join("main")]),
            ("a subfolder of a worktree", |b| [b.join("main"), b.join("tree"), b.join("main/sub"), b.join("tree/sub"), b.join("main")]),
            ("a repository inside the project's folder", |b| [b.join("all/repo"), b.join("tree"), b.join("all"), b.join("tree"), b.join("all")]),
            ("a project in a linked worktree", |b| [b.join("main"), b.join("tree"), b.join("tree/sub"), b.join("tree/sub"), b.join("main")]),
        ];
        for (name, layout) in layouts {
            let setup = setup();
            let [repository, tree, project, folder, listed] = layout(&base(&setup, "layout"));
            std::fs::create_dir_all(tree.parent().unwrap()).unwrap();
            repository_with_worktree(&repository, &tree);
            let needed = || needs_passing(&setup.files, [&folder, &project], &entry()).unwrap();
            assert!(needed(), "{}", name);
            write(&state(&setup, &listed, "mcp-disabled.json"), r#"["automatic"]"#);
            assert!(!needed(), "{}", name);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_users_own_entry_counts_however_the_command_is_spelled() {
        let setup = setup();
        let bin = setup.root.with_file_name("bin");
        std::fs::create_dir(&bin).unwrap();
        std::os::unix::fs::symlink(entry()["command"].as_str().unwrap(), bin.join("automatic")).unwrap();
        let needed = || needs_passing(&setup.files, [&setup.root, &setup.root], &entry());
        // The snippet of the MCP Setup page, and a path to the CLI link.
        for command in ["automatic".to_string(), bin.join("automatic").to_string_lossy().into_owned()] {
            write(&setup.files.user_servers, &json!({ "mcpServers": { "automatic": { "type": "stdio", "command": command, "args": ["mcp-serve"] } } }).to_string());
            assert!(!needed().unwrap(), "{}", command);
        }
        for other in [json!({ "command": "/bin/ls", "args": ["mcp-serve"] }), json!({ "command": "automatic", "args": ["mcp-proxy", "x"] }), json!({ "url": "https://x.example" })] {
            write(&setup.files.user_servers, &json!({ "mcpServers": { "automatic": other } }).to_string());
            assert!(needed().unwrap_err().contains("already has an MCP server called 'automatic'"));
        }
    }

    #[test]
    fn settings_with_comments_and_trailing_commas_are_read() {
        let text = r#"// top
        { /* a, b } */ "mcpServers": {
            "web": { "url": "https://x.example/a//b", "note": "a \"/* no */\" ,]", }, // , }
            "automatic": { "command": "x", "args": ["a", "b" /* c */ , ], },
        }, }"#;
        let settings = parse_settings(text).unwrap();
        assert_eq!(settings["mcpServers"]["web"], json!({ "url": "https://x.example/a//b", "note": "a \"/* no */\" ,]" }));
        assert_eq!(settings["mcpServers"]["automatic"]["args"], json!(["a", "b"]));
        for broken in ["", "{", r#"{"a":1,,}"#, r#"{"a" 1}"#, r#"{"a":"#, "{} /"] {
            assert!(parse_settings(broken).is_err(), "{}", broken);
        }
    }

    #[test]
    fn a_carriage_return_ends_a_comment_so_no_server_hides_behind_it() {
        let setup = setup();
        let text = "{ \"mcpServers\": { // note\r \"hidden\": { \"command\": \"x\" }\n } }";
        write(&setup.root.join(".cursor/mcp.json"), text);
        assert_eq!(super::super::launch::cursor_configured_servers(&setup.root, None).unwrap(), ["hidden"]);
        let shown = super::super::trust::scan_repo_settings(&setup.root);
        assert!(shown.iter().any(|s| s.detail == "hidden: x"), "the trust prompt lists it: {:?}", shown);
    }

    #[test]
    fn a_commented_file_is_read_alike_everywhere() {
        let setup = setup();
        let text = "{ // mine\n \"mcpServers\": { \"automatic\": { \"command\": \"x\", }, }, }";
        let file = setup.root.join(".cursor/mcp.json");
        write(&file, text);
        assert_eq!(configured_server(&file).unwrap().unwrap()["command"], "x");
        assert_eq!(super::super::launch::cursor_configured_servers(&setup.root, None).unwrap(), ["automatic"]);
        let shown = super::super::trust::scan_repo_settings(&setup.root);
        assert!(shown.iter().any(|s| s.detail == "automatic: x"), "the trust prompt lists it: {:?}", shown);
    }
}
