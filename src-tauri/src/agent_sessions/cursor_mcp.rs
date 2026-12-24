//! The MCP servers of a session folder's `.cursor/mcp.json`, passed to
//! Cursor when a session starts or continues.
//!
//! Cursor loads a folder's servers only after the user approved each one
//! for that folder in Cursor itself. Every new worktree is a new folder, so
//! it starts with none. The user trusted the session's folder in Automatic,
//! in a prompt that lists these servers (see [`super::trust`]), so Automatic
//! sends them over ACP, which needs no approval in Cursor. Nothing is
//! written to Cursor's approval files. Servers in `~/.cursor/mcp.json` are
//! left out: Cursor loads those itself.
//!
//! How `cursor-agent` 2026.10.22 behaves, from its code and a live run:
//! - Cursor replaces `${env:NAME}`, `${NAME}` and `${NAME:-default}` in the
//!   file with variables of its own environment, and leaves a reference to
//!   a variable that is not set as it is. It does not do this for servers
//!   sent over ACP, so [`folder_servers`] does, against the environment the
//!   CLI gets (see [`super::launch::LaunchSpec::cli_env`]).
//! - An ACP entry carries no `cwd`, `enabledTools`, `auth` or `tls`. A
//!   server that sets one is left out: without `enabledTools`, for example,
//!   it would offer tools the file turns off.
//! - A server that cannot start, or that needs a sign-in, is skipped and the
//!   session goes on. Cursor starts the servers one after another, and gives
//!   each up to 60 seconds, before it answers `session/new`.
//! - A server the user turned off with `cursor-agent mcp disable` stays off.
//!
//! These servers' tools ask before they run, like any other: they are never
//! added to [`super::launch::LaunchSpec::auto_allow_servers`].
//!
//! [`folder_servers`] is pure. [`read_folder_servers`] reads the file.

use std::path::Path;

use once_cell::sync::Lazy;
use regex::{Captures, Regex};
use serde_json::{Map, Value};

use super::extra_mcp::{self, ExtraServer};

/// Cursor's server list, in the session's folder.
const FILE: &str = ".cursor/mcp.json";

/// Keys of a server that ACP cannot carry and that change what it offers or
/// how it connects.
const NOT_IN_ACP: &[&str] = &["cwd", "enabledTools", "auth", "tls"];

/// A variable reference, by the expression Cursor uses.
static REFERENCE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\$\{(?:env:([A-Za-z_][A-Za-z0-9_]*)|([^:}]+)(?::-([^}]*))?)\}").expect("a valid expression")
});

/// The servers to pass, and what to tell the user about the others.
#[derive(Default, PartialEq)]
pub struct FolderServers {
    /// ACP `mcpServers` entries, by server name. They hold secrets: never
    /// log them.
    pub entries: Vec<Value>,
    /// Sentences for the user. They name servers and variables, never a
    /// value.
    pub notices: Vec<String>,
}

impl std::fmt::Debug for FolderServers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderServers").field("entries", &self.entries.len()).field("notices", &self.notices).finish()
    }
}

/// The servers in `folder`'s own `.cursor/mcp.json`. `env` looks up a
/// variable as the CLI will see it. A missing file has none. A file that
/// cannot be read gives a notice, so the session starts without its servers.
///
/// Call it only for a folder whose trust was checked: every server returned
/// runs without another question. Reads the file.
pub fn read_folder_servers(folder: &Path, env: impl Fn(&str) -> Option<String>) -> FolderServers {
    let unreadable = |why: String| FolderServers {
        entries: Vec::new(),
        notices: vec![format!("This session starts without the MCP servers in {}: {}", FILE, why)],
    };
    let text = match std::fs::read_to_string(folder.join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return FolderServers::default(),
        Err(e) => return unreadable(format!("Automatic could not read the file ({}).", e)),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(json) => folder_servers(&json, env),
        Err(e) => unreadable(format!(
            "the file is not valid JSON at line {}, column {}. Comments and trailing commas are not allowed.",
            e.line(),
            e.column()
        )),
    }
}

/// The servers in `json`, the content of a `.cursor/mcp.json`. One server
/// that cannot be passed leaves the others in place. See the module docs.
pub fn folder_servers(json: &Value, env: impl Fn(&str) -> Option<String>) -> FolderServers {
    let mut found = FolderServers::default();
    let servers = match json.get("mcpServers") {
        Some(Value::Object(servers)) => servers,
        None if json.is_object() => return found,
        _ => {
            found.notices.push(format!("This session starts without the MCP servers in {}: it has no \"mcpServers\" object.", FILE));
            return found;
        }
    };
    for (name, config) in servers {
        let mut unset = Vec::new();
        match server_entry(name, &expand(config, &env, &mut unset)) {
            Ok(entry) => {
                found.entries.push(entry);
                if !unset.is_empty() {
                    found.notices.push(format!(
                        "The MCP server '{}' in {} uses {}, which is not set for this session, so the server may not work.",
                        name,
                        FILE,
                        unset.join(", ")
                    ));
                }
            }
            Err(why) => found.notices.push(format!("The MCP server '{}' in {} was left out: {}", name, FILE, why)),
        }
    }
    found
}

