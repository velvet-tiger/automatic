use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::{discover_mcp_servers_from_json, Agent};

/// Factory.ai Droid agent — writes `.factory/mcp.json` and stores skills
/// under `<project>/.agents/skills/<name>/SKILL.md`.
///
/// ## Project instructions
///
/// Droid reads `AGENTS.md` at the repository root (and any parent directory
/// up to the repo root) before planning any change.  A personal override at
/// `~/.factory/AGENTS.md` is also supported.
///
/// ## MCP config
///
/// Project-level MCP servers are stored in `.factory/mcp.json` under the
/// `mcpServers` key.  User-level servers live in `~/.factory/mcp.json`.
/// Each entry explicitly includes `"type": "stdio"`, `"type": "http"` or
/// `"type": "sse"`, unlike most other agents which omit `type` for stdio
/// entries.
///
/// Format example:
/// ```json
/// { "mcpServers": { "linear": { "type": "http", "url": "..." },
///                   "local":  { "type": "stdio", "command": "npx", "args": [...] } } }
/// ```
pub struct Droid;

impl Agent for Droid {
    // ── Identity ────────────────────────────────────────────────────────

    fn id(&self) -> &'static str {
        "droid"
    }

    fn label(&self) -> &'static str {
        "Droid (Beta)"
    }

    fn config_description(&self) -> &'static str {
        ".factory/mcp.json"
    }

    fn project_file_name(&self) -> &'static str {
        "AGENTS.md"
    }

    // ── Detection ───────────────────────────────────────────────────────

    fn detect_in(&self, dir: &Path) -> bool {
        dir.join(".factory").join("mcp.json").exists()
    }

    fn skill_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".agents").join("skills")]
    }

    /// `.factory/` is Droid's alone: MCP config, hooks and droids.
    fn owned_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".factory")]
    }

    // ── Capabilities ────────────────────────────────────────────────────

    fn capabilities(&self) -> super::AgentCapabilities {
        super::AgentCapabilities {
            hooks: true,
            global_mcp_servers: true,
            ..Default::default()
        }
    }

    /// Custom droids are Markdown with YAML frontmatter (`name`,
    /// `description`, `model`, `tools`, `reasoningEffort`, `mcpServers`) —
    /// close enough to the canonical sub-agent format that the default
    /// `convert_agent_content` and `agent_file_name` need no override here;
    /// only the directory name differs from Automatic's other Markdown-based
    /// vendors.
    fn agents_dir(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join(".factory").join("droids"))
    }

    fn hook_events(&self) -> &'static [&'static str] {
        DROID_EVENTS
    }

    fn sync_hooks(
        &self,
        project_dir: &Path,
        hooks: &[crate::core::Hook],
    ) -> Result<Vec<String>, String> {
        sync_droid_hooks(project_dir, hooks)
    }

    fn hook_config_target(&self, dir: &Path) -> Option<super::HookConfigTarget> {
        Some(super::HookConfigTarget::Owned {
            path: dir.join(".factory").join("hooks.json"),
        })
    }

    // ── Cleanup ─────────────────────────────────────────────────────────

    fn owned_config_paths(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".factory").join("mcp.json")]
    }

    // ── Config writing ──────────────────────────────────────────────────

    fn write_mcp_config(&self, dir: &Path, servers: &Map<String, Value>) -> Result<String, String> {
        // Droid uses mcpServers JSON format in .factory/mcp.json.
        let mut droid_servers = Map::new();

        for (name, config) in servers {
            droid_servers.insert(name.clone(), render_droid_server(config));
        }

        let output = json!({ "mcpServers": Value::Object(droid_servers) });

        let factory_dir = dir.join(".factory");
        if !factory_dir.exists() {
            fs::create_dir_all(&factory_dir)
                .map_err(|e| format!("Failed to create .factory/: {}", e))?;
        }

        let path = factory_dir.join("mcp.json");
        let content =
            serde_json::to_string_pretty(&output).map_err(|e| format!("JSON error: {}", e))?;
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write .factory/mcp.json: {}", e))?;

        Ok(path.display().to_string())
    }

    fn global_mcp_target(&self) -> Option<super::GlobalMcpTarget> {
        let home = super::home_dir()?;
        Some(super::GlobalMcpTarget {
            path: home.join(".factory").join("mcp.json"),
            reload_note: Some("Droid reloads automatically on file change."),
        })
    }

    fn write_global_mcp_config(
        &self,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<super::GlobalMcpWriteReport, String> {
        let Some(target) = self.global_mcp_target() else {
            return Err("Home directory not available for Droid global MCP write".to_string());
        };

        let mut rendered = Map::new();
        for (name, config) in desired {
            rendered.insert(name.clone(), render_droid_server(config));
        }

        super::merge_global_mcp_entries_json(&target.path, "mcpServers", &rendered, previously_managed)
    }

    // ── Discovery ───────────────────────────────────────────────────────

    fn discover_mcp_servers(&self, dir: &Path) -> Map<String, Value> {
        let path = dir.join(".factory").join("mcp.json");
        if !path.exists() {
            return Map::new();
        }
        discover_mcp_servers_from_json(&path, "mcpServers", normalise_import)
    }

    fn detect_global_install(&self) -> bool {
        super::home_dir()
            .map(|h| h.join(".factory").exists())
            .unwrap_or(false)
    }

    fn discover_global_mcp_servers(&self) -> Map<String, Value> {
        let Some(home) = super::home_dir() else {
            return Map::new();
        };
        // ~/.factory/mcp.json — speculative global config path
        let path = home.join(".factory").join("mcp.json");
        discover_mcp_servers_from_json(&path, "mcpServers", normalise_import)
    }

    fn discover_global_mcp_entry_names(&self) -> std::collections::HashSet<String> {
        let Some(home) = super::home_dir() else {
            return std::collections::HashSet::new();
        };
        let path = home.join(".factory").join("mcp.json");
        super::read_global_mcp_entry_names_json(&path, "mcpServers")
    }
}

