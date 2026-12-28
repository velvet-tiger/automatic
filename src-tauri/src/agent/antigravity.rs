use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::{discover_mcp_servers_from_json, Agent};

/// Google Antigravity agent — stores skills under
/// `<project>/.agents/skills/<name>/SKILL.md`.
///
/// An Antigravity CLI now exists alongside the IDE and shares the same
/// harness and config (both MCP config files below and, per Google's own
/// docs, the instruction file) — one `Antigravity` implementation correctly
/// covers both.
///
/// ## Project instructions
///
/// Antigravity reads `GEMINI.md` and `AGENTS.md` at the project root.
/// Automatic writes `GEMINI.md` (see `project_file_name`).  Global
/// instructions also live in `~/.gemini/GEMINI.md`, shared with Gemini CLI.
///
/// In addition, Antigravity has a rules system: individual Markdown files in
/// `.agents/rules/` (workspace) activated manually, always-on, by model
/// decision, or by glob pattern.  Rule syncing is not currently supported by
/// Automatic.
///
/// Note: `.agent/rules/` is retained for backward compatibility.
///
/// ## Skills
///
/// Workspace skills: `<project>/.agents/skills/<name>/SKILL.md` ✓
/// Global (user-installed) skills: `~/.gemini/config/skills/<name>/SKILL.md`
///                   and, since CLI 1.5.16 / App 2.36.0, the shared
///                   `~/.agents/skills/<name>/SKILL.md`.  When both hold a
///                   skill of the same name, the `~/.gemini` copy wins.
///                   (Neither is synced by Automatic — managed globally.)
/// Built-in skills ship from `~/.gemini/antigravity/builtin/skills/` (IDE)
/// and `~/.gemini/antigravity-cli/builtin/skills/` (CLI) — Automatic never
/// touches either.
///
/// Note: `.agent/skills/` is retained for backward compatibility.
///
/// ## MCP config
///
/// Antigravity reads MCP servers from two files (per Google's own docs):
///
/// - Project scope: `<project>/.agents/mcp_config.json`
/// - Global scope:  `~/.gemini/config/mcp_config.json` (shared with the
///   Antigravity CLI)
///
/// Both files use the `mcpServers` root key.  Stdio entries are the standard
/// `{command, args, env}` shape with no explicit `type`.  Remote entries put
/// the endpoint in **`serverUrl`** (the docs also accept `url`, but not
/// `httpUrl`) and may carry `headers`, `authProviderType`, `oauth`,
/// `disabled`, and `disabledTools`.  Automatic writes `serverUrl` and reads
/// both.
///
/// Remote servers must use Streamable HTTP.  The legacy HTTP+SSE transport is
/// not supported, so every writer leaves SSE servers out and
/// `mcp_unsupported_reason` tells the user why.
///
/// ```json
/// {
///   "mcpServers": {
///     "local":  { "command": "npx", "args": ["-y", "..."] },
///     "remote": { "serverUrl": "https://example/mcp", "headers": {"X-Api-Key": "..."} }
///   }
/// }
/// ```
///
/// Antigravity CLI 1.6.2 also accepts comments, trailing commas and a byte
/// order mark in the global file.  Automatic ignores a BOM when it reads the
/// file.  It refuses a file with comments or trailing commas, because
/// rewriting that file would drop them.
///
/// **Caveat:** Google's docs do not describe environment-variable
/// interpolation in either file.  Automatic still writes the shared
/// `${VAR}` placeholder for inherited env vars — the raw secret never
/// reaches disk — but if Antigravity does not interpolate, the child MCP
/// server will receive the literal `${VAR}` string.  Users must be told to
/// verify.  `.agents/` is the shared skills hub every agent reads from, so
/// `owned_config_paths` names `.agents/mcp_config.json` **specifically** —
/// listing `.agents/` wholesale would let cleanup delete the hub.
pub struct Antigravity;

/// Project-scope MCP config file: `<project>/.agents/mcp_config.json`.
fn project_mcp_config_path(dir: &Path) -> PathBuf {
    dir.join(".agents").join("mcp_config.json")
}

