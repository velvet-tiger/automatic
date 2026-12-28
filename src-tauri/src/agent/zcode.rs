use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::{discover_mcp_servers_from_json, discover_mcp_servers_from_json_at, Agent};

/// Z Code agent — Z.ai's desktop Agentic Development Environment
/// (<https://zcode.z.ai>).
///
/// - **Instructions** — `AGENTS.md` at the workspace root, shared with Codex,
///   Cursor and others.  Z Code itself prepends the user's global
///   `~/.zcode/AGENTS.md`; `CLAUDE.md` is only a one-time onboarding migration
///   source on Z Code's side, so no legacy migration is needed here.
/// - **Skills** — Claude-compatible `SKILL.md` folders under `.zcode/skills/`
///   (workspace) and `~/.zcode/skills/` (global).
/// - **MCP** — merged into the shared `.zcode/config.json` under the nested
///   `mcp.servers` key.  The vendor documents `mcp.servers` as the load-path
///   key for `.zcode/config.json` (workspace) and `~/.zcode/cli/config.json`
///   (user).  Z Code's Full-configuration paste box also accepts a bare
///   server map or a top-level `mcpServers` wrapper, but the file parser only
///   loads `mcp.servers`, so Automatic reads and writes that shape.
/// - **Hooks / commands / sub-agents** — deliberately off.  Z Code ignores
///   project-level hooks for security (only `~/.zcode/cli/config.json` hooks
///   execute), and the workspace-level command and sub-agent paths are
///   undocumented (sub-agents are user-level `~/.zcode/agents/`, beta at
///   workspace scope).
pub struct ZCode;

impl Agent for ZCode {
    // ── Identity ────────────────────────────────────────────────────────