/// Render one canonical server entry in Droid's `mcp.json` form.
///
/// Droid documents `type` as `"stdio" | "http" | "sse"`
/// (<https://docs.factory.com/cli/configuration/mcp>).  `sse` is the legacy
/// HTTP+SSE transport and must stay `sse`: a server that offers only the SSE
/// endpoint fails to connect when written as Streamable HTTP.  Every other
/// remote transport is written as `http`.  Every entry carries an explicit
/// `type`, although Droid would default a missing one to `stdio`.
fn render_droid_server(config: &Value) -> Value {
    let transport = config
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("stdio");

    let mut server = config.clone();
    if let Some(obj) = server.as_object_mut() {
        match transport {
            "stdio" => {
                obj.insert("type".to_string(), json!("stdio"));
                obj.remove("enabled");
                obj.remove("timeout");
            }
            "sse" => {
                obj.insert("type".to_string(), json!("sse"));
                write_droid_oauth_scopes(obj);
            }
            _ => {
                obj.insert("type".to_string(), json!("http"));
                write_droid_oauth_scopes(obj);
            }
        }
    }
    server
}

/// Rename Automatic's canonical `oauth.scope` to Droid's `oauth.scopes`.
///
/// Automatic stores the RFC 6749 space-separated `scope` string.  Droid
/// documents `oauth.scopes` as `string[]`, so the string is split on
/// whitespace.  A blank scope writes no `scopes` key.  `clientId`,
/// `clientSecret` and `callbackPort` share Droid's spelling and pass through.
///
/// Droid also requires `oauth.authorizationServerIssuer` whenever `clientId`
/// or `clientSecret` is set.  Automatic's canonical form has no such field,
/// so nothing is written for it: a value the user adds by hand in the
/// registry entry passes through unchanged.
fn write_droid_oauth_scopes(server: &mut Map<String, Value>) {
    let Some(Value::Object(oauth)) = server.get_mut("oauth") else {
        return;
    };
    let Some(scope) = oauth.remove("scope") else {
        return;
    };
    let Some(scope) = scope.as_str() else {
        // Not the canonical string form; keep it rather than guess.
        oauth.insert("scope".to_string(), scope);
        return;
    };
    let scopes: Vec<Value> = scope
        .split_whitespace()
        .map(|s| Value::String(s.to_string()))
        .collect();
    if !scopes.is_empty() {
        oauth.insert("scopes".to_string(), Value::Array(scopes));
    }
}