fn is_sse(server: &Value) -> bool {
    server.get("type").and_then(|v| v.as_str()) == Some("sse")
}

/// Render a server map into Antigravity's shape, leaving out SSE servers.
///
/// Antigravity reads every remote entry as Streamable HTTP, so a server that
/// offers only SSE would be written and then fail to connect.
fn render_antigravity_servers(servers: &Map<String, Value>) -> Map<String, Value> {
    servers
        .iter()
        .filter(|(_, config)| !is_sse(config))
        .map(|(name, config)| (name.clone(), render_antigravity_entry(config)))
        .collect()
}

/// Render one canonical MCP entry into Antigravity's shape.
///
/// - stdio: strip `type`/`enabled`/`timeout`; pass through `command`, `args`,
///   `env`.
/// - remote: drop `type` (the presence of `serverUrl` identifies remote in
///   Antigravity's format) and rename `url` → `serverUrl`.  `headers`,
///   `authProviderType`, `oauth`, `disabled`, and `disabledTools` pass
///   through unchanged when present.
fn render_antigravity_entry(config: &Value) -> Value {
    let transport = config
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("stdio");

    let mut server = config.clone();
    let Some(obj) = server.as_object_mut() else {
        return server;
    };

    if transport == "stdio" {
        obj.remove("type");
        obj.remove("enabled");
        obj.remove("timeout");
    } else {
        // http — Antigravity does not use `type`; `serverUrl` marks it.
        // SSE never reaches here: `render_antigravity_servers` leaves it out.
        obj.remove("type");
        obj.remove("enabled");
        obj.remove("timeout");
        if let Some(url) = obj.remove("url") {
            obj.insert("serverUrl".to_string(), url);
        }
    }

    server
}

/// Normalise one Antigravity entry back into the canonical Automatic shape.
///
/// `serverUrl` → `url`, and a remote entry with no `type` gets
/// `type: "http"`.  Antigravity accepts `url` as well as `serverUrl`, and it
/// speaks only Streamable HTTP, so either key marks an http server.  When both
/// keys are present, `serverUrl` wins.
fn normalise_antigravity_entry(config: Value) -> Value {
    let Value::Object(mut obj) = config else {
        return config;
    };
    if let Some(server_url) = obj.remove("serverUrl") {
        obj.insert("url".to_string(), server_url);
    }
    if obj.contains_key("url") {
        obj.entry("type".to_string())
            .or_insert(Value::String("http".to_string()));
    }
    Value::Object(obj)
}

impl Agent for Antigravity {
    // ── Identity ────────────────────────────────────────────────────────

