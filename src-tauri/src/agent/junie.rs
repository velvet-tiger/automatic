use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use super::{discover_mcp_servers_from_json, Agent};

/// JetBrains Junie agent — writes `.junie/mcp/mcp.json` and stores skills
/// under `<project>/.agents/skills/<name>/SKILL.md`.
///
/// Junie's canonical project instructions file is now `.junie/AGENTS.md`
/// (Junie falls back to root `AGENTS.md`, then to the legacy
/// `.junie/guidelines.md` / `.junie/guidelines/`, which are still read but
/// deprecated). MCP config moved from a flat `.junie/mcp.json` into a
/// `.junie/mcp/` subdirectory for both project and global scope.
pub struct Junie;

impl Agent for Junie {
    // ── Identity ────────────────────────────────────────────────────────

    fn id(&self) -> &'static str {
        "junie"
    }

    fn label(&self) -> &'static str {
        "Junie (Beta)"
    }

    fn config_description(&self) -> &'static str {
        ".junie/mcp/mcp.json"
    }

    fn project_file_name(&self) -> &'static str {
        ".junie/AGENTS.md"
    }

    // ── Detection ───────────────────────────────────────────────────────

    fn detect_in(&self, dir: &Path) -> bool {
        dir.join(".junie").join("mcp").join("mcp.json").exists()
            || dir.join(".junie").join("AGENTS.md").exists()
            || dir.join(".junie").join("guidelines.md").exists()
    }

    fn skill_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![
            dir.join(".junie").join("skills"),
            dir.join(".agents").join("skills"),
        ]
    }

    /// `.junie/` is Junie's alone: instruction file, MCP config and skills.
    /// Remove mode deletes it whole, including the user's own files there.
    fn owned_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".junie")]
    }

    // ── Capabilities ────────────────────────────────────────────────────

    fn capabilities(&self) -> super::AgentCapabilities {
        super::AgentCapabilities {
            agents: false,
            global_mcp_servers: true,
            ..Default::default()
        }
    }

    // ── Cleanup ─────────────────────────────────────────────────────────

    /// Junie exclusively owns `.junie/mcp/mcp.json`.  Listing it keeps the
    /// managed `.gitignore` block covering `.junie/` even if the instruction
    /// file ever moves out of that directory (Junie also reads root
    /// `AGENTS.md`).  Cleanup also deletes the instruction file, which is
    /// kept out of this list so the gitignore pattern stays pinned to the MCP
    /// file.
    fn owned_config_paths(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".junie").join("mcp").join("mcp.json")]
    }

    // ── Config writing ──────────────────────────────────────────────────

    fn write_mcp_config(&self, dir: &Path, servers: &Map<String, Value>) -> Result<String, String> {
        let output = json!({ "mcpServers": Value::Object(render_junie_servers(servers)) });

        let mcp_dir = dir.join(".junie").join("mcp");
        if !mcp_dir.exists() {
            fs::create_dir_all(&mcp_dir)
                .map_err(|e| format!("Failed to create .junie/mcp/: {}", e))?;
        }

        let path = mcp_dir.join("mcp.json");
        let content =
            serde_json::to_string_pretty(&output).map_err(|e| format!("JSON error: {}", e))?;
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write .junie/mcp/mcp.json: {}", e))?;

        Ok(path.display().to_string())
    }

    fn global_mcp_target(&self) -> Option<super::GlobalMcpTarget> {
        let home = super::home_dir()?;
        Some(super::GlobalMcpTarget {
            path: home.join(".junie").join("mcp").join("mcp.json"),
            reload_note: None,
        })
    }

    fn write_global_mcp_config(
        &self,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<super::GlobalMcpWriteReport, String> {
        let Some(target) = self.global_mcp_target() else {
            return Err("Home directory not available for Junie global MCP write".to_string());
        };

        let rendered = render_junie_servers(desired);
        super::merge_global_mcp_entries_json(&target.path, "mcpServers", &rendered, previously_managed)
    }

    // ── Discovery ───────────────────────────────────────────────────────

    fn discover_mcp_servers(&self, dir: &Path) -> Map<String, Value> {
        let path = dir.join(".junie").join("mcp").join("mcp.json");
        if !path.exists() {
            return Map::new();
        }
        // Junie's format matches Claude's — no normalisation needed.
        discover_mcp_servers_from_json(&path, "mcpServers", identity)
    }

    fn detect_global_install(&self) -> bool {
        // Junie is a JetBrains plugin; check for a JetBrains IDE.
        std::path::Path::new("/Applications/IntelliJ IDEA.app").exists()
            || std::path::Path::new("/Applications/GoLand.app").exists()
            || std::path::Path::new("/Applications/WebStorm.app").exists()
            || std::path::Path::new("/Applications/PyCharm.app").exists()
            || std::path::Path::new("/Applications/PhpStorm.app").exists()
            || std::path::Path::new("/Applications/CLion.app").exists()
            || std::path::Path::new("/Applications/Rider.app").exists()
            || super::home_dir()
                .map(|h| h.join(".junie").exists())
                .unwrap_or(false)
    }

    fn discover_global_mcp_servers(&self) -> Map<String, Value> {
        let Some(home) = super::home_dir() else {
            return Map::new();
        };
        // ~/.junie/mcp/mcp.json — documented global config path, same
        // mcpServers schema as the project-level file.
        let path = home.join(".junie").join("mcp").join("mcp.json");
        discover_mcp_servers_from_json(&path, "mcpServers", identity)
    }

    fn discover_global_mcp_entry_names(&self) -> std::collections::HashSet<String> {
        let Some(home) = super::home_dir() else {
            return std::collections::HashSet::new();
        };
        let path = home.join(".junie").join("mcp").join("mcp.json");
        super::read_global_mcp_entry_names_json(&path, "mcpServers")
    }
}