/// Normalise a Droid entry to Automatic's canonical format.
///
/// Droid's `type` values (`stdio`, `http`, `sse`) are already canonical.  The
/// only rename is [`write_droid_oauth_scopes`] undone: an `oauth.scopes`
/// array of strings becomes the space-separated `oauth.scope`.  The sync
/// engine saves discovered entries over the registry, so without this the
/// next sync would store Droid's spelling and other writers would lose the
/// scope.  Any other `scopes` shape is not Droid's documented form and is
/// left as found.
fn normalise_import(mut config: Value) -> Value {
    let Some(Value::Object(oauth)) = config.get_mut("oauth") else {
        return config;
    };
    let joined: Option<Vec<String>> = match oauth.get("scopes") {
        Some(Value::Array(items)) if !items.is_empty() => items
            .iter()
            .map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => None,
    };
    if let Some(scopes) = joined {
        oauth.remove("scopes");
        oauth.insert("scope".to_string(), Value::String(scopes.join(" ")));
    }
    config
}

// ── Hooks ────────────────────────────────────────────────────────────────────
//
// Droid owns `.factory/hooks.json` outright; script bodies go in
// `.factory/hooks/`. Droid's optional per-group `commandRegex` has no
// equivalent field in `core::Hook`, so it is never emitted — extending the
// core model for one vendor is out of scope here.

const DROID_EVENTS: &[&str] = &[
    "PreToolUse",
    "PostToolUse",
    "UserPromptSubmit",
    "Notification",
    "Stop",
    "SubagentStop",
    "PreCompact",
    "SessionStart",
    "SessionEnd",
];