/// The ACP entry for the server `name`, whose references are already
/// replaced. Refuses what Cursor would, or could not honour. The message
/// holds no value of `config`.
fn server_entry(name: &str, config: &Value) -> Result<Value, String> {
    let config = config.as_object().ok_or("its settings are not an object.")?;
    if name.trim().is_empty() {
        return Err("it has no name.".into());
    }
    if let Some(key) = NOT_IN_ACP.iter().find(|key| config.contains_key(**key)) {
        return Err(format!(
            "it sets {}, which Cursor takes only from its own settings. If Cursor has not loaded it, approve it with `cursor-agent mcp enable` in this folder.",
            key
        ));
    }
    let is_text = |value: &Value| value.is_string();
    let wrong = |key: &str, allowed: bool| if allowed { Ok(()) } else { Err(format!("its {} is not in the form Cursor takes.", key)) };
    let missing_or = |key: &str, check: &dyn Fn(&Value) -> bool| wrong(key, config.get(key).is_none_or(check));
    let text_map = |value: &Value| value.as_object().is_some_and(|m| m.values().all(is_text));
    missing_or("command", &is_text)?;
    missing_or("args", &|v| v.as_array().is_some_and(|a| a.iter().all(is_text)))?;
    missing_or("env", &text_map)?;
    missing_or("url", &is_text)?;
    missing_or("headers", &text_map)?;
    let server = extra_mcp::from_library_config(name, &Value::Object(config.clone()))
        .map_err(|_| "it has neither a command nor a URL.".to_string())?;
    Ok(extra_mcp::acp_entry(&with_empty_variables(server)))
}

/// `server` with an empty variable set to the empty string. In Automatic's
/// library an empty value means "inherit"; in Cursor's file it means empty,
/// and sync writes an inherited variable there as `${env:NAME}`.
fn with_empty_variables(server: ExtraServer) -> ExtraServer {
    match server {
        ExtraServer::Stdio { name, command, args, env } => {
            let env = env.into_iter().map(|(key, value)| (key, Some(value.unwrap_or_default()))).collect();
            ExtraServer::Stdio { name, command, args, env }
        }
        http => http,
    }
}

/// `value` with the references in every string replaced, as Cursor does.
/// Object keys stay as they are. Each reference to a variable that is not
/// set stays too, and is added to `unset` once.
fn expand(value: &Value, env: &impl Fn(&str) -> Option<String>, unset: &mut Vec<String>) -> Value {
    match value {
        Value::String(text) => Value::String(expand_text(text, env, unset)),
        Value::Array(items) => Value::Array(items.iter().map(|item| expand(item, env, unset)).collect()),
        Value::Object(fields) => {
            let fields: Map<String, Value> = fields.iter().map(|(key, field)| (key.clone(), expand(field, env, unset))).collect();
            Value::Object(fields)
        }
        other => other.clone(),
    }
}