/// Shortest and longest `timeout` Junie accepts, in milliseconds.  Junie
/// ignores a value outside this range, logs a warning and waits 60 seconds.
const JUNIE_TIMEOUT_MIN_MS: u64 = 1_000;
const JUNIE_TIMEOUT_MAX_MS: u64 = 3_600_000;

/// Largest stored `timeout` read as seconds: Cline's longest preset, one
/// hour.  See [`junie_timeout`].
const SECONDS_CEILING: f64 = 3_600.0;

/// Render servers into Junie's `mcpServers` dialect.  Used by both the
/// project and the global writer, so the two files never differ.
///
/// Stdio entries drop `type` and `enabled`.  Every entry's `timeout` is
/// replaced by [`junie_timeout`], or removed when that returns `None`.
fn render_junie_servers(servers: &Map<String, Value>) -> Map<String, Value> {
    let mut rendered = Map::new();
    for (name, config) in servers {
        let transport = config
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("stdio");

        let mut server = config.clone();
        if let Some(obj) = server.as_object_mut() {
            if transport == "stdio" {
                obj.remove("type");
                obj.remove("enabled");
            }
            match obj.get("timeout").and_then(junie_timeout) {
                Some(ms) => {
                    obj.insert("timeout".to_string(), Value::from(ms));
                }
                None => {
                    obj.remove("timeout");
                }
            }
        }
        rendered.insert(name.clone(), server);
    }
    rendered
}

/// Convert Automatic's `timeout` into a value Junie accepts, in whole
/// milliseconds, or `None` when there is no usable value.
///
/// Automatic stores the timeout in milliseconds (the editor's "Timeout (ms)"
/// field).  But Cline and Pi use seconds, and their discovery and the paste
/// import copy `timeout` unchanged, so a stored value can be in seconds.
/// Cline's presets are 30, 60, 300, 600, 1800 and 3600 seconds, so a value
/// up to [`SECONDS_CEILING`] is read as seconds.  The cost: a real
/// millisecond timeout of 1 to 3.6 seconds is read as 1000 to 3600 seconds.
///
/// After that conversion, a value above one hour is clamped to one hour (the
/// user wanted a long wait, and that is the longest Junie allows).  A value
/// below one second (only a seconds value under 1 can be) or one that is not
/// a positive number is dropped, so Junie uses its 60-second default rather
/// than ignoring the value with a warning.
fn junie_timeout(value: &Value) -> Option<u64> {
    let raw = value.as_f64().filter(|t| t.is_finite() && *t > 0.0)?;
    let ms = if raw <= SECONDS_CEILING {
        raw * 1000.0
    } else {
        raw
    };
    let ms = ms.round();
    if ms < JUNIE_TIMEOUT_MIN_MS as f64 {
        return None;
    }
    // `as` saturates, and the clamp bounds the result anyway.
    Some((ms as u64).min(JUNIE_TIMEOUT_MAX_MS))
}