    fn id(&self) -> &'static str {
        "antigravity"
    }

    fn label(&self) -> &'static str {
        "Antigravity (Beta)"
    }

    fn config_description(&self) -> &'static str {
        "GEMINI.md, .agents/mcp_config.json"
    }

    fn project_file_name(&self) -> &'static str {
        // Antigravity also loads AGENTS.md, but Automatic keeps writing
        // GEMINI.md. Switching would move every existing project's
        // instructions to a new file, so it needs a first-hand test first.
        // Global rules also live in ~/.gemini/GEMINI.md, shared with Gemini CLI.
        "GEMINI.md"
    }

    // ── Capabilities ────────────────────────────────────────────────────

    fn capabilities(&self) -> super::AgentCapabilities {
        super::AgentCapabilities {
            agents: false,
            global_mcp_servers: true,
            ..Default::default()
        }
    }

    // ── MCP note ────────────────────────────────────────────────────────

    fn mcp_note(&self) -> Option<&'static str> {
        Some(
            "Antigravity reads project MCP from .agents/mcp_config.json and global MCP from \
             ~/.gemini/config/mcp_config.json. Automatic leaves out legacy SSE servers because \
             Antigravity supports only Streamable HTTP for remote servers. Environment variable \
             interpolation is not \
             documented for either file, so any ${VAR} placeholder Automatic writes may reach \
             the child server as a literal string \u{2014} verify server env after sync. The \
             Antigravity App loads .agents/mcp_config.json only after you trust the folder. \
             Untrusted folders open in Restricted Mode. The Antigravity CLI asks for trust when \
             it starts. Automatic does not set that trust for you.",
        )
    }

    // ── Detection ───────────────────────────────────────────────────────

    fn detect_in(&self, dir: &Path) -> bool {
        // GEMINI.md is shared with Gemini CLI so we cannot use it as a sole
        // marker — a Gemini-specific indicator must also be present.
        // The .antigravity/ directory is created by the Antigravity app itself
        // and is the most reliable project-level signal.
        dir.join(".antigravity").is_dir()
    }

    fn skill_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".agents").join("skills")]
    }

    // ── Cleanup ─────────────────────────────────────────────────────────

    /// Names `.agents/mcp_config.json` **specifically** — never `.agents/`
    /// wholesale.  The `.agents/` directory is the shared skills hub every
    /// agent reads from; listing it here would let cleanup delete the hub
    /// the first time Antigravity was removed from a project.
    fn owned_config_paths(&self, dir: &Path) -> Vec<PathBuf> {
        vec![project_mcp_config_path(dir)]
    }

    // ── Config writing ──────────────────────────────────────────────────

    fn mcp_unsupported_reason(&self, server: &Value) -> Option<String> {
        is_sse(server).then(|| {
            "Antigravity does not support the legacy SSE transport. Use the server's streamable \
             HTTP URL."
                .to_string()
        })
    }

    fn mcp_start_folder_field(&self) -> Option<&'static str> {
        Some("cwd")
    }

    fn write_mcp_config(&self, dir: &Path, servers: &Map<String, Value>) -> Result<String, String> {
        let path = project_mcp_config_path(dir);

        if let Some(parent) = path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
            }
        }

        let output = json!({ "mcpServers": Value::Object(render_antigravity_servers(servers)) });
        let content =
            serde_json::to_string_pretty(&output).map_err(|e| format!("JSON error: {}", e))?;
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write {}: {}", path.display(), e))?;

        Ok(path.display().to_string())
    }

    fn global_mcp_target(&self) -> Option<super::GlobalMcpTarget> {
        let home = super::home_dir()?;
        Some(super::GlobalMcpTarget {
            path: home.join(".gemini").join("config").join("mcp_config.json"),
            reload_note: None,
        })
    }

    fn write_global_mcp_config(
        &self,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<super::GlobalMcpWriteReport, String> {
        let Some(target) = self.global_mcp_target() else {
            return Err(
                "Home directory not available for Antigravity global MCP write".to_string(),
            );
        };

        // Mirror the project writer's dialect: strip type/enabled/timeout for
        // stdio, drop `type` and rename `url` → `serverUrl` for remote, and
        // leave SSE out.  The shared merge helper preserves every
        // user-authored entry outside Automatic's previously-managed set.
        let rendered = render_antigravity_servers(desired);

        super::merge_global_mcp_entries_json(&target.path, "mcpServers", &rendered, previously_managed)
    }

    // ── Discovery ───────────────────────────────────────────────────────

    fn discover_mcp_servers(&self, dir: &Path) -> Map<String, Value> {
        let path = project_mcp_config_path(dir);
        if !path.exists() {
            return Map::new();
        }
        discover_mcp_servers_from_json(&path, "mcpServers", normalise_antigravity_entry)
    }

    fn detect_global_install(&self) -> bool {
        std::path::Path::new("/Applications/Antigravity.app").exists()
    }

    fn discover_global_mcp_servers(&self) -> Map<String, Value> {
        let Some(home) = super::home_dir() else {
            return Map::new();
        };
        // ~/.gemini/config/mcp_config.json — shared by the Antigravity IDE
        // and the Antigravity CLI.
        let path = home.join(".gemini").join("config").join("mcp_config.json");
        discover_mcp_servers_from_json(&path, "mcpServers", normalise_antigravity_entry)
    }

    fn discover_global_mcp_entry_names(&self) -> std::collections::HashSet<String> {
        let Some(home) = super::home_dir() else {
            return std::collections::HashSet::new();
        };
        let path = home.join(".gemini").join("config").join("mcp_config.json");
        super::read_global_mcp_entry_names_json(&path, "mcpServers")
    }
}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn test_detect_on_antigravity_dir() {
        let dir = tempdir().unwrap();
        assert!(!Antigravity.detect_in(dir.path()));

        // The .antigravity/ directory is created by the Antigravity app itself.
        fs::create_dir_all(dir.path().join(".antigravity")).unwrap();
        assert!(Antigravity.detect_in(dir.path()));
    }

    #[test]
    fn test_mcp_capability_enabled() {
        assert!(Antigravity.capabilities().mcp_servers);
    }

    #[test]
    fn test_mcp_note_is_some() {
        assert!(Antigravity.mcp_note().is_some());
    }

    #[test]
    fn test_note_covers_restricted_mode_and_trust() {
        let note = Antigravity.mcp_note().expect("Antigravity should carry an MCP note");
        assert!(note.contains("Restricted Mode"));
        assert!(note.contains("only after you trust the folder"));
        assert!(note.contains("CLI asks for trust"));
        assert!(note.contains(".agents/mcp_config.json"));
        assert!(note.contains("Automatic does not set that trust"));
    }

    #[test]
    fn test_owned_config_paths_names_only_mcp_config_json() {
        let dir = tempdir().unwrap();
        let paths = Antigravity.owned_config_paths(dir.path());

        assert_eq!(paths, vec![dir.path().join(".agents/mcp_config.json")]);
        assert!(
            !paths.contains(&dir.path().join(".agents")),
            ".agents/ is the shared skills hub \u{2014} cleanup must never delete it"
        );
    }

    #[test]
    fn test_write_creates_agents_dir_and_writes_mcp_config_json() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "sequential-thinking".to_string(),
            json!({"command": "npx", "args": ["-y", "@modelcontextprotocol/server-sequential-thinking"]}),
        );

        let path = Antigravity
            .write_mcp_config(dir.path(), &servers)
            .expect("write");
        assert_eq!(path, dir.path().join(".agents/mcp_config.json").display().to_string());

        let content = fs::read_to_string(dir.path().join(".agents/mcp_config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(
            parsed["mcpServers"]["sequential-thinking"]["command"]
                .as_str()
                .unwrap(),
            "npx"
        );
    }

    #[test]
    fn test_write_stdio_strips_type_enabled_timeout() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "srv".to_string(),
            json!({
                "type": "stdio",
                "command": "/usr/local/bin/srv",
                "args": ["--flag"],
                "enabled": true,
                "timeout": 30
            }),
        );

        Antigravity.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(dir.path().join(".agents/mcp_config.json")).unwrap();
        let entry = &serde_json::from_str::<Value>(&content).unwrap()["mcpServers"]["srv"];

        assert!(entry.get("type").is_none(), "stdio has no `type` in the vendor format");
        assert!(entry.get("enabled").is_none());
        assert!(entry.get("timeout").is_none());
        assert_eq!(entry["command"].as_str().unwrap(), "/usr/local/bin/srv");
    }

    #[test]
    fn test_write_remote_renames_url_to_server_url_and_drops_type() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "linear".to_string(),
            json!({
                "type": "http",
                "url": "https://mcp.linear.app/mcp",
                "headers": { "X-Client": "automatic" }
            }),
        );

        Antigravity.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(dir.path().join(".agents/mcp_config.json")).unwrap();
        let entry = &serde_json::from_str::<Value>(&content).unwrap()["mcpServers"]["linear"];

        assert!(entry.get("type").is_none(), "Antigravity has no `type` \u{2014} `serverUrl` marks remote");
        assert!(entry.get("url").is_none(), "`url` must be renamed to `serverUrl`");
        assert!(entry.get("httpUrl").is_none(), "`httpUrl` is a different vendor's key");
        assert_eq!(entry["serverUrl"].as_str().unwrap(), "https://mcp.linear.app/mcp");
        assert_eq!(entry["headers"]["X-Client"].as_str().unwrap(), "automatic");
    }

    #[test]
    fn test_write_overwrites_existing_file() {
        // Owned file — no merging semantics.  A second sync must produce a
        // file that reflects the second server list exactly.
        let dir = tempdir().unwrap();
        let mut first = Map::new();
        first.insert("a".to_string(), json!({"command": "a"}));
        Antigravity.write_mcp_config(dir.path(), &first).unwrap();

        let mut second = Map::new();
        second.insert("b".to_string(), json!({"command": "b"}));
        Antigravity.write_mcp_config(dir.path(), &second).unwrap();

        let content = fs::read_to_string(dir.path().join(".agents/mcp_config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert!(parsed["mcpServers"].get("a").is_none());
        assert_eq!(parsed["mcpServers"]["b"]["command"].as_str().unwrap(), "b");
    }

    #[test]
    fn test_discover_normalises_server_url_back_to_url_with_http_type() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".agents")).unwrap();
        fs::write(
            dir.path().join(".agents/mcp_config.json"),
            r#"{
              "mcpServers": {
                "local":  { "command": "srv", "args": ["--x"] },
                "remote": { "serverUrl": "https://example/mcp", "headers": {"a": "b"} }
              }
            }"#,
        )
        .unwrap();

        let servers = Antigravity.discover_mcp_servers(dir.path());
        assert_eq!(servers["local"]["command"].as_str().unwrap(), "srv");
        assert_eq!(servers["remote"]["url"].as_str().unwrap(), "https://example/mcp");
        assert_eq!(servers["remote"]["type"].as_str().unwrap(), "http");
        assert!(servers["remote"].get("serverUrl").is_none());
    }

    #[test]
    fn test_discover_reads_url_as_an_http_server() {
        // The docs accept `url` as well as `serverUrl`.  A hand-written `url`
        // entry must be read as remote, not as a stdio entry with no command.
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".agents")).unwrap();
        fs::write(
            dir.path().join(".agents/mcp_config.json"),
            r#"{
              "mcpServers": {
                "plain": { "url": "https://example/mcp" },
                "both":  { "url": "https://ignored/mcp", "serverUrl": "https://kept/mcp" }
              }
            }"#,
        )
        .unwrap();

        let servers = Antigravity.discover_mcp_servers(dir.path());
        assert_eq!(servers["plain"]["url"].as_str().unwrap(), "https://example/mcp");
        assert_eq!(servers["plain"]["type"].as_str().unwrap(), "http");
        assert_eq!(servers["both"]["url"].as_str().unwrap(), "https://kept/mcp");
        assert_eq!(servers["both"]["type"].as_str().unwrap(), "http");
    }

    #[test]
    fn test_discover_leaves_stdio_entries_without_a_type() {
        let entry = normalise_antigravity_entry(json!({"command": "srv"}));
        assert!(entry.get("type").is_none());
        assert!(entry.get("url").is_none());
    }

    #[test]
    fn test_sse_server_is_unsupported_with_a_reason() {
        let reason = Antigravity
            .mcp_unsupported_reason(&json!({"type": "sse", "url": "https://example/sse"}))
            .expect("SSE must be refused");
        assert!(reason.contains("SSE"), "{reason}");

        assert!(Antigravity
            .mcp_unsupported_reason(&json!({"type": "http", "url": "https://example/mcp"}))
            .is_none());
        assert!(Antigravity
            .mcp_unsupported_reason(&json!({"command": "srv"}))
            .is_none());
    }

    #[test]
    fn test_project_write_leaves_sse_servers_out() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "legacy".to_string(),
            json!({"type": "sse", "url": "https://example/sse"}),
        );
        servers.insert(
            "modern".to_string(),
            json!({"type": "http", "url": "https://example/mcp"}),
        );

        Antigravity.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(dir.path().join(".agents/mcp_config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert!(parsed["mcpServers"].get("legacy").is_none(), "{content}");
        assert_eq!(
            parsed["mcpServers"]["modern"]["serverUrl"].as_str().unwrap(),
            "https://example/mcp"
        );
    }

    #[test]
    fn test_global_write_leaves_sse_servers_out() {
        let _home = crate::core::temp_test_home();
        let mut desired = Map::new();
        desired.insert(
            "legacy".to_string(),
            json!({"type": "sse", "url": "https://example/sse"}),
        );
        desired.insert("local".to_string(), json!({"command": "srv"}));

        let report = Antigravity
            .write_global_mcp_config(&desired, &[])
            .expect("global write");
        assert!(!report.written.contains(&"legacy".to_string()), "{report:?}");

        let path = Antigravity.global_mcp_target().unwrap().path;
        let parsed: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(parsed["mcpServers"].get("legacy").is_none());
        assert_eq!(parsed["mcpServers"]["local"]["command"].as_str().unwrap(), "srv");
    }

    #[test]
    fn test_global_write_merges_into_a_bom_file() {
        let _home = crate::core::temp_test_home();
        let path = Antigravity.global_mcp_target().unwrap().path;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "\u{feff}{\"mcpServers\": {\"old\": {\"command\": \"x\"}}}",
        )
        .unwrap();

        let mut desired = Map::new();
        desired.insert("local".to_string(), json!({"command": "srv"}));
        let report = Antigravity
            .write_global_mcp_config(&desired, &[])
            .expect("a BOM file merges");
        assert!(report.written.contains(&"local".to_string()), "{report:?}");

        let parsed: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(parsed["mcpServers"]["old"]["command"], json!("x"));
        assert_eq!(parsed["mcpServers"]["local"]["command"], json!("srv"));
    }

    #[test]
    fn test_global_write_refuses_a_commented_file_and_leaves_it_unchanged() {
        let _home = crate::core::temp_test_home();
        let path = Antigravity.global_mcp_target().unwrap().path;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = "{\n  // my own servers\n  \"mcpServers\": {}\n}\n";
        fs::write(&path, original).unwrap();

        let mut desired = Map::new();
        desired.insert("local".to_string(), json!({"command": "srv"}));
        let err = Antigravity
            .write_global_mcp_config(&desired, &[])
            .expect_err("a commented file is refused");
        assert!(err.contains(&path.display().to_string()), "{err}");
        assert!(err.contains("comments or trailing commas"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }

    #[test]
    fn test_global_discovery_reads_a_bom_file_and_returns_empty_for_comments() {
        let _home = crate::core::temp_test_home();
        let path = Antigravity.global_mcp_target().unwrap().path;
        fs::create_dir_all(path.parent().unwrap()).unwrap();

        fs::write(
            &path,
            "\u{feff}{\"mcpServers\": {\"local\": {\"command\": \"srv\"}}}",
        )
        .unwrap();
        let found = Antigravity.discover_global_mcp_servers();
        assert_eq!(found["local"]["command"], json!("srv"));

        fs::write(
            &path,
            "// note\n{\"mcpServers\": {\"local\": {\"command\": \"srv\"}}}",
        )
        .unwrap();
        assert!(Antigravity.discover_global_mcp_servers().is_empty());
    }

    #[test]
    fn test_discover_returns_empty_when_file_absent() {
        let dir = tempdir().unwrap();
        assert!(Antigravity.discover_mcp_servers(dir.path()).is_empty());
    }

    #[test]
    fn test_round_trip_write_then_discover_preserves_shape() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "stdio".to_string(),
            json!({"command": "srv", "args": ["--x"]}),
        );
        servers.insert(
            "remote".to_string(),
            json!({"type": "http", "url": "https://example/mcp"}),
        );

        Antigravity.write_mcp_config(dir.path(), &servers).unwrap();
        let discovered = Antigravity.discover_mcp_servers(dir.path());

        assert_eq!(discovered["stdio"]["command"].as_str().unwrap(), "srv");
        assert_eq!(discovered["remote"]["url"].as_str().unwrap(), "https://example/mcp");
        assert_eq!(discovered["remote"]["type"].as_str().unwrap(), "http");
    }

    #[test]
    fn test_skill_sync() {
        let dir = tempdir().unwrap();
        let skills = vec![("my-skill".to_string(), "# My Skill\n".to_string())];
        let selected = vec!["my-skill".to_string()];

        let written = Antigravity
            .sync_skills(dir.path(), &skills, &selected, &[])
            .unwrap();
        assert_eq!(written.len(), 1);

        let content =
            fs::read_to_string(dir.path().join(".agents/skills/my-skill/SKILL.md")).unwrap();
        assert_eq!(content, "# My Skill\n");
    }
}