    fn id(&self) -> &'static str {
        "zcode"
    }

    fn label(&self) -> &'static str {
        "Z Code (Beta)"
    }

    fn config_description(&self) -> &'static str {
        ".zcode/config.json"
    }

    fn project_file_name(&self) -> &'static str {
        "AGENTS.md"
    }

    // ── Detection ───────────────────────────────────────────────────────

    fn detect_global_install(&self) -> bool {
        super::cli_available("zcode")
            || super::home_dir()
                .map(|h| h.join(".zcode").exists())
                .unwrap_or(false)
    }

    fn detect_in(&self, dir: &Path) -> bool {
        // `.zcode/` is Z Code's canonical workspace marker directory.  Do NOT
        // match on `AGENTS.md` alone — that file is shared with Codex CLI,
        // Cursor, Warp and others and would produce false positives.
        dir.join(".zcode").is_dir()
    }

    fn skill_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".zcode").join("skills")]
    }

    /// `.zcode/` is Z Code's alone: `config.json` and skills.
    fn owned_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".zcode")]
    }

    fn extra_global_skill_dirs(&self) -> Vec<PathBuf> {
        match super::home_dir() {
            Some(home) => vec![home.join(".zcode").join("skills")],
            None => vec![],
        }
    }

    // ── Capabilities ────────────────────────────────────────────────────

    /// Sub-agents stay off until Z Code documents a workspace-level agents
    /// directory (currently user-level `~/.zcode/agents/` only, with
    /// workspace support in beta).  Commands and hooks are off for the same
    /// reason: the workspace commands path is undocumented, and Z Code
    /// refuses to execute project-level hooks at all.
    fn capabilities(&self) -> super::AgentCapabilities {
        super::AgentCapabilities {
            agents: false,
            global_mcp_servers: true,
            ..Default::default()
        }
    }

    fn mcp_note(&self) -> Option<&'static str> {
        Some(
            "Z Code merges MCP servers into the shared .zcode/config.json \
             under the nested mcp.servers key. Z Code connects each workspace \
             MCP server only after you trust it in Settings > MCP Servers, and \
             again after its entry changes. Automatic does not set that trust \
             for you. Project-level hooks in that file are ignored by \
             Z Code for security. Commands and sub-agents are user-level \
             only (~/.zcode/), and Automatic does not sync them.",
        )
    }

    // ── Config writing ──────────────────────────────────────────────────

    fn mcp_merge_inputs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".zcode").join("config.json")]
    }

    fn write_mcp_config(&self, dir: &Path, servers: &Map<String, Value>) -> Result<String, String> {
        let zcode_dir = dir.join(".zcode");
        if !zcode_dir.exists() {
            fs::create_dir_all(&zcode_dir)
                .map_err(|e| format!("Failed to create .zcode/: {}", e))?;
        }

        let path = zcode_dir.join("config.json");

        // Read existing config to preserve non-MCP keys.  A file we cannot
        // parse is an error rather than an empty starting point: the user's
        // own settings (and any hooks config) live here too.
        let mut root = super::read_mergeable_json_object(&path)?;

        // Z Code's server shape matches Claude Code's: stdio entries carry
        // `command`/`args`/`env` with no `type`, remote entries carry
        // `type`/`url`/`headers`.
        let mut zcode_servers = Map::new();
        for (name, config) in servers {
            let transport = config
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("stdio");

            let mut server = config.clone();
            if let Some(obj) = server.as_object_mut() {
                obj.remove("enabled");
                obj.remove("timeout");
                if transport == "http" || transport == "sse" {
                    // Keep type/url/headers, remove command/args that don't apply
                    obj.remove("command");
                    obj.remove("args");
                } else {
                    obj.remove("type");
                }
            }
            zcode_servers.insert(name.clone(), server);
        }

        // Migrate away any legacy top-level `mcpServers` block written by an
        // older Automatic.  Z Code's file parser never loaded that key, so
        // dropping it now cleans up dead state; the desired servers are
        // written at `mcp.servers` where Z Code will actually read them.
        root.remove("mcpServers");

        // Merge the desired servers into `mcp.servers` while preserving any
        // other keys inside `mcp` (e.g. future `mcp.timeout`).  A present-
        // but-not-object `mcp` value is an error rather than a clobber.
        let mut mcp_obj = match root.remove("mcp") {
            Some(Value::Object(m)) => m,
            Some(_) => {
                return Err(format!(
                    "{} contains a non-object value under \"mcp\" \u{2014} refusing to overwrite",
                    path.display()
                ));
            }
            None => Map::new(),
        };
        mcp_obj.insert("servers".to_string(), Value::Object(zcode_servers));
        root.insert("mcp".to_string(), Value::Object(mcp_obj));

        let content = serde_json::to_string_pretty(&Value::Object(root))
            .map_err(|e| format!("JSON error: {}", e))?;
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write .zcode/config.json: {}", e))?;

        Ok(path.display().to_string())
    }

    fn global_mcp_target(&self) -> Option<super::GlobalMcpTarget> {
        let home = super::home_dir()?;
        Some(super::GlobalMcpTarget {
            // Per the vendor's load-path table, the user-scope native config
            // Z Code actually reads is `~/.zcode/cli/config.json`, under the
            // nested `mcp.servers` key.  `~/.zcode/config.json` is not in the
            // table at all.
            path: home.join(".zcode").join("cli").join("config.json"),
            reload_note: Some("ZCode connects to new servers at session start."),
        })
    }

    fn write_global_mcp_config(
        &self,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<super::GlobalMcpWriteReport, String> {
        let Some(target) = self.global_mcp_target() else {
            return Err("Home directory not available for Z Code global MCP write".to_string());
        };

        // Mirror the project writer's dialect: strip enabled/timeout, drop
        // command/args on http/sse, drop type on stdio.
        let mut rendered = Map::new();
        for (name, config) in desired {
            let transport = config
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("stdio");

            let mut server = config.clone();
            if let Some(obj) = server.as_object_mut() {
                obj.remove("enabled");
                obj.remove("timeout");
                if transport == "http" || transport == "sse" {
                    obj.remove("command");
                    obj.remove("args");
                } else {
                    obj.remove("type");
                }
            }
            rendered.insert(name.clone(), server);
        }

        super::merge_global_mcp_entries_json_at(
            &target.path,
            &["mcp", "servers"],
            &rendered,
            previously_managed,
        )
    }

    // ── Discovery ───────────────────────────────────────────────────────

    fn discover_mcp_servers(&self, dir: &Path) -> Map<String, Value> {
        let path = dir.join(".zcode").join("config.json");
        if !path.exists() {
            return Map::new();
        }
        // Primary: nested `mcp.servers`, the shape Z Code's file parser
        // actually loads.
        let mut servers = discover_mcp_servers_from_json_at(&path, &["mcp", "servers"], |v| v);
        // Legacy fallback: top-level `mcpServers`, written by shipped versions
        // of Automatic before the key was corrected.  Additive so recovery
        // still works if a user's registry is wiped; nested entries win.
        for (name, config) in discover_mcp_servers_from_json(&path, "mcpServers", |v| v) {
            servers.entry(name).or_insert(config);
        }
        servers
    }

    fn discover_global_mcp_servers(&self) -> Map<String, Value> {
        let Some(home) = super::home_dir() else {
            return Map::new();
        };
        // Primary: the CLI config's native `mcp.servers` key — the write
        // target after the key fix, and what Z Code itself loads.
        let cli_config = home.join(".zcode").join("cli").join("config.json");
        let mut servers =
            discover_mcp_servers_from_json_at(&cli_config, &["mcp", "servers"], |v| v);
        // Legacy fallback: the CLI config under top-level `mcpServers`.
        for (name, config) in discover_mcp_servers_from_json(&cli_config, "mcpServers", |v| v) {
            servers.entry(name).or_insert(config);
        }
        // Legacy fallback: the desktop config file where earlier Automatic
        // wrote the global entries.  Not in Z Code's load-path table but a
        // user's older Automatic-managed servers may still be here.
        for (name, config) in discover_mcp_servers_from_json(
            &home.join(".zcode").join("config.json"),
            "mcpServers",
            |v| v,
        ) {
            servers.entry(name).or_insert(config);
        }
        servers
    }

    fn discover_global_mcp_entry_names(&self) -> std::collections::HashSet<String> {
        // Drift compares against the file Automatic actually writes
        // (`global_mcp_target` -> `~/.zcode/cli/config.json`, `mcp.servers`
        // key), not the multi-source discovery list used for imports.
        let Some(home) = super::home_dir() else {
            return std::collections::HashSet::new();
        };
        let path = home.join(".zcode").join("cli").join("config.json");
        super::read_global_mcp_entry_names_json_at(&path, &["mcp", "servers"])
    }

    // ── Cleanup ─────────────────────────────────────────────────────────

    /// Z Code merges into `.zcode/config.json`, which the user's own settings
    /// share.  Strip only the `mcp.servers` map (pruning `mcp` if it ends up
    /// empty) and any legacy top-level `mcpServers` block from earlier
    /// Automatic versions, rather than deleting the whole file.
    /// `owned_config_paths` stays empty for the same reason — the default
    /// cleanup deletes every path listed there.
    fn cleanup_mcp_config(&self, dir: &Path, _managed_names: &[String]) -> Vec<String> {
        let path = dir.join(".zcode").join("config.json");
        if !path.exists() {
            return vec![];
        }
        let raw = match fs::read_to_string(&path) {
            Ok(r) => r,
            Err(_) => return vec![],
        };
        let mut root: Map<String, Value> = match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(m)) => m,
            _ => return vec![],
        };

        let mut changed = false;

        // Strip a legacy top-level `mcpServers` block from earlier Automatic
        // versions.  Z Code never loaded it, but leaving it behind would
        // still be noise the user did not put there.
        if root.remove("mcpServers").is_some() {
            changed = true;
        }

        // Strip the nested `mcp.servers` map; prune `mcp` if empty.
        if let Some(Value::Object(mut mcp_obj)) = root.remove("mcp") {
            if mcp_obj.remove("servers").is_some() {
                changed = true;
            }
            if !mcp_obj.is_empty() {
                root.insert("mcp".to_string(), Value::Object(mcp_obj));
            }
        } else if let Some(other) = root.remove("mcp") {
            // Preserve a non-object `mcp` value so cleanup never mangles
            // unrelated user config.
            root.insert("mcp".to_string(), other);
        }

        if !changed {
            return vec![];
        }
        if root.is_empty() {
            if fs::remove_file(&path).is_ok() {
                return vec![path.display().to_string()];
            }
        } else {
            let content = match serde_json::to_string_pretty(&Value::Object(root)) {
                Ok(c) => c,
                Err(_) => return vec![],
            };
            if fs::write(&path, content).is_ok() {
                return vec![path.display().to_string()];
            }
        }
        vec![]
    }

}