/// Pass-through normaliser: Junie's format is already canonical.
fn identity(v: Value) -> Value {
    v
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
        s.insert(
            "github".to_string(),
            json!({"type":"stdio","command":"npx","args":["-y","@modelcontextprotocol/server-github"],"env":{"GITHUB_TOKEN":"ghp_test123"}}),
        );
        s
    }

    fn http_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "remote-api".to_string(),
            json!({"type":"http","url":"https://api.example.com/mcp","headers":{"Authorization":"Bearer tok_abc123"},"oauth":{"clientId":"client_123","scope":"read"}}),
        );
        s
    }

    #[test]
    fn test_detect() {
        let dir = tempdir().unwrap();
        assert!(!Junie.detect_in(dir.path()));

        fs::create_dir_all(dir.path().join(".junie/mcp")).unwrap();
        fs::write(dir.path().join(".junie/mcp/mcp.json"), "{}").unwrap();
        assert!(Junie.detect_in(dir.path()));
    }

    #[test]
    fn test_detect_agents_md() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".junie")).unwrap();
        fs::write(dir.path().join(".junie/AGENTS.md"), "").unwrap();
        assert!(Junie.detect_in(dir.path()));
    }

    #[test]
    fn test_detect_guidelines() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".junie")).unwrap();
        fs::write(dir.path().join(".junie/guidelines.md"), "").unwrap();
        assert!(Junie.detect_in(dir.path()));
    }

    #[test]
    fn test_write_stdio() {
        let dir = tempdir().unwrap();
        Junie
            .write_mcp_config(dir.path(), &stdio_servers())
            .unwrap();

        let content = fs::read_to_string(dir.path().join(".junie/mcp/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        // stdio entries should have "type" stripped
        assert!(parsed["mcpServers"]["automatic"]["type"].is_null());
        assert!(parsed["mcpServers"]["automatic"]["command"]
            .as_str()
            .unwrap()
            .contains("automatic"));
        assert_eq!(
            parsed["mcpServers"]["github"]["command"].as_str().unwrap(),
            "npx"
        );
    }

    #[test]
    fn test_owned_config_paths_names_only_mcp_json() {
        let dir = tempdir().unwrap();
        let owned = Junie.owned_config_paths(dir.path());
        assert_eq!(owned, vec![dir.path().join(".junie/mcp/mcp.json")]);
    }

    #[test]
    fn managed_gitignore_paths_collapse_to_expected_patterns() {
        let dir = tempdir().unwrap();
        let paths = Junie.managed_gitignore_paths(dir.path());
        let patterns = crate::core::gitignore::build_patterns(dir.path(), &paths, false);

        // .junie/AGENTS.md, .junie/skills and .junie/mcp/mcp.json all collapse
        // to the whole directory; .agents/skills is covered by /.agents/.
        assert_eq!(
            patterns,
            vec![
                "/.agents/".to_string(),
                "/.automatic/".to_string(),
                "/.junie/".to_string(),
            ]
        );
    }

    /// Write one server through the project writer and return its entry.
    fn written_entry(config: Value) -> Value {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert("srv".to_string(), config);
        Junie.write_mcp_config(dir.path(), &servers).unwrap();
        let content = fs::read_to_string(dir.path().join(".junie/mcp/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();
        parsed["mcpServers"]["srv"].clone()
    }

    #[test]
    fn stdio_entry_keeps_its_timeout() {
        let entry = written_entry(
            json!({"type":"stdio","command":"npx","enabled":true,"timeout":120000}),
        );
        assert_eq!(entry["timeout"], 120000);
        assert!(entry.get("type").is_none());
        assert!(entry.get("enabled").is_none());
    }

    #[test]
    fn remote_entry_keeps_an_in_range_timeout() {
        let entry = written_entry(
            json!({"type":"http","url":"https://mcp.example.com/v1","timeout":900000}),
        );
        assert_eq!(entry["timeout"], 900000);
        assert_eq!(entry["type"], "http");
    }

    #[test]
    fn seconds_value_is_converted_to_milliseconds() {
        // A Cline or Pi import stores `30` meaning 30 seconds.  Junie would
        // reject 30 ms, so it must become 30000, not be dropped.
        let stdio = written_entry(json!({"command":"npx","timeout":30}));
        assert_eq!(stdio["timeout"], 30000);

        let remote = written_entry(json!({"type":"http","url":"https://x/mcp","timeout":60}));
        assert_eq!(remote["timeout"], 60000);
    }

    #[test]
    fn cline_presets_up_to_one_hour_are_read_as_seconds() {
        // Cline stores 30 minutes as 1800 and one hour as 3600.  Read as
        // milliseconds they would cut tool calls off after a few seconds.
        for (seconds, ms) in [(300, 300000), (600, 600000), (1800, 1800000), (3600, 3600000)] {
            let entry = written_entry(json!({"command":"npx","timeout":seconds}));
            assert_eq!(entry["timeout"], ms, "{seconds} s");
        }
    }

    #[test]
    fn seconds_ceiling_boundary() {
        // 3600 is the last value read as seconds; 3601 is milliseconds.
        assert_eq!(written_entry(json!({"command":"a","timeout":3600}))["timeout"], 3600000);
        assert_eq!(written_entry(json!({"command":"a","timeout":3601}))["timeout"], 3601);
        assert_eq!(written_entry(json!({"command":"a","timeout":3600000}))["timeout"], 3600000);
    }

    #[test]
    fn sub_second_boundary() {
        // 1 second is Junie's minimum.  Below it, the entry falls back to
        // Junie's 60-second default rather than being raised to 1 second.
        assert_eq!(written_entry(json!({"command":"a","timeout":1}))["timeout"], 1000);
        assert!(written_entry(json!({"command":"a","timeout":0.5})).get("timeout").is_none());
    }

    #[test]
    fn value_above_one_hour_is_clamped() {
        let entry = written_entry(json!({"command":"a","timeout":7200000}));
        assert_eq!(entry["timeout"], 3600000);
        let remote = written_entry(json!({"type":"sse","url":"https://x/sse","timeout":9000000}));
        assert_eq!(remote["timeout"], 3600000);
        // Above 3600 a value is already milliseconds, so 7200 is 7.2 s and
        // inside Junie's range.
        assert_eq!(written_entry(json!({"command":"a","timeout":7200}))["timeout"], 7200);
    }

    #[test]
    fn fractional_values_round_to_whole_milliseconds() {
        assert_eq!(written_entry(json!({"command":"a","timeout":4500.6}))["timeout"], 4501);
        // 2.5 seconds.
        assert_eq!(written_entry(json!({"command":"a","timeout":2.5}))["timeout"], 2500);
    }

    #[test]
    fn unusable_timeouts_are_dropped() {
        for bad in [json!(0), json!(-1), json!("5000"), json!(null), json!(0.0004)] {
            let stdio = written_entry(json!({"command":"a","timeout":bad.clone()}));
            assert!(stdio.get("timeout").is_none(), "stdio kept {bad}");
            let remote = written_entry(json!({"type":"http","url":"https://x","timeout":bad.clone()}));
            assert!(remote.get("timeout").is_none(), "remote kept {bad}");
        }
    }

    #[test]
    fn global_writer_applies_the_same_timeout_rules() {
        let _home = crate::core::temp_test_home();
        let mut desired = Map::new();
        desired.insert("slow".to_string(), json!({"type":"stdio","command":"npx","timeout":30}));
        desired.insert(
            "remote".to_string(),
            json!({"type":"http","url":"https://x/mcp","timeout":9000000}),
        );
        Junie.write_global_mcp_config(&desired, &[]).expect("global write");

        let path = Junie.global_mcp_target().unwrap().path;
        let parsed: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(parsed["mcpServers"]["slow"]["timeout"], 30000);
        assert!(parsed["mcpServers"]["slow"].get("type").is_none());
        assert_eq!(parsed["mcpServers"]["remote"]["timeout"], 3600000);
    }

    #[test]
    fn test_write_http() {
        let dir = tempdir().unwrap();
        Junie.write_mcp_config(dir.path(), &http_servers()).unwrap();

        let content = fs::read_to_string(dir.path().join(".junie/mcp/mcp.json")).unwrap();
        let parsed: Value = serde_json::from_str(&content).unwrap();

        assert_eq!(
            parsed["mcpServers"]["remote-api"]["type"].as_str().unwrap(),
            "http"
        );
        assert_eq!(
            parsed["mcpServers"]["remote-api"]["url"].as_str().unwrap(),
            "https://api.example.com/mcp"
        );
    }
}