fn sync_droid_hooks(
    project_dir: &Path,
    hooks: &[crate::core::Hook],
) -> Result<Vec<String>, String> {
    let factory_dir = project_dir.join(".factory");
    let hooks_file = factory_dir.join("hooks.json");
    let scripts_dir = factory_dir.join("hooks");

    // Factory deprecated `.factory/hooks/hooks.json` in favour of
    // `.factory/hooks.json`. The legacy path now sits inside our own scripts
    // directory, where cleanup_managed_hook_scripts would never touch it —
    // it isn't a script and carries no managed-by-automatic marker. Remove
    // it explicitly so a stale legacy file doesn't shadow the current one.
    let legacy_hooks_file = scripts_dir.join("hooks.json");
    if legacy_hooks_file.exists() {
        if let Err(e) = fs::remove_file(&legacy_hooks_file) {
            eprintln!(
                "[automatic] Failed to remove legacy '{}': {}",
                legacy_hooks_file.display(),
                e
            );
        }
    }

    let spec = super::HookWriteSpec {
        supported_events: DROID_EVENTS,
        project_dir: project_dir.to_path_buf(),
        scripts_dir,
        script_command: |file_name| format!("./.factory/hooks/{}", file_name),
        handler: super::standard_command_handler,
        group_extras: super::no_group_extras,
    };
    super::write_owned_hooks_file(&hooks_file, hooks, &spec)
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    fn stdio_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "automatic".to_string(),
            json!({"type":"stdio","command":"/usr/local/bin/automatic","args":["mcp-serve"]}),
        );
        s
    }

    fn http_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "linear".to_string(),
            json!({"type":"http","url":"https://mcp.linear.app/mcp"}),
        );
        s
    }

    #[test]
    fn test_detect() {
        let dir = tempdir().unwrap();
        assert!(!Droid.detect_in(dir.path()));

        fs::create_dir_all(dir.path().join(".factory")).unwrap();
        fs::write(dir.path().join(".factory/mcp.json"), "{}").unwrap();
        assert!(Droid.detect_in(dir.path()));
    }

    #[test]
    fn test_write_stdio() {
        let dir = tempdir().unwrap();
        Droid
            .write_mcp_config(dir.path(), &stdio_servers())
            .unwrap();

        let content = fs::read_to_string(dir.path().join(".factory/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        assert_eq!(
            parsed["mcpServers"]["automatic"]["type"].as_str().unwrap(),
            "stdio"
        );
        assert!(parsed["mcpServers"]["automatic"]["command"]
            .as_str()
            .unwrap()
            .contains("automatic"));
    }

    #[test]
    fn test_write_http() {
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &http_servers()).unwrap();

        let content = fs::read_to_string(dir.path().join(".factory/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        assert_eq!(
            parsed["mcpServers"]["linear"]["type"].as_str().unwrap(),
            "http"
        );
    }

    #[test]
    fn test_write_sse_keeps_sse_type() {
        let mut servers = Map::new();
        servers.insert(
            "legacy".to_string(),
            json!({"type":"sse","url":"https://example.com/sse"}),
        );
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(dir.path().join(".factory/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(parsed["mcpServers"]["legacy"]["type"], "sse");
    }

    #[test]
    fn test_sse_round_trips_through_discovery() {
        let mut servers = Map::new();
        servers.insert(
            "legacy".to_string(),
            json!({"type":"sse","url":"https://example.com/sse"}),
        );
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &servers).unwrap();

        let discovered = Droid.discover_mcp_servers(dir.path());
        assert_eq!(discovered["legacy"], servers["legacy"]);
    }

    fn oauth_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "remote".to_string(),
            json!({"type":"http","url":"https://api.example.com/mcp","oauth":{"clientId":"c","scope":"read write","callbackPort":8787}}),
        );
        s
    }

    #[test]
    fn test_oauth_scope_written_as_scopes_array() {
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &oauth_servers()).unwrap();

        let content = fs::read_to_string(dir.path().join(".factory/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(
            parsed["mcpServers"]["remote"]["oauth"],
            json!({"clientId":"c","scopes":["read","write"],"callbackPort":8787})
        );
    }

    #[test]
    fn test_oauth_scope_round_trips_to_canonical_scope() {
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &oauth_servers()).unwrap();

        let discovered = Droid.discover_mcp_servers(dir.path());
        assert_eq!(discovered["remote"], oauth_servers()["remote"]);
    }

    #[test]
    fn test_sse_oauth_scope_written_as_scopes_array() {
        let mut servers = Map::new();
        servers.insert(
            "legacy".to_string(),
            json!({"type":"sse","url":"https://example.com/sse","oauth":{"scope":"read"}}),
        );
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(dir.path().join(".factory/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(parsed["mcpServers"]["legacy"]["oauth"], json!({"scopes":["read"]}));
    }

    #[test]
    fn test_blank_oauth_scope_writes_no_scopes() {
        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            json!({"type":"http","url":"https://x/mcp","oauth":{"clientId":"c","scope":"  "}}),
        );
        let dir = tempdir().unwrap();
        Droid.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(dir.path().join(".factory/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(parsed["mcpServers"]["remote"]["oauth"], json!({"clientId":"c"}));
    }

    #[test]
    fn test_hand_written_scopes_array_is_read_as_canonical() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".factory")).unwrap();
        fs::write(
            dir.path().join(".factory/mcp.json"),
            r#"{"mcpServers":{"remote":{"type":"http","url":"https://x/mcp","oauth":{"clientId":"c","authorizationServerIssuer":"https://auth.x","scopes":["a","b"]}}}}"#,
        )
        .unwrap();

        let discovered = Droid.discover_mcp_servers(dir.path());
        assert_eq!(
            discovered["remote"]["oauth"],
            json!({"clientId":"c","authorizationServerIssuer":"https://auth.x","scope":"a b"})
        );
    }

    // ── Hook sync ───────────────────────────────────────────────────────────

    fn cmd_hook(name: &str, event: &str, command: &str) -> crate::core::Hook {
        crate::core::Hook {
            name: name.to_string(),
            agent: "droid".to_string(),
            event: event.to_string(),
            matcher: None,
            handler: crate::core::HookHandler::Command {
                command: command.to_string(),
            },
            timeout_sec: None,
            plugin_id: None,
            _author: None,
        }
    }

    #[test]
    fn hook_events_declares_nine_events() {
        assert_eq!(Droid.hook_events().len(), 9);
    }

    #[test]
    fn hook_sync_writes_dedicated_file() {
        let dir = tempdir().unwrap();
        let hooks = vec![cmd_hook("hi", "SessionStart", "echo hi")];
        let written = Droid.sync_hooks(dir.path(), &hooks).unwrap();

        let path = dir.path().join(".factory/hooks.json");
        assert!(path.exists());
        assert!(written.iter().any(|w| w.ends_with("hooks.json")));

        let raw = fs::read_to_string(&path).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        let handler = &v["hooks"]["SessionStart"][0]["hooks"][0];
        assert_eq!(handler["type"], "command");
        assert_eq!(handler["command"], "echo hi");
    }

    #[test]
    fn hook_sync_removes_legacy_hooks_subdirectory_file() {
        let dir = tempdir().unwrap();
        let legacy_dir = dir.path().join(".factory/hooks");
        fs::create_dir_all(&legacy_dir).unwrap();
        fs::write(legacy_dir.join("hooks.json"), "{}").unwrap();

        Droid.sync_hooks(dir.path(), &[]).unwrap();

        assert!(!legacy_dir.join("hooks.json").exists());
    }
}