// ── Tests ───────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_note_covers_trust() {
        let note = ZCode.mcp_note().expect("Z Code should carry an MCP note");
        assert!(note.contains("only after you trust it in Settings > MCP Servers"));
        assert!(note.contains("again after its entry changes"));
        assert!(note.contains("Automatic does not set that trust for you."));
    }

    #[test]
    fn test_detect_in_matches_zcode_directory() {
        let dir = tempdir().unwrap();
        assert!(!ZCode.detect_in(dir.path()));

        // AGENTS.md alone must NOT trigger detection (shared with other agents).
        fs::write(dir.path().join("AGENTS.md"), "").unwrap();
        assert!(!ZCode.detect_in(dir.path()));

        // `.zcode/` directory is the canonical workspace marker.
        fs::create_dir(dir.path().join(".zcode")).unwrap();
        assert!(ZCode.detect_in(dir.path()));
    }

    #[test]
    fn test_write_mcp_config_stdio_strips_internal_fields() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "github".to_string(),
            json!({
                "type": "stdio",
                "command": "npx",
                "args": ["@modelcontextprotocol/server-github"],
                "enabled": true,
                "timeout": 30
            }),
        );

        let result = ZCode.write_mcp_config(dir.path(), &servers).unwrap();
        assert!(result.contains(".zcode") && result.contains("config.json"));

        let written = fs::read_to_string(dir.path().join(".zcode").join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&written).unwrap();
        let server = &parsed["mcp"]["servers"]["github"];

        assert_eq!(server["command"], "npx");
        assert!(
            server.get("type").is_none(),
            "stdio entries should not include `type`"
        );
        assert!(
            server.get("enabled").is_none(),
            "internal `enabled` flag should be stripped"
        );
        assert!(
            server.get("timeout").is_none(),
            "internal `timeout` field should be stripped"
        );
        assert!(
            parsed.get("mcpServers").is_none(),
            "writer must not leave a top-level `mcpServers` block behind"
        );
    }

    #[test]
    fn test_write_mcp_config_http_preserves_url() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            json!({
                "type": "http",
                "url": "https://example.com/mcp",
                "headers": { "Authorization": "Bearer tok" },
                "command": "stray"
            }),
        );

        ZCode.write_mcp_config(dir.path(), &servers).unwrap();
        let written = fs::read_to_string(dir.path().join(".zcode").join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&written).unwrap();
        let server = &parsed["mcp"]["servers"]["remote"];

        assert_eq!(server["type"], "http");
        assert_eq!(server["url"], "https://example.com/mcp");
        assert_eq!(server["headers"]["Authorization"], "Bearer tok");
        assert!(
            server.get("command").is_none(),
            "remote entries should not carry stdio fields"
        );
    }

    #[test]
    fn test_write_preserves_existing_config() {
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();

        // The user's own settings — including any hooks config, which Z Code
        // reads only from the user scope but a user may still keep here.
        // A pre-existing `mcp.timeout` sibling must survive the servers
        // write; the servers map itself is Automatic-owned and replaced.
        let existing = json!({
            "hooks": { "enabled": true, "events": {} },
            "theme": "dark",
            "mcp": {
                "timeout": 30,
                "servers": { "old": { "command": "old" } }
            }
        });
        fs::write(
            zcode_dir.join("config.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let mut servers = Map::new();
        servers.insert("github".to_string(), json!({"command": "npx"}));
        ZCode.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(zcode_dir.join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        // Existing non-MCP keys preserved
        assert_eq!(parsed["theme"], "dark");
        assert_eq!(parsed["hooks"]["enabled"], true);
        // Other keys inside `mcp` survive
        assert_eq!(parsed["mcp"]["timeout"], 30);
        // MCP servers replaced wholesale at the nested key
        assert_eq!(parsed["mcp"]["servers"]["github"]["command"], "npx");
        assert!(parsed["mcp"]["servers"]["old"].is_null());
    }

    #[test]
    fn test_write_migrates_legacy_mcpservers_block() {
        // Shipped Automatic wrote to the wrong key.  A next write must drop
        // that legacy block so Z Code stops carrying dead config and there is
        // only one servers list to look at.
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();

        let existing = json!({
            "theme": "dark",
            "mcpServers": { "legacy-github": { "command": "npx" } }
        });
        fs::write(
            zcode_dir.join("config.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let mut servers = Map::new();
        servers.insert("github".to_string(), json!({"command": "npx"}));
        ZCode.write_mcp_config(dir.path(), &servers).unwrap();

        let content = fs::read_to_string(zcode_dir.join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        assert!(
            parsed.get("mcpServers").is_none(),
            "legacy top-level mcpServers block must be dropped on next write"
        );
        assert_eq!(parsed["theme"], "dark");
        assert_eq!(parsed["mcp"]["servers"]["github"]["command"], "npx");
    }

    #[test]
    fn test_write_errors_on_malformed_config() {
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();
        fs::write(zcode_dir.join("config.json"), "{ not json").unwrap();

        let mut servers = Map::new();
        servers.insert("github".to_string(), json!({"command": "npx"}));

        let result = ZCode.write_mcp_config(dir.path(), &servers);
        assert!(result.is_err(), "malformed config must error, not clobber");
        assert_eq!(
            fs::read_to_string(zcode_dir.join("config.json")).unwrap(),
            "{ not json",
            "the malformed file must be left untouched"
        );
    }

    #[test]
    fn test_cleanup_strips_mcp_servers_key() {
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();

        let existing = json!({
            "theme": "dark",
            "mcp": { "servers": { "auto": { "command": "automatic" } } }
        });
        fs::write(
            zcode_dir.join("config.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let removed = ZCode.cleanup_mcp_config(dir.path(), &[]);
        assert_eq!(removed.len(), 1);

        let content = fs::read_to_string(zcode_dir.join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert!(
            parsed.get("mcp").is_none(),
            "empty `mcp` object should be pruned after stripping `servers`"
        );
        assert_eq!(parsed["theme"], "dark");
    }

    #[test]
    fn test_cleanup_preserves_other_mcp_keys() {
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();

        let existing = json!({
            "mcp": {
                "timeout": 30,
                "servers": { "auto": { "command": "automatic" } }
            }
        });
        fs::write(
            zcode_dir.join("config.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let removed = ZCode.cleanup_mcp_config(dir.path(), &[]);
        assert_eq!(removed.len(), 1);

        let content = fs::read_to_string(zcode_dir.join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(parsed["mcp"]["timeout"], 30);
        assert!(parsed["mcp"].get("servers").is_none());
    }

    #[test]
    fn test_cleanup_strips_legacy_mcpservers_block() {
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();

        let existing = json!({
            "theme": "dark",
            "mcpServers": { "legacy": { "command": "old" } }
        });
        fs::write(
            zcode_dir.join("config.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let removed = ZCode.cleanup_mcp_config(dir.path(), &[]);
        assert_eq!(removed.len(), 1);

        let content = fs::read_to_string(zcode_dir.join("config.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        assert!(parsed.get("mcpServers").is_none());
        assert_eq!(parsed["theme"], "dark");
    }

    #[test]
    fn test_cleanup_deletes_empty_file() {
        let dir = tempdir().unwrap();
        let zcode_dir = dir.path().join(".zcode");
        fs::create_dir_all(&zcode_dir).unwrap();

        let existing = json!({
            "mcp": { "servers": { "auto": { "command": "automatic" } } }
        });
        fs::write(
            zcode_dir.join("config.json"),
            serde_json::to_string_pretty(&existing).unwrap(),
        )
        .unwrap();

        let removed = ZCode.cleanup_mcp_config(dir.path(), &[]);
        assert_eq!(removed.len(), 1);
        assert!(!zcode_dir.join("config.json").exists());
    }

    #[test]
    fn test_cleanup_preserves_shared_agents_md() {
        let dir = tempdir().unwrap();
        let agents_md = dir.path().join("AGENTS.md");
        fs::write(&agents_md, "# shared\n").unwrap();

        let removed = ZCode.cleanup_mcp_config(dir.path(), &[]);
        assert!(
            removed.is_empty(),
            "Z Code must not touch AGENTS.md on cleanup"
        );
        assert!(agents_md.exists());
    }

    #[test]
    fn test_discover_mcp_servers_reads_nested_key() {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join(".zcode")).unwrap();
        fs::write(
            dir.path().join(".zcode").join("config.json"),
            r#"{ "mcp": { "servers": { "github": { "command": "npx", "args": ["@modelcontextprotocol/server-github"] } } } }"#,
        )
        .unwrap();

        let servers = ZCode.discover_mcp_servers(dir.path());
        assert!(servers.contains_key("github"));
        assert_eq!(servers["github"]["command"], "npx");
    }

    #[test]
    fn test_discover_mcp_servers_reads_legacy_flat_key() {
        // A user upgrading from a shipped-with-bug version may still have
        // servers in top-level `mcpServers`.  Read them additively so the
        // registry can be recovered from that on-disk state.
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join(".zcode")).unwrap();
        fs::write(
            dir.path().join(".zcode").join("config.json"),
            r#"{ "mcpServers": { "legacy": { "command": "old" } } }"#,
        )
        .unwrap();

        let servers = ZCode.discover_mcp_servers(dir.path());
        assert!(servers.contains_key("legacy"));
    }

    #[test]
    fn test_discover_prefers_nested_on_collision() {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join(".zcode")).unwrap();
        fs::write(
            dir.path().join(".zcode").join("config.json"),
            r#"{
                "mcp": { "servers": { "gh": { "command": "new" } } },
                "mcpServers": { "gh": { "command": "old" } }
            }"#,
        )
        .unwrap();

        let servers = ZCode.discover_mcp_servers(dir.path());
        assert_eq!(servers["gh"]["command"], "new");
    }

    #[test]
    fn test_discover_ignores_bare_map_shape() {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join(".zcode")).unwrap();
        // Z Code's Full-configuration paste box accepts this shape, but the
        // file parser does not, and reading it here would misinterpret other
        // config keys as server definitions.
        fs::write(
            dir.path().join(".zcode").join("config.json"),
            r#"{ "some-server": { "command": "x" }, "theme": "dark" }"#,
        )
        .unwrap();

        let servers = ZCode.discover_mcp_servers(dir.path());
        assert!(servers.is_empty());
    }

    #[test]
    fn test_capabilities() {
        let caps = ZCode.capabilities();
        assert!(caps.skills);
        assert!(caps.instructions);
        assert!(caps.mcp_servers);
        assert!(
            !caps.agents,
            "workspace sub-agents are beta in Z Code and the path is undocumented"
        );
        assert!(
            !caps.commands,
            "workspace commands path is undocumented — user-level only"
        );
        assert!(
            !caps.hooks,
            "Z Code ignores project-level hooks for security"
        );
    }

    #[test]
    fn test_owned_config_paths_is_empty() {
        let dir = tempdir().unwrap();
        // `.zcode/config.json` is shared with the user's own settings, so it
        // must never be listed for wholesale deletion.
        assert!(ZCode.owned_config_paths(dir.path()).is_empty());
    }

    #[test]
    fn test_skill_sync_writes_to_zcode_skills() {
        let dir = tempdir().unwrap();
        let skills = vec![("my-skill".to_string(), "# My Skill\n".to_string())];
        let selected = vec!["my-skill".to_string()];

        let written = ZCode
            .sync_skills(dir.path(), &skills, &selected, &[])
            .unwrap();
        assert_eq!(written.len(), 1);

        let content =
            fs::read_to_string(dir.path().join(".zcode/skills/my-skill/SKILL.md")).unwrap();
        assert_eq!(content, "# My Skill\n");
    }
}