fn expand_text(text: &str, env: &impl Fn(&str) -> Option<String>, unset: &mut Vec<String>) -> String {
    let replaced = REFERENCE.replace_all(text, |reference: &Captures<'_>| {
        let whole = &reference[0];
        let name = reference.get(1).or_else(|| reference.get(2)).map_or("", |m| m.as_str());
        let value = env(name).or_else(|| reference.get(3).map(|default| default.as_str().to_string()));
        value.unwrap_or_else(|| {
            if !unset.iter().any(|seen| seen == whole) {
                unset.push(whole.to_string());
            }
            whole.to_string()
        })
    });
    replaced.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn env(name: &str) -> Option<String> {
        match name {
            "TOKEN" => Some("s3cret".into()),
            "HOME" => Some("/home/me".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    fn servers(servers: Value) -> FolderServers {
        folder_servers(&json!({ "mcpServers": servers }), env)
    }

    #[test]
    fn stdio_http_and_sse_servers_become_acp_entries_in_name_order() {
        let found = servers(json!({
            "web": { "type": "http", "url": "https://x.example/mcp", "headers": { "X-Team": "a" } },
            "files": { "type": "stdio", "command": "npx", "args": ["-y", "files"], "env": { "A": "1", "B": "" } },
            "old": { "type": "sse", "url": "https://old.example/sse" },
            "a name": { "command": "tool" }
        }));
        assert_eq!(
            found.entries,
            vec![
                json!({ "name": "a name", "command": "tool", "args": [], "env": [] }),
                json!({ "name": "files", "command": "npx", "args": ["-y", "files"],
                        "env": [{ "name": "A", "value": "1" }, { "name": "B", "value": "" }] }),
                json!({ "type": "sse", "name": "old", "url": "https://old.example/sse", "headers": [] }),
                json!({ "type": "http", "name": "web", "url": "https://x.example/mcp", "headers": [{ "name": "X-Team", "value": "a" }] }),
            ]
        );
        assert!(found.notices.is_empty(), "{:?}", found.notices);
    }

    #[test]
    fn references_are_replaced_as_cursor_does() {
        let found = servers(json!({
            "s": { "command": "${HOME}/bin/s", "args": ["${env:TOKEN}-${TOKEN}", "${PORT:-80}", "${TOKEN:-x}", "$HOME", "${EMPTY}"],
                   "env": { "T": "${env:TOKEN}" } },
            "w": { "url": "https://x.example/${TOKEN}", "headers": { "Authorization": "Bearer ${env:TOKEN}" } }
        }));
        assert_eq!(
            found.entries[0],
            json!({ "name": "s", "command": "/home/me/bin/s", "args": ["s3cret-s3cret", "80", "s3cret", "$HOME", ""],
                    "env": [{ "name": "T", "value": "s3cret" }] })
        );
        assert_eq!(found.entries[1]["url"], "https://x.example/s3cret");
        assert_eq!(found.entries[1]["headers"], json!([{ "name": "Authorization", "value": "Bearer s3cret" }]));
        assert!(found.notices.is_empty());
    }

    #[test]
    fn a_reference_to_an_unset_variable_stays_and_is_named_once_without_any_value() {
        let found = servers(json!({
            "w": { "url": "https://x.example", "headers": { "A": "${env:MISSING} ${env:TOKEN}", "B": "${env:MISSING}" } },
            "f": { "command": "x", "args": ["${workspaceFolder}/f"] }
        }));
        assert_eq!(found.entries.len(), 2);
        assert_eq!(found.entries[0]["args"], json!(["${workspaceFolder}/f"]));
        assert_eq!(found.notices.len(), 2, "{:?}", found.notices);
        assert!(found.notices[1].contains("'w'") && found.notices[1].matches("${env:MISSING}").count() == 1, "{:?}", found.notices);
        assert!(!format!("{:?}", found).contains("s3cret"), "{:?}", found);
    }

    #[test]
    fn one_bad_server_leaves_the_others() {
        let found = servers(json!({
            "good": { "command": "x" },
            "nothing": { "type": "stdio" },
            "text": "s3cret",
            "args": { "command": "x", "args": ["a", 1] },
            "env": { "command": "x", "env": { "PORT": 1 } },
            "headers": { "url": "https://x.example", "headers": ["s3cret"] },
            "elsewhere": { "command": "x", "cwd": "tools" },
            "limited": { "command": "x", "enabledTools": ["read"] },
            "oauth": { "url": "https://x.example", "auth": { "CLIENT_ID": "s3cret" } }
        }));
        assert_eq!(found.entries, vec![json!({ "name": "good", "command": "x", "args": [], "env": [] })]);
        assert_eq!(found.notices.len(), 8, "{:?}", found.notices);
        assert!(found.notices.iter().all(|n| n.contains("was left out")));
        assert!(found.notices.iter().any(|n| n.contains("'limited'") && n.contains("enabledTools")));
        assert!(!found.notices.join(" ").contains("s3cret"));
    }

    #[test]
    fn a_missing_file_is_silent_and_a_malformed_one_says_where() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read_folder_servers(folder.path(), env), FolderServers::default());
        std::fs::create_dir(folder.path().join(".cursor")).unwrap();
        let read = |text: &str| {
            std::fs::write(folder.path().join(FILE), text).unwrap();
            read_folder_servers(folder.path(), env)
        };
        let broken = read("{\"mcpServers\":{\n\"a\":{\"command\":\"s3cret\"},}}");
        assert!(broken.entries.is_empty());
        assert!(broken.notices[0].contains(".cursor/mcp.json") && broken.notices[0].contains("line 2"), "{:?}", broken.notices);
        assert!(!broken.notices[0].contains("s3cret"));
        assert!(read(r#"{"mcpServers":[]}"#).notices[0].contains("no \"mcpServers\" object"));
        assert!(read("[]").notices[0].contains("no \"mcpServers\" object"));
        assert_eq!(read("{}"), FolderServers::default());
        assert_eq!(read(r#"{"mcpServers":{"a":{"command":"x"}}}"#).entries.len(), 1);
    }
}
