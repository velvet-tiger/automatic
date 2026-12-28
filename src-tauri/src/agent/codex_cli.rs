use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::{
    escape_toml_multiline_string, escape_toml_string, toml_table_key, Agent, GlobalMcpTarget,
    GlobalMcpWriteReport, HeaderValuePart,
};

/// Codex CLI agent — writes `.codex/config.toml` and stores skills under
/// `<project>/.agents/skills/<name>/SKILL.md`.
pub struct CodexCli;

impl Agent for CodexCli {
    // ── Identity ────────────────────────────────────────────────────────

    fn id(&self) -> &'static str {
        "codex"
    }

    fn label(&self) -> &'static str {
        "Codex CLI"
    }

    fn config_description(&self) -> &'static str {
        ".codex/config.toml"
    }

    fn project_file_name(&self) -> &'static str {
        "AGENTS.md"
    }

    // ── Detection ───────────────────────────────────────────────────────

    fn detect_in(&self, dir: &Path) -> bool {
        dir.join(".codex").join("config.toml").exists()
    }

    fn skill_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".agents").join("skills")]
    }

    /// `.codex/` is Codex's alone: `config.toml`, hooks and sub-agents.
    fn owned_dirs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".codex")]
    }

    // ── Config writing ──────────────────────────────────────────────────

    /// TOML has no variable interpolation and Codex performs none, so a
    /// `${KEY}` placeholder would be handed to the server verbatim.  Codex's
    /// own mechanism is `env_vars`: a list of names to forward from the host
    /// environment, kept out of the `env` table so no value is written at all.
    fn rewrite_inherited_env(&self, server: &mut Map<String, Value>, keys: &[String]) {
        if let Some(Value::Object(env)) = server.get_mut("env") {
            for key in keys {
                env.remove(key);
            }
            if env.is_empty() {
                server.remove("env");
            }
        }

        let mut forwarded: Vec<Value> = server
            .get("env_vars")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for key in keys {
            let entry = Value::String(key.clone());
            if !forwarded.contains(&entry) {
                forwarded.push(entry);
            }
        }
        server.insert("env_vars".to_string(), Value::Array(forwarded));
    }

    /// TOML has no interpolation, so a `${NAME}` inside `http_headers` would
    /// be sent to the server as literal text.  Codex has two keys that read a
    /// header from the environment instead: `bearer_token_env_var` for
    /// `Authorization: Bearer ${NAME}`, and `env_http_headers` for a header
    /// whose whole value is `${NAME}`.  A reference mixed with other text has
    /// no Codex equivalent and stays in `http_headers` unchanged.
    ///
    /// Both keys are derived here and nowhere else.  A stored config that
    /// already carries one is not trusted: the editor shows `headers` only, so
    /// a passed-through key would send an environment variable the user never
    /// saw.  They are dropped before the headers are read.
    fn rewrite_header_env_references(&self, server: &mut Map<String, Value>) {
        server.remove("bearer_token_env_var");
        server.remove("env_http_headers");

        let Some(Value::Object(headers)) = server.get_mut("headers") else {
            return;
        };

        let mut bearer: Option<(String, String)> = None;
        let mut env_http_headers = Map::new();
        for (header, value) in headers.iter() {
            let Some(text) = value.as_str() else {
                continue;
            };
            match super::parse_header_value(text).as_slice() {
                [HeaderValuePart::EnvReference(name)] => {
                    env_http_headers.insert(header.clone(), Value::String(name.clone()));
                }
                [HeaderValuePart::Literal(scheme), HeaderValuePart::EnvReference(name)]
                    if header.eq_ignore_ascii_case("authorization")
                        && scheme == "Bearer "
                        && bearer.is_none() =>
                {
                    bearer = Some((header.clone(), name.clone()));
                }
                _ => {}
            }
        }

        for header in env_http_headers.keys() {
            headers.remove(header);
        }
        if let Some((header, _)) = &bearer {
            headers.remove(header);
        }
        if headers.is_empty() {
            server.remove("headers");
        }
        if let Some((_, name)) = bearer {
            server.insert("bearer_token_env_var".to_string(), Value::String(name));
        }
        if !env_http_headers.is_empty() {
            server.insert("env_http_headers".to_string(), Value::Object(env_http_headers));
        }
    }

    fn mcp_merge_inputs(&self, dir: &Path) -> Vec<PathBuf> {
        vec![dir.join(".codex").join("config.toml")]
    }

    fn mcp_start_folder_field(&self) -> Option<&'static str> {
        Some("cwd")
    }

    fn write_mcp_config(&self, dir: &Path, servers: &Map<String, Value>) -> Result<String, String> {
        let codex_dir = dir.join(".codex");
        if !codex_dir.exists() {
            fs::create_dir_all(&codex_dir)
                .map_err(|e| format!("Failed to create .codex/: {}", e))?;
        }

        let mut toml_content = String::new();

        for (name, config) in servers {
            let config = config.clone();
            let transport = config
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("stdio");

            toml_content.push_str(&format!("[mcp_servers.{}]\n", toml_table_key(name)));

            // Codex has no `type`/`transport` key: a `command` selects stdio and
            // a `url` selects streamable HTTP.  Supplying both is a
            // configuration error, so the transport picks exactly one branch.
            match transport {
                "http" | "sse" => {
                    if let Some(url) = config.get("url").and_then(|v| v.as_str()) {
                        toml_content.push_str(&format!("url = \"{}\"\n", escape_toml_string(url)));
                    }

                    // Codex's OAuth flow activates on `auth = "oauth"`, and
                    // `scopes` pins what it requests at login.  Both are bare
                    // keys, so they must precede the `http_headers` sub-table
                    // below: once that table is opened, a later bare key
                    // would belong to it instead of the server table.
                    if has_oauth_client(&config) {
                        toml_content.push_str("auth = \"oauth\"\n");
                    }
                    toml_content.push_str(&render_codex_oauth_scopes(&config));
                    toml_content.push_str(&render_codex_bearer_token_env_var(&config));

                    // Codex spells static headers `http_headers`; a plain
                    // `headers` table is an unknown key and is ignored.
                    if let Some(headers) = config.get("headers").and_then(|v| v.as_object()) {
                        if !headers.is_empty() {
                            toml_content.push_str(&format!(
                                "\n[mcp_servers.{}.http_headers]\n",
                                toml_table_key(name)
                            ));
                            for (key, val) in headers {
                                if let Some(val_str) = val.as_str() {
                                    toml_content.push_str(&format!(
                                        "\"{}\" = \"{}\"\n",
                                        escape_toml_string(key),
                                        escape_toml_string(val_str)
                                    ));
                                }
                            }
                        }
                    }
                    toml_content.push_str(&render_codex_env_http_headers(name, &config));
                    toml_content.push_str(&render_codex_oauth_table(name, &config));
                }
                _ => {
                    if let Some(command) = config.get("command").and_then(|v| v.as_str()) {
                        toml_content
                            .push_str(&format!("command = \"{}\"\n", escape_toml_string(command)));
                    }

                    if let Some(args) = config.get("args").and_then(|v| v.as_array()) {
                        let args_str: Vec<String> = args
                            .iter()
                            .filter_map(|a| a.as_str())
                            .map(|a| format!("\"{}\"", escape_toml_string(a)))
                            .collect();
                        toml_content.push_str(&format!("args = [{}]\n", args_str.join(", ")));
                    }

                    if let Some(cwd) = config.get("cwd").and_then(|v| v.as_str()) {
                        toml_content.push_str(&format!("cwd = \"{}\"\n", escape_toml_string(cwd)));
                    }

                    // Host variables to forward, populated by
                    // `rewrite_inherited_env` below.  Must precede the `env`
                    // sub-table: once a sub-table is opened, later bare keys
                    // would belong to it instead of the server table.
                    if let Some(env_vars) = config.get("env_vars").and_then(|v| v.as_array()) {
                        let names: Vec<String> = env_vars
                            .iter()
                            .filter_map(|v| v.as_str())
                            .map(|v| format!("\"{}\"", escape_toml_string(v)))
                            .collect();
                        if !names.is_empty() {
                            toml_content.push_str(&format!("env_vars = [{}]\n", names.join(", ")));
                        }
                    }

                    if let Some(env) = config.get("env").and_then(|v| v.as_object()) {
                        if !env.is_empty() {
                            toml_content.push_str(&format!(
                                "\n[mcp_servers.{}.env]\n",
                                toml_table_key(name)
                            ));
                            for (key, val) in env {
                                if let Some(val_str) = val.as_str() {
                                    toml_content.push_str(&format!(
                                        "\"{}\" = \"{}\"\n",
                                        escape_toml_string(key),
                                        escape_toml_string(val_str)
                                    ));
                                }
                            }
                        }
                    }
                }
            }

            toml_content.push('\n');
        }

        let path = codex_dir.join("config.toml");
        // The feature key goes in before the merge, so it lands above the
        // re-emitted `[mcp_servers.*]` sections on the first sync as on
        // every later one.
        let existing = with_skill_descriptions_shown(&read_existing_toml(&path));
        let final_content = merge_toml_mcp_section(&existing, &toml_content);

        fs::write(&path, final_content)
            .map_err(|e| format!("Failed to write .codex/config.toml: {}", e))?;

        Ok(path.display().to_string())
    }

    // ── Cleanup ─────────────────────────────────────────────────────────

    /// Codex CLI merges into `.codex/config.toml`, which also holds
    /// `[mcp_servers.*]` sections the user hand-added alongside their model
    /// and history settings.  Strip only the sections named in
    /// `managed_names`; every other `[mcp_servers.*]` block and every
    /// non-`mcp_servers` section survives.  Delete the file only when the
    /// strip empties it whole.
    fn cleanup_mcp_config(&self, dir: &Path, managed_names: &[String]) -> Vec<String> {
        let path = dir.join(".codex").join("config.toml");
        if !path.exists() {
            return vec![];
        }
        let existing = read_existing_toml(&path);
        if existing.is_empty() {
            return vec![];
        }

        // Enumerate the `[mcp_servers.*]` entries actually in the file.
        let existing_names: HashSet<String> = toml::from_str::<toml::Value>(&existing)
            .ok()
            .and_then(|doc| {
                doc.get("mcp_servers")
                    .and_then(|v| v.as_table())
                    .map(|t| t.keys().cloned().collect())
            })
            .unwrap_or_default();

        // Only strip names that are both managed by Automatic and present.
        let to_remove: HashSet<&str> = managed_names
            .iter()
            .map(|s| s.as_str())
            .filter(|n| existing_names.contains(*n))
            .collect();
        if to_remove.is_empty() && !is_only_automatics_feature_block(&existing) {
            return vec![];
        }

        // Line-scan and skip only the matching `[mcp_servers.<name>]` blocks
        // (and their sub-tables such as `[mcp_servers.<name>.env]`).
        let mut retained = String::new();
        let mut skip_block = false;
        for line in existing.lines() {
            if let Some(header) = toml_header_text(line) {
                skip_block = parse_mcp_server_header(header)
                    .map(|name| to_remove.contains(name.as_str()))
                    .unwrap_or(false);
            }
            if !skip_block {
                retained.push_str(line);
                retained.push('\n');
            }
        }

        // What is left may be only the feature key the writer adds.  That
        // is Automatic's own, so the file still counts as empty, and removal
        // can delete it and then `.codex/` with it.
        let mut final_trimmed = retained.trim_end();
        if is_only_automatics_feature_block(final_trimmed) {
            final_trimmed = "";
        }
        if final_trimmed.is_empty() {
            if fs::remove_file(&path).is_ok() {
                return vec![path.display().to_string()];
            }
            return vec![];
        }

        let final_content = format!("{}\n", final_trimmed);
        if final_content.as_bytes() == existing.as_bytes() {
            return vec![];
        }
        if fs::write(&path, final_content).is_ok() {
            return vec![path.display().to_string()];
        }
        vec![]
    }

    // ── Discovery ───────────────────────────────────────────────────────

    fn discover_mcp_servers(&self, _dir: &Path) -> Map<String, Value> {
        // Codex TOML import not implemented yet
        Map::new()
    }

    fn project_mcp_servers_on_disk(&self, dir: &Path) -> Map<String, Value> {
        discover_codex_global_config(&dir.join(".codex").join("config.toml"))
    }

    fn detect_global_install(&self) -> bool {
        super::cli_available("codex")
            || super::home_dir()
                .map(|h| h.join(".codex").exists())
                .unwrap_or(false)
    }

    fn extra_global_skill_dirs(&self) -> Vec<PathBuf> {
        match super::home_dir() {
            Some(home) => vec![home.join(".codex").join("skills")],
            None => vec![],
        }
    }

    fn discover_global_mcp_servers(&self) -> Map<String, Value> {
        let Some(home) = super::home_dir() else {
            return Map::new();
        };
        // ~/.codex/config.toml — user-level Codex CLI config
        let path = home.join(".codex").join("config.toml");
        let mut servers = discover_codex_global_config(&path);
        servers.retain(|name, config| !super::is_automatic_stub(name, config));
        servers
    }

    fn discover_global_mcp_entry_names(&self) -> HashSet<String> {
        super::home_dir()
            .map(|home| self.global_mcp_entry_names_at(&home.join(".codex").join("config.toml")))
            .unwrap_or_default()
    }

    fn agents_dir(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join(".codex").join("agents"))
    }

    fn agents_file_ext(&self) -> &'static str {
        "toml"
    }

    fn convert_agent_content(&self, content: &str, name: &str) -> String {
        convert_md_to_codex_toml(content, name)
    }

    /// Compare by field: a hand-written TOML file never matches the rendered
    /// one byte for byte, so a byte comparison would keep an adopted file in
    /// conflict for ever.  Formatting alone is not a difference.  A comment
    /// is, because sync would delete it.  The byte comparison stays first
    /// because a match needs no parsing.
    fn agent_file_differences(&self, disk: &str, expected: &str) -> Vec<String> {
        if disk == expected {
            return Vec::new();
        }
        codex_agent_differences(disk, expected)
    }

    fn without_retired_agent_fields(&self, disk: &str, content: &str) -> String {
        let disk = without_retired_sandbox_mode(disk, content).unwrap_or_else(|| disk.to_string());
        with_unwritten_effort(&disk, content).unwrap_or(disk)
    }

    fn capabilities(&self) -> super::AgentCapabilities {
        super::AgentCapabilities {
            hooks: true,
            global_mcp_servers: true,
            ..Default::default()
        }
    }

    fn global_mcp_target(&self) -> Option<GlobalMcpTarget> {
        let home = super::home_dir()?;
        Some(GlobalMcpTarget {
            path: home.join(".codex").join("config.toml"),
            reload_note: Some(
                "Codex, Codex IDE, and the ChatGPT desktop app all pick up changes in new sessions.",
            ),
        })
    }

    fn write_global_mcp_config(
        &self,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<GlobalMcpWriteReport, String> {
        let target = self.global_mcp_target().ok_or_else(|| {
            "Cannot determine home directory for Codex CLI global MCP config".to_string()
        })?;
        write_codex_global_mcp(&target.path, desired, previously_managed)
    }

    /// A plan folder is `CODEX_HOME`, which holds its own `config.toml`.
    fn plan_global_mcp_path(&self, home: &Path) -> Option<PathBuf> {
        Some(home.join("config.toml"))
    }

    fn global_mcp_entry_names_at(&self, path: &Path) -> HashSet<String> {
        discover_codex_global_config(path).keys().cloned().collect()
    }

    fn write_global_mcp_config_at(
        &self,
        path: &Path,
        desired: &Map<String, Value>,
        previously_managed: &[String],
    ) -> Result<GlobalMcpWriteReport, String> {
        write_codex_global_mcp(path, desired, previously_managed)
    }

    fn hook_events(&self) -> &'static [&'static str] {
        CODEX_SUPPORTED_EVENTS
    }

    fn sync_hooks(
        &self,
        project_dir: &Path,
        hooks: &[crate::core::Hook],
    ) -> Result<Vec<String>, String> {
        sync_codex_hooks(project_dir, hooks)
    }

    fn hook_config_target(&self, dir: &Path) -> Option<super::HookConfigTarget> {
        Some(super::HookConfigTarget::Owned {
            path: dir.join(".codex").join("hooks.json"),
        })
    }
}

// ── Global config discovery ──────────────────────────────────────────────────

/// Parse `~/.codex/config.toml` and return any `[mcp_servers.*]` entries as
/// Automatic canonical MCP server configs. Stubs that sync wrote are included,
/// because the callers that only compare names need them.
fn discover_codex_global_config(path: &std::path::Path) -> Map<String, Value> {
    use serde_json::Value;
    use std::fs;

    let mut result = Map::new();

    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return result,
    };

    let doc: toml::Value = match toml::from_str(&content) {
        Ok(v) => v,
        Err(_) => return result,
    };

    let servers = match doc.get("mcp_servers").and_then(|v| v.as_table()) {
        Some(t) => t,
        None => return result,
    };

    for (name, entry) in servers {
        if !crate::core::is_valid_name(name) || name == "automatic" || name == "nexus" {
            continue;
        }
        let table = match entry.as_table() {
            Some(t) => t,
            None => continue,
        };

        // Codex has no `type` key: a `url` selects streamable HTTP.  An
        // explicit `type` is still honoured for files written by hand.
        let transport = match table.get("type").and_then(|v| v.as_str()) {
            Some(t) => t,
            None if table.contains_key("url") => "http",
            None => "stdio",
        };

        let mut server = serde_json::Map::new();

        match transport {
            "http" | "sse" => {
                server.insert("type".to_string(), Value::String(transport.to_string()));
                if let Some(url) = table.get("url").and_then(|v| v.as_str()) {
                    server.insert("url".to_string(), Value::String(url.to_string()));
                }
                if let Some(oauth) = canonical_oauth_from_codex(table) {
                    server.insert("oauth".to_string(), oauth);
                }
                // Codex spells static headers `http_headers`; `headers` is
                // read too for older hand-written files.
                let headers = table
                    .get("http_headers")
                    .or_else(|| table.get("headers"))
                    .and_then(|v| v.as_table());
                if let Some(headers) = headers {
                    let hmap: serde_json::Map<String, Value> = headers
                        .iter()
                        .filter_map(|(k, v)| {
                            v.as_str()
                                .map(|s| (k.clone(), Value::String(s.to_string())))
                        })
                        .collect();
                    server.insert("headers".to_string(), Value::Object(hmap));
                }
            }
            _ => {
                if let Some(cmd) = table.get("command").and_then(|v| v.as_str()) {
                    server.insert("command".to_string(), Value::String(cmd.to_string()));
                }
                if let Some(args) = table.get("args").and_then(|v| v.as_array()) {
                    let arr: Vec<Value> = args
                        .iter()
                        .filter_map(|a| a.as_str().map(|s| Value::String(s.to_string())))
                        .collect();
                    if !arr.is_empty() {
                        server.insert("args".to_string(), Value::Array(arr));
                    }
                }
                if let Some(env) = table.get("env").and_then(|v| v.as_table()) {
                    let emap: serde_json::Map<String, Value> = env
                        .iter()
                        .filter_map(|(k, v)| {
                            v.as_str()
                                .map(|s| (k.clone(), Value::String(s.to_string())))
                        })
                        .collect();
                    if !emap.is_empty() {
                        server.insert("env".to_string(), Value::Object(emap));
                    }
                }
            }
        }

        if !server.is_empty() {
            result.insert(name.clone(), Value::Object(server));
        }
    }

    result
}

// ── TOML Helpers ────────────────────────────────────────────────────────────

/// Render the `bearer_token_env_var` key set by
/// [`Agent::rewrite_header_env_references`], or nothing when the server has
/// none.  It is a bare key, so callers must emit it before any sub-table.
fn render_codex_bearer_token_env_var(config: &Value) -> String {
    match config.get("bearer_token_env_var").and_then(|v| v.as_str()) {
        Some(name) => format!("bearer_token_env_var = \"{}\"\n", escape_toml_string(name)),
        None => String::new(),
    }
}

/// Render the `env_http_headers` sub-table set by
/// [`Agent::rewrite_header_env_references`]: header name to the environment
/// variable Codex reads its value from.  Empty when the server has none.
fn render_codex_env_http_headers(name: &str, config: &Value) -> String {
    let Some(headers) = config.get("env_http_headers").and_then(|v| v.as_object()) else {
        return String::new();
    };
    if headers.is_empty() {
        return String::new();
    }
    let mut section = format!(
        "\n[mcp_servers.{}.env_http_headers]\n",
        toml_table_key(name)
    );
    for (header, variable) in headers {
        if let Some(variable) = variable.as_str() {
            section.push_str(&format!(
                "\"{}\" = \"{}\"\n",
                escape_toml_string(header),
                escape_toml_string(variable)
            ));
        }
    }
    section
}

/// `true` when the canonical server config carries a usable OAuth client id
/// — the same gate Cursor's own `cursor_auth_block` uses before emitting its
/// `auth` block, reused here since Codex's `auth = "oauth"` answers the same
/// underlying question: is this remote server set up for OAuth at all.
fn has_oauth_client(config: &Value) -> bool {
    config
        .get("oauth")
        .and_then(|v| v.as_object())
        .and_then(|o| o.get("clientId"))
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty())
}

/// Render Codex's `scopes` key from Automatic's canonical `oauth.scope`.
///
/// Automatic stores the RFC 6749 space-separated `scope` string.  Codex
/// documents `mcp_servers.<id>.scopes` as an array of strings
/// (<https://learn.chatgpt.com/docs/config-file/config-reference>), so the
/// string is split on whitespace.  Nothing is written for a missing or blank
/// scope: Codex then uses the scopes from the server's first challenge.  It
/// is a bare key, so callers must emit it before any sub-table.
fn render_codex_oauth_scopes(config: &Value) -> String {
    let scopes: Vec<String> = config
        .get("oauth")
        .and_then(|o| o.get("scope"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .split_whitespace()
        .map(|scope| format!("\"{}\"", escape_toml_string(scope)))
        .collect();
    if scopes.is_empty() {
        return String::new();
    }
    format!("scopes = [{}]\n", scopes.join(", "))
}

/// Render the `[mcp_servers.<name>.oauth]` sub-table: Codex's
/// `oauth.client_id` and `oauth.callback_port` from Automatic's canonical
/// `oauth.clientId` and `oauth.callbackPort`.  Empty when neither is set.
///
/// `oauth.client_secret` is also a documented Codex key, but Codex stores it
/// in plain text in this file.  It is deliberately not written here; secret
/// handling for config files is a separate decision.
fn render_codex_oauth_table(name: &str, config: &Value) -> String {
    let Some(oauth) = config.get("oauth").and_then(|v| v.as_object()) else {
        return String::new();
    };
    let mut body = String::new();
    if let Some(client_id) = oauth
        .get("clientId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        body.push_str(&format!(
            "client_id = \"{}\"\n",
            escape_toml_string(client_id)
        ));
    }
    if let Some(port) = oauth.get("callbackPort").and_then(|v| v.as_u64()) {
        body.push_str(&format!("callback_port = {}\n", port));
    }
    if body.is_empty() {
        return String::new();
    }
    format!("\n[mcp_servers.{}.oauth]\n{}", toml_table_key(name), body)
}

/// Read Codex's OAuth keys from one `[mcp_servers.<name>]` table back into
/// Automatic's canonical `oauth` object: `scopes` becomes the space-separated
/// `scope`, `oauth.client_id` becomes `clientId` and `oauth.callback_port`
/// becomes `callbackPort`.  `None` when the table carries none of them.
///
/// A file written before these keys existed carries only `auth = "oauth"`.
/// That reads back with no `oauth` object, and project drift reports the
/// file because the expected render now carries the keys.  `client_secret`
/// is not read: Automatic does not write it (see
/// [`render_codex_oauth_table`]).
fn canonical_oauth_from_codex(table: &toml::value::Table) -> Option<Value> {
    let mut oauth = Map::new();
    let scopes: Vec<&str> = table
        .get("scopes")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str()).collect())
        .unwrap_or_default();
    if !scopes.is_empty() {
        oauth.insert("scope".to_string(), Value::String(scopes.join(" ")));
    }
    if let Some(codex_oauth) = table.get("oauth").and_then(|v| v.as_table()) {
        if let Some(client_id) = codex_oauth
            .get("client_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            oauth.insert("clientId".to_string(), Value::String(client_id.to_string()));
        }
        if let Some(port) = codex_oauth
            .get("callback_port")
            .and_then(|v| v.as_integer())
            .filter(|p| *p > 0)
        {
            oauth.insert("callbackPort".to_string(), Value::from(port));
        }
    }
    if oauth.is_empty() {
        None
    } else {
        Some(Value::Object(oauth))
    }
}

fn read_existing_toml(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

/// Render one MCP server entry in Codex's `.codex/config.toml` dialect,
/// including its own `[mcp_servers.<name>]` header (plus any `env` /
/// `http_headers` sub-tables). The output ends with a blank line so multiple
/// rendered sections can be concatenated directly.
///
/// Deliberately duplicated from the entry-render logic in
/// [`Agent::write_mcp_config`] so the project writer stays byte-identical for
/// the drift tests in `agent/mcp_format_tests.rs`.
fn render_codex_server_section(name: &str, config: &Value) -> String {
    let mut toml_content = String::new();
    let config = config.clone();
    let transport = config
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("stdio");

    toml_content.push_str(&format!("[mcp_servers.{}]\n", toml_table_key(name)));

    match transport {
        "http" | "sse" => {
            if let Some(url) = config.get("url").and_then(|v| v.as_str()) {
                toml_content.push_str(&format!("url = \"{}\"\n", escape_toml_string(url)));
            }

            if has_oauth_client(&config) {
                toml_content.push_str("auth = \"oauth\"\n");
            }
            toml_content.push_str(&render_codex_oauth_scopes(&config));
            toml_content.push_str(&render_codex_bearer_token_env_var(&config));

            if let Some(headers) = config.get("headers").and_then(|v| v.as_object()) {
                if !headers.is_empty() {
                    toml_content.push_str(&format!(
                        "\n[mcp_servers.{}.http_headers]\n",
                        toml_table_key(name)
                    ));
                    for (key, val) in headers {
                        if let Some(val_str) = val.as_str() {
                            toml_content.push_str(&format!(
                                "\"{}\" = \"{}\"\n",
                                escape_toml_string(key),
                                escape_toml_string(val_str)
                            ));
                        }
                    }
                }
            }
            toml_content.push_str(&render_codex_env_http_headers(name, &config));
            toml_content.push_str(&render_codex_oauth_table(name, &config));
        }
        _ => {
            if let Some(command) = config.get("command").and_then(|v| v.as_str()) {
                toml_content
                    .push_str(&format!("command = \"{}\"\n", escape_toml_string(command)));
            }

            if let Some(args) = config.get("args").and_then(|v| v.as_array()) {
                let args_str: Vec<String> = args
                    .iter()
                    .filter_map(|a| a.as_str())
                    .map(|a| format!("\"{}\"", escape_toml_string(a)))
                    .collect();
                toml_content.push_str(&format!("args = [{}]\n", args_str.join(", ")));
            }

            if let Some(cwd) = config.get("cwd").and_then(|v| v.as_str()) {
                toml_content.push_str(&format!("cwd = \"{}\"\n", escape_toml_string(cwd)));
            }

            if let Some(env_vars) = config.get("env_vars").and_then(|v| v.as_array()) {
                let names: Vec<String> = env_vars
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|v| format!("\"{}\"", escape_toml_string(v)))
                    .collect();
                if !names.is_empty() {
                    toml_content.push_str(&format!("env_vars = [{}]\n", names.join(", ")));
                }
            }

            if let Some(env) = config.get("env").and_then(|v| v.as_object()) {
                if !env.is_empty() {
                    toml_content.push_str(&format!(
                        "\n[mcp_servers.{}.env]\n",
                        toml_table_key(name)
                    ));
                    for (key, val) in env {
                        if let Some(val_str) = val.as_str() {
                            toml_content.push_str(&format!(
                                "\"{}\" = \"{}\"\n",
                                escape_toml_string(key),
                                escape_toml_string(val_str)
                            ));
                        }
                    }
                }
            }
        }
    }

    toml_content.push('\n');
    toml_content
}

/// The header of a line that opens a TOML table, without any trailing
/// comment.  Removal scans line by line, so a header it misses extends the
/// block being removed over the next server.  Brackets and `#` inside a
/// quoted key are part of the key.  Returns `None` for any other line.
fn toml_header_text(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if !trimmed.starts_with('[') {
        return None;
    }
    let mut quote = None;
    let mut escaped = false;
    for (index, c) in trimmed.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == ']' => {
                let closed = index + 1;
                let end = closed + usize::from(trimmed[closed..].starts_with(']'));
                let rest = trimmed[end..].trim_start();
                return (rest.is_empty() || rest.starts_with('#')).then(|| &trimmed[..end]);
            }
            None => {}
        }
    }
    None
}

/// If `trimmed` is a section header of the form `[mcp_servers.<name>]` or
/// `[mcp_servers.<name>.<subtable>]`, return `<name>`, decoded.  The key is
/// parsed as TOML so a quoted name matches the decoded names `toml` reports,
/// whatever it holds (a dot, an escaped quote, `\\u000A`).  Returns `None`
/// for any other header.
fn parse_mcp_server_header(trimmed: &str) -> Option<String> {
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    let path = toml_edit::Key::parse(inner).ok()?;
    match path.as_slice() {
        [table, name, ..] if table.get() == "mcp_servers" => Some(name.get().to_string()),
        _ => None,
    }
}

/// A Codex config with one server taken out of it.
pub(crate) struct WithoutServer {
    /// The rest of the file, byte for byte.
    pub rest: String,
    /// Where in `rest` the server's first table was.
    pub at: usize,
    /// The text of the server's tables.
    pub section: String,
}

/// Take the `[mcp_servers.<name>]` table and its sub-tables out of `existing`,
/// or `None` when no table header names the server. Comments that follow the
/// server's last key stay in the file, because they usually belong to the
/// table after it.
///
/// It works line by line, so a multi-line string that holds a line like a
/// table header can mislead it. The caller must parse the result and compare.
pub(crate) fn without_mcp_server(existing: &str, name: &str) -> Option<WithoutServer> {
    let mut rest = String::new();
    let mut section = String::new();
    let mut at = None;
    let mut in_section = false;
    // Blank and comment lines whose owner is not known yet.
    let mut pending: Vec<&str> = Vec::new();
    let keep_comments = |pending: &mut Vec<&str>, rest: &mut String| {
        rest.extend(pending.drain(..).skip_while(|line| line.trim().is_empty()));
    };
    for line in existing.split_inclusive('\n') {
        if let Some(header) = toml_header_text(line) {
            let is_ours = parse_mcp_server_header(header).as_deref() == Some(name);
            if in_section && !is_ours {
                keep_comments(&mut pending, &mut rest);
            }
            in_section = is_ours;
            if is_ours && at.is_none() {
                at = Some(rest.len());
            }
        }
        if !in_section {
            rest.push_str(line);
        } else if line.trim().is_empty() || line.trim_start().starts_with('#') {
            pending.push(line);
        } else {
            section.extend(pending.drain(..));
            section.push_str(line);
        }
    }
    keep_comments(&mut pending, &mut rest);
    at.map(|at| WithoutServer { rest, at, section })
}

/// Section-aware TOML splice for the user-level Codex config file.
///
/// The unqualified [`merge_toml_mcp_section`] used by the project writer
/// nukes every `[mcp_servers.*]` block and re-emits the entire set — the
/// project owns its `.codex/config.toml` outright. The global file is
/// shared: the user may have hand-added their own `[mcp_servers.*]` entries
/// alongside anything Automatic wrote. This function preserves both those
/// foreign entries and every non-`mcp_servers` section byte-for-byte, and
/// only touches names Automatic knows it managed itself.
fn write_codex_global_mcp(
    path: &Path,
    desired: &Map<String, Value>,
    previously_managed: &[String],
) -> Result<GlobalMcpWriteReport, String> {
    let existing = if path.exists() {
        fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?
    } else {
        String::new()
    };

    // Validate parse — a broken TOML file is an error rather than an empty
    // starting point, matching the JSON merge helper's never-clobber policy.
    if !existing.is_empty() {
        toml::from_str::<toml::Value>(&existing).map_err(|e| {
            format!(
                "{} is not valid TOML — refusing to overwrite: {}",
                path.display(),
                e
            )
        })?;
    }

    // Enumerate every top-level name currently under `mcp_servers` in the file.
    let existing_names: HashSet<String> = if existing.is_empty() {
        HashSet::new()
    } else {
        toml::from_str::<toml::Value>(&existing)
            .ok()
            .and_then(|doc| {
                doc.get("mcp_servers")
                    .and_then(|v| v.as_table())
                    .map(|t| t.keys().cloned().collect())
            })
            .unwrap_or_default()
    };

    let previously_managed_set: HashSet<&str> =
        previously_managed.iter().map(|s| s.as_str()).collect();

    // Classify.
    let mut to_remove: HashSet<String> = HashSet::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut removed: Vec<String> = Vec::new();

    for name in previously_managed {
        if desired.contains_key(name) {
            // Will be re-emitted from `desired` below.
            if existing_names.contains(name) {
                to_remove.insert(name.clone());
            }
        } else if existing_names.contains(name) {
            to_remove.insert(name.clone());
            removed.push(name.clone());
        }
    }

    for name in desired.keys() {
        if !previously_managed_set.contains(name.as_str()) && existing_names.contains(name) {
            // Foreign collision — leave the existing entry alone.
            skipped.push(name.clone());
        }
    }

    // Line-scan the existing content, skipping only sections in `to_remove`.
    let mut retained = String::new();
    let mut skip_block = false;
    for line in existing.lines() {
        if let Some(header) = toml_header_text(line) {
            skip_block = parse_mcp_server_header(header)
                .map(|name| to_remove.contains(name.as_str()))
                .unwrap_or(false);
        }
        if !skip_block {
            retained.push_str(line);
            retained.push('\n');
        }
    }

    // Build the appended block from every desired entry we own.
    let skipped_set: HashSet<&str> = skipped.iter().map(|s| s.as_str()).collect();
    let mut written: Vec<String> = Vec::new();
    let mut appended = String::new();
    for (name, cfg) in desired {
        if skipped_set.contains(name.as_str()) {
            continue;
        }
        appended.push_str(&render_codex_server_section(name, cfg));
        written.push(name.clone());
    }

    // Add the skill-descriptions feature key only when there is a file to
    // write anyway, so it never creates `~/.codex/config.toml` on its own.
    // It goes into the retained part so it stays above the servers.
    // When this apply removes the last managed server and the file is left
    // holding exactly the block Automatic wrote, it goes back to empty, as
    // it was before Automatic wrote to it.  A key the user wrote by hand
    // (any other layout or a comment) is theirs and stays.
    if appended.trim().is_empty()
        && !removed.is_empty()
        && is_only_automatics_feature_block(&retained)
    {
        retained.clear();
    }
    if !retained.trim().is_empty() || !appended.trim().is_empty() {
        retained = with_skill_descriptions_shown(&retained);
    }

    // Compose final content. Trim trailing whitespace on the retained block so
    // the join point is predictable, then re-attach a trailing newline.
    let retained_trimmed = retained.trim_end();
    let appended_trimmed = appended.trim_end();

    let mut final_content = String::new();
    if !retained_trimmed.is_empty() {
        final_content.push_str(retained_trimmed);
    }
    if !appended_trimmed.is_empty() {
        if !final_content.is_empty() {
            final_content.push_str("\n\n");
        }
        final_content.push_str(appended_trimmed);
    }
    if !final_content.is_empty() {
        final_content.push('\n');
    }

    let report = GlobalMcpWriteReport {
        path: path.display().to_string(),
        written,
        removed,
        skipped,
        unchanged: final_content.as_bytes() == existing.as_bytes(),
    };

    if report.unchanged {
        return Ok(report);
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {}", parent.display(), e))?;
        }
    }
    fs::write(path, final_content)
        .map_err(|e| format!("Failed to write {}: {}", path.display(), e))?;

    Ok(report)
}

/// The Codex feature key that hides skill descriptions from the model.
const OMIT_SKILL_DESCRIPTIONS: &str = "omit_skill_descriptions";

/// `existing` Codex config text with `omit_skill_descriptions = false` added
/// under `[features]`, or `existing` unchanged when the key is already set.
///
/// Codex 0.176.0 (openai/codex#65812) hides skill descriptions from the model
/// by default, so it would pick the skills Automatic syncs to
/// `.agents/skills/` by name alone.  Setting the key to `false` brings the
/// descriptions back.  A value the user set, `true` or `false`, is theirs and
/// is never overwritten.
///
/// Older Codex versions are safe: 0.50 to 0.174 only log an unknown feature
/// key, 0.175 already defaults it to `false`, and earlier versions ignore the
/// `[features]` table.
///
/// Every other byte of `existing` is kept.  The result is checked by parsing
/// it, and `existing` is returned unchanged when it is not valid TOML, or when
/// no insertion point gives valid TOML (an inline `features = { .. }`).
fn with_skill_descriptions_shown(existing: &str) -> String {
    let Ok(document) = toml::from_str::<toml::Table>(existing) else {
        return existing.to_string();
    };
    let features = document.get("features");
    if features
        .and_then(toml::Value::as_table)
        .is_some_and(|table| table.contains_key(OMIT_SKILL_DESCRIPTIONS))
    {
        return existing.to_string();
    }

    let line = format!("{OMIT_SKILL_DESCRIPTIONS} = false\n");
    let mut candidates = Vec::new();
    if features.is_some() {
        candidates.extend(insert_after_features_headers(existing, &line));
        candidates.push(insert_before_first_header(
            existing,
            &format!("features.{line}"),
        ));
    }
    candidates.push(append_features_table(existing, &line));

    candidates
        .into_iter()
        .find(|candidate| shows_skill_descriptions(candidate))
        .unwrap_or_else(|| existing.to_string())
}

/// Whether `text` parses and sets `features.omit_skill_descriptions = false`.
fn shows_skill_descriptions(text: &str) -> bool {
    toml::from_str::<toml::Table>(text).is_ok_and(|document| {
        document
            .get("features")
            .and_then(|features| features.get(OMIT_SKILL_DESCRIPTIONS))
            .and_then(toml::Value::as_bool)
            == Some(false)
    })
}

/// One copy of `text` per line that looks like a `[features]` header, each
/// with `line` added straight after that header.  A line scan cannot tell a
/// real header from the same text inside a multi-line string, so the caller
/// keeps the first copy that parses as intended.
fn insert_after_features_headers(text: &str, line: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, current)| toml_header_text(current).is_some_and(is_features_header))
        .map(|(index, _)| {
            let mut output = String::with_capacity(text.len() + line.len() + 1);
            for (position, current) in lines.iter().enumerate() {
                output.push_str(current);
                if position == index {
                    if !current.ends_with('\n') {
                        output.push('\n');
                    }
                    output.push_str(line);
                }
            }
            output
        })
        .collect()
}

/// The exact block [`append_features_table`] writes into a config that had
/// no `features` before.
const AUTOMATIC_FEATURE_BLOCK: &str = "[features]\nomit_skill_descriptions = false";

/// Whether `text`, trimmed, is exactly the block Automatic writes into an
/// otherwise empty config.  This compares bytes, not parsed values, so a key
/// the user wrote by hand (with a comment or another layout) is never taken
/// for Automatic's and deleted.
fn is_only_automatics_feature_block(text: &str) -> bool {
    text.trim() == AUTOMATIC_FEATURE_BLOCK
}

/// `text` with `line` added among the root keys, before the first table
/// header.
fn insert_before_first_header(text: &str, line: &str) -> String {
    let mut output = String::with_capacity(text.len() + line.len() + 1);
    let mut inserted = false;
    for current in text.split_inclusive('\n') {
        if !inserted && toml_header_text(current).is_some() {
            output.push_str(line);
            inserted = true;
        }
        output.push_str(current);
    }
    if !inserted {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(line);
    }
    output
}

/// `text` with a new `[features]` table holding `line` at the end.
fn append_features_table(text: &str, line: &str) -> String {
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        format!("[features]\n{line}")
    } else {
        format!("{trimmed}\n\n[features]\n{line}")
    }
}

/// Whether a header from [`toml_header_text`] opens the `[features]` table
/// itself, in any spelling TOML allows (`[ features ]`, `["features"]`).
fn is_features_header(header: &str) -> bool {
    if header.starts_with("[[") {
        return false;
    }
    let Some(inner) = header.strip_prefix('[').and_then(|h| h.strip_suffix(']')) else {
        return false;
    };
    toml_edit::Key::parse(inner)
        .is_ok_and(|path| matches!(path.as_slice(), [key] if key.get() == "features"))
}

/// Replace existing `[mcp_servers.*]` sections in TOML while preserving
/// everything else.
pub fn merge_toml_mcp_section(existing: &str, mcp_section: &str) -> String {
    if existing.is_empty() {
        return mcp_section.to_string();
    }

    let mut output = String::new();
    let mut skip = false;

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("[mcp_servers") {
            skip = true;
            continue;
        }
        if skip && trimmed.starts_with('[') && !trimmed.starts_with("[mcp_servers") {
            skip = false;
        }
        if !skip {
            output.push_str(line);
            output.push('\n');
        }
    }

    let trimmed = output.trim_end();
    if trimmed.is_empty() {
        mcp_section.to_string()
    } else {
        format!("{}\n\n{}", trimmed, mcp_section)
    }
}

// ── Agent Content Conversion ────────────────────────────────────────────────

/// Convert Markdown with YAML frontmatter to Codex TOML agent format.
/// Input: Markdown content with YAML frontmatter (the Automatic canonical format).
/// Output: TOML content for Codex agents.
fn convert_md_to_codex_toml(content: &str, fallback_name: &str) -> String {
    let (frontmatter, body) = super::parse_frontmatter(content);

    // Marks this file as Automatic-written so cleanup can tell it apart from
    // a TOML agent the user placed in .codex/agents/ by hand — the sub-agent
    // counterpart to Gemini CLI's identical convention for command TOML.
    let mut toml = String::from("automatic_managed = true\n");

    let name = frontmatter
        .get("name")
        .map(|s| s.as_str())
        .unwrap_or(fallback_name);
    toml.push_str(&format!("name = \"{}\"\n", escape_toml_string(name)));

    if let Some(desc) = frontmatter.get("description") {
        toml.push_str(&format!("description = \"{}\"\n", escape_toml_string(desc)));
    }

    if let Some(model) = frontmatter.get("model") {
        let codex_model = match model.as_str() {
            "inherit" => "inherit",
            "sonnet" => "gpt-5.4",
            "haiku" => "gpt-5.4-mini",
            "opus" => "gpt-5.4",
            other => other,
        };
        toml.push_str(&format!(
            "model = \"{}\"\n",
            escape_toml_string(codex_model)
        ));
    }

    // `tools` has no counterpart here.  Codex ignores `sandbox_mode` in an
    // agent file, so writing it would claim a restriction that does not
    // apply.  See `without_retired_sandbox_mode` for files that still carry it.

    // Frontmatter is free text.  Writing a bad value here raw would make the
    // whole file unloadable, so only an integer is written.
    if let Some(max_turns) = frontmatter
        .get("maxTurns")
        .and_then(|value| value.parse::<i64>().ok())
    {
        toml.push_str(&format!("max_turns = {}\n", max_turns));
    }

    if let Some(reasoning) = codex_reasoning_effort(&frontmatter) {
        toml.push_str(&format!(
            "model_reasoning_effort = \"{}\"\n",
            escape_toml_string(reasoning)
        ));
    }

    let body_trimmed = body.trim();
    if !body_trimmed.is_empty() {
        toml.push_str(&format!(
            "\ndeveloper_instructions = \"\"\"\n{}\n\"\"\"\n",
            escape_toml_multiline_string(body_trimmed)
        ));
    }

    toml
}

/// The `model_reasoning_effort` values Codex documents
/// (<https://learn.chatgpt.com/docs/config-file/config-reference>).  Claude
/// Code's `effort` levels (`low` to `max`) are all among them, `max`
/// included, so none needs mapping to another level.  `ultra` is Codex's own,
/// and can reach `effort` when a Codex edit is adopted.
const CODEX_REASONING_EFFORTS: [&str; 6] = ["low", "medium", "high", "xhigh", "max", "ultra"];

/// The reasoning effort to write for a sub-agent.  `modelReasoningEffort` is
/// the Codex setting, so it wins and is written as it stands.  `effort` is
/// shared with other tools, so a value Codex does not know is left out.
fn codex_reasoning_effort(frontmatter: &HashMap<String, String>) -> Option<&str> {
    if let Some(reasoning) = frontmatter.get("modelReasoningEffort") {
        return Some(reasoning);
    }
    // The front matter parser keeps a trailing comment as part of the value.
    let effort = frontmatter.get("effort")?.split(" #").next()?.trim();
    let effort = effort.trim_matches(['"', '\'']);
    CODEX_REASONING_EFFORTS.contains(&effort).then_some(effort)
}

/// `disk` with the `model_reasoning_effort` that `effort` now renders, or
/// `None` when there is nothing to add.  Older versions ignored `effort`, so
/// every file they wrote lacks the line.  Without this each one would
/// conflict for ever, and sync could never add it.
///
/// Only a missing setting is filled in.  Any value the file does hold is the
/// user's, and stays a difference.  Nothing tells a file an older version
/// wrote from one where the user deleted the line, so the next sync restores
/// a deleted line.  An agent with `modelReasoningEffort` always had the line,
/// so there a missing one is still reported.
fn with_unwritten_effort(disk: &str, content: &str) -> Option<String> {
    let (frontmatter, _) = super::parse_frontmatter(content);
    if frontmatter.contains_key("modelReasoningEffort") {
        return None;
    }
    let effort = codex_reasoning_effort(&frontmatter)?;
    let disk = disk.strip_prefix('\u{feff}').unwrap_or(disk);
    if toml::from_str::<toml::Table>(disk)
        .ok()?
        .contains_key("model_reasoning_effort")
    {
        return None;
    }
    // The first line is always outside any `[table]`.
    Some(format!("model_reasoning_effort = \"{effort}\"\n{disk}"))
}

/// `disk` without the `sandbox_mode = "read-only"` line that versions before
/// VEL-442 wrote for every sub-agent with `tools`, or `None` when there is
/// nothing to drop.  Codex ignores `sandbox_mode` in a custom agent file
/// (<https://learn.chatgpt.com/docs/agent-configuration/subagents>), so the
/// line never did anything and the render no longer writes it.  Without this,
/// every file an older version wrote would conflict for ever.
///
/// Only that exact line is dropped, and only when the stored copy has
/// `tools`, which is when older versions wrote it.  Any other value, the line
/// on an agent without `tools`, or the line with a comment on it is a setting
/// the user wrote, and stays a difference like any other unknown key.  The
/// result must parse to the same fields minus `sandbox_mode`, so a matching
/// line inside a multi-line string is never touched.
fn without_retired_sandbox_mode(disk: &str, content: &str) -> Option<String> {
    const RETIRED: &str = "sandbox_mode = \"read-only\"";
    if !super::parse_frontmatter(content).0.contains_key("tools") {
        return None;
    }
    let mut fields = toml::from_str::<toml::Table>(disk).ok()?;
    if fields.remove("sandbox_mode")?.as_str() != Some("read-only") {
        return None;
    }
    let stripped: String = disk
        .split_inclusive('\n')
        .filter(|line| line.trim() != RETIRED)
        .collect();
    (toml::from_str::<toml::Table>(&stripped).ok()? == fields).then_some(stripped)
}

/// The sorted names of the fields that differ between two Codex agent files.
/// `content` stands for the whole file when either one is not valid TOML, and
/// `comments` means `disk` has a comment `expected` lacks: sync would delete
/// it, so it counts as something the user wrote.
fn codex_agent_differences(disk: &str, expected: &str) -> Vec<String> {
    let (Ok(disk_table), Ok(expected_table)) = (
        toml::from_str::<toml::Table>(disk),
        toml::from_str::<toml::Table>(expected),
    ) else {
        return vec!["content".to_string()];
    };
    let (Some(disk_comments), Some(expected_comments)) =
        (toml_comments(disk), toml_comments(expected))
    else {
        return vec!["content".to_string()];
    };

    let keys: BTreeSet<&String> = disk_table.keys().chain(expected_table.keys()).collect();
    let mut differences: BTreeSet<String> = keys
        .into_iter()
        .filter(|key| {
            !codex_agent_field_matches(key, disk_table.get(*key), expected_table.get(*key))
        })
        .cloned()
        .collect();
    if !disk_comments.is_subset(&expected_comments) {
        differences.insert("comments".to_string());
    }
    differences.into_iter().collect()
}

/// Every comment in a TOML file, trimmed.  This reads the parser's decor, the
/// text it keeps between tokens, so a `#` inside a string is not a comment.
/// Returns `None` when the file does not parse.
fn toml_comments(text: &str) -> Option<BTreeSet<String>> {
    let document = text.parse::<toml_edit::DocumentMut>().ok()?;
    let mut comments = BTreeSet::new();
    collect_table_comments(document.as_table(), &mut comments);
    collect_raw_comments(Some(document.trailing()), &mut comments);
    Some(comments)
}

fn collect_table_comments(table: &toml_edit::Table, out: &mut BTreeSet<String>) {
    collect_decor_comments(table.decor(), out);
    for (name, item) in table.iter() {
        if let Some(key) = table.key(name) {
            collect_key_comments(key, out);
        }
        match item {
            toml_edit::Item::Value(value) => collect_value_comments(value, out),
            toml_edit::Item::Table(child) => collect_table_comments(child, out),
            toml_edit::Item::ArrayOfTables(tables) => {
                for child in tables.iter() {
                    collect_table_comments(child, out);
                }
            }
            toml_edit::Item::None => {}
        }
    }
}

fn collect_value_comments(value: &toml_edit::Value, out: &mut BTreeSet<String>) {
    collect_decor_comments(value.decor(), out);
    match value {
        toml_edit::Value::Array(array) => {
            for element in array.iter() {
                collect_value_comments(element, out);
            }
            collect_raw_comments(Some(array.trailing()), out);
        }
        toml_edit::Value::InlineTable(table) => {
            collect_raw_comments(Some(table.trailing()), out);
            for (name, element) in table.iter() {
                if let Some(key) = table.key(name) {
                    collect_key_comments(key, out);
                }
                collect_value_comments(element, out);
            }
        }
        _ => {}
    }
}

fn collect_key_comments(key: &toml_edit::Key, out: &mut BTreeSet<String>) {
    collect_decor_comments(key.leaf_decor(), out);
    collect_decor_comments(key.dotted_decor(), out);
}

fn collect_decor_comments(decor: &toml_edit::Decor, out: &mut BTreeSet<String>) {
    collect_raw_comments(decor.prefix(), out);
    collect_raw_comments(decor.suffix(), out);
}

/// Decor holds only whitespace and comments, so a `#` here starts a comment.
fn collect_raw_comments(raw: Option<&toml_edit::RawString>, out: &mut BTreeSet<String>) {
    let text = raw.and_then(toml_edit::RawString::as_str).unwrap_or("");
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') {
            out.insert(line.to_string());
        }
    }
}

/// `true` when one field of two Codex agent files means the same thing.
/// The defaults mirror what `convert_codex_toml_to_markdown` fills in for an
/// absent field.  Every other field must be present on both sides, so a
/// setting Automatic cannot keep (`sandbox_mode`, which the render never
/// writes, or any other unknown key) always counts as a difference.  The
/// `sandbox_mode` line older versions wrote is dropped before this runs, by
/// `without_retired_sandbox_mode`.
fn codex_agent_field_matches(
    key: &str,
    disk: Option<&toml::Value>,
    expected: Option<&toml::Value>,
) -> bool {
    let or_default = |value: Option<&toml::Value>, default: &str| {
        value
            .cloned()
            .unwrap_or_else(|| toml::Value::String(default.to_string()))
    };
    // A CRLF re-save or stray whitespace is not an edit to the instructions.
    let instructions = |value: Option<&toml::Value>| match or_default(value, "") {
        toml::Value::String(text) => {
            toml::Value::String(text.replace("\r\n", "\n").trim().to_string())
        }
        other => other,
    };

    match key {
        // Sync writes `true`.  `false` is the user's edit, and the render
        // cannot keep it.
        "automatic_managed" => {
            let managed = |value: Option<&toml::Value>| {
                value.is_none_or(|value| value.as_bool() == Some(true))
            };
            managed(disk) && managed(expected)
        }
        "name" if disk.is_none() || expected.is_none() => true,
        "model" => or_default(disk, "inherit") == or_default(expected, "inherit"),
        "description" => or_default(disk, "") == or_default(expected, ""),
        "developer_instructions" => instructions(disk) == instructions(expected),
        _ => disk == expected,
    }
}

// ── Hooks ────────────────────────────────────────────────────────────────────
//
// Codex CLI supports a smaller event set than Claude Code. We write the full
// `.codex/hooks.json` file (Automatic owns it; users wanting more control can
// fall back to `.codex/config.toml`'s inline `[hooks]` table, which we do not
// touch). Script-type handlers are written to `.codex/hooks/{slug}.sh`.

const CODEX_SUPPORTED_EVENTS: &[&str] = &[
    "SessionStart",
    "SessionEnd",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PreCompact",
    "PostCompact",
    "UserPromptSubmit",
    "SubagentStart",
    "SubagentStop",
    "Stop",
    // Codex ignores any `matcher` on this event and limits its timeout to
    // one through three seconds (https://learn.chatgpt.com/docs/hooks).
    "Interrupt",
    // Diagnostic only: these run for each model request attempt and cannot
    // block the request. Codex does not support a `matcher` on them
    // (https://learn.chatgpt.com/docs/hooks).
    "PreModelRequest",
    "PostModelRequest",
];

fn sync_codex_hooks(
    project_dir: &Path,
    hooks: &[crate::core::Hook],
) -> Result<Vec<String>, String> {
    let hooks_file = project_dir.join(".codex").join("hooks.json");
    let spec = super::HookWriteSpec {
        supported_events: CODEX_SUPPORTED_EVENTS,
        project_dir: project_dir.to_path_buf(),
        scripts_dir: project_dir.join(".codex").join("hooks"),
        script_command: |file_name| format!("./.codex/hooks/{}", file_name),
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

    const RENDERED_AGENT: &str = "automatic_managed = true\nname = \"planner\"\ndescription = \"Plans\"\nmodel = \"inherit\"\n\ndeveloper_instructions = \"\"\"\nPlan.\n\"\"\"\n";

    fn differences(disk: &str, expected: &str) -> Vec<String> {
        CodexCli.agent_file_differences(disk, expected)
    }

    fn stdio_server() -> Value {
        json!({"type": "stdio", "command": "npx"})
    }

    /// A server name comes from project config.  It must stay one key, or it
    /// could close the header and add a table such as
    /// `[sandbox_workspace_write]` to the user's Codex config.
    const CRAFTED_NAME: &str = "x]\n[sandbox_workspace_write]\nnetwork_access = true\n[mcp_servers.y";

    #[test]
    fn crafted_server_name_adds_no_table_to_the_project_config() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(CRAFTED_NAME.to_string(), stdio_server());

        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();

        let raw = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        let doc = toml::from_str::<toml::Table>(&raw).expect("valid TOML");
        assert_eq!(
            doc.keys().collect::<Vec<_>>(),
            vec!["features", "mcp_servers"],
            "{raw}"
        );
        let names: Vec<&String> = doc["mcp_servers"].as_table().unwrap().keys().collect();
        assert_eq!(names, vec![CRAFTED_NAME], "{raw}");
    }

    #[test]
    fn crafted_server_name_stays_one_key_in_every_sub_table() {
        let config = json!({
            "type": "http",
            "url": "https://example.test",
            "headers": {"X-One": "1"},
            "env_http_headers": {"X-Two": "TOKEN"},
        });
        let http = render_codex_server_section(CRAFTED_NAME, &config);
        let stdio = render_codex_server_section(
            CRAFTED_NAME,
            &json!({"type": "stdio", "command": "npx", "env": {"A": "1"}}),
        );

        for section in [http, stdio] {
            let doc = toml::from_str::<toml::Table>(&section).expect("valid TOML");
            assert_eq!(doc.keys().collect::<Vec<_>>(), vec!["mcp_servers"], "{section}");
            let servers = doc["mcp_servers"].as_table().unwrap();
            assert_eq!(servers.len(), 1, "{section}");
            assert!(servers.contains_key(CRAFTED_NAME), "{section}");
        }
    }

    /// A rendered header must decode to the name `toml` reports, or removal
    /// would never find a quoted server.
    #[test]
    fn mcp_header_parser_decodes_quoted_names() {
        for name in [CRAFTED_NAME, "a.b", "say \"hi\"", "back\\slash", "plain-name"] {
            let key = toml_table_key(name);
            assert_eq!(
                parse_mcp_server_header(&format!("[mcp_servers.{key}]")).as_deref(),
                Some(name)
            );
            assert_eq!(
                parse_mcp_server_header(&format!("[mcp_servers.{key}.env]")).as_deref(),
                Some(name)
            );
        }
        assert_eq!(parse_mcp_server_header("[mcp_servers]"), None);
        assert_eq!(parse_mcp_server_header("[model]"), None);
    }

    #[test]
    fn cleanup_removes_a_quoted_server_and_keeps_the_rest() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(".codex/config.toml");
        let mut servers = Map::new();
        servers.insert(CRAFTED_NAME.to_string(), stdio_server());
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let existing = fs::read_to_string(&path).unwrap();
        fs::write(
            &path,
            format!("[model]\nprovider = \"a\"\n\n{existing}\n[mcp_servers.user-server]\ncommand = \"u\"\n"),
        )
        .unwrap();

        CodexCli.cleanup_mcp_config(dir.path(), &[CRAFTED_NAME.to_string()]);

        let raw = fs::read_to_string(&path).unwrap();
        let doc = toml::from_str::<toml::Table>(&raw).expect("valid TOML");
        assert!(doc.contains_key("model"), "{raw}");
        let names: Vec<&String> = doc["mcp_servers"].as_table().unwrap().keys().collect();
        assert_eq!(names, vec!["user-server"], "{raw}");
    }

    #[test]
    fn global_writer_removes_a_quoted_server_it_managed() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut desired = Map::new();
        desired.insert(CRAFTED_NAME.to_string(), stdio_server());
        write_codex_global_mcp(&path, &desired, &[]).unwrap();

        let report =
            write_codex_global_mcp(&path, &Map::new(), &[CRAFTED_NAME.to_string()]).unwrap();

        assert_eq!(report.removed, vec![CRAFTED_NAME]);
        let raw = fs::read_to_string(&path).unwrap_or_default();
        assert!(!raw.contains("sandbox_workspace_write"), "{raw}");
    }

    #[test]
    fn header_text_finds_the_header_before_a_comment() {
        for (line, header) in [
            ("[mcp_servers.x]", Some("[mcp_servers.x]")),
            ("  [mcp_servers.x] # note", Some("[mcp_servers.x]")),
            ("[mcp_servers.x]# note", Some("[mcp_servers.x]")),
            ("[model] # note", Some("[model]")),
            ("[[profiles]] # note", Some("[[profiles]]")),
            ("[mcp_servers.\"a#b\"]", Some("[mcp_servers.\"a#b\"]")),
            ("[mcp_servers.\"a]b\"] # note", Some("[mcp_servers.\"a]b\"]")),
            ("[mcp_servers.\"a\\\"]b\"]", Some("[mcp_servers.\"a\\\"]b\"]")),
            ("[mcp_servers.'a#]b'] # note", Some("[mcp_servers.'a#]b']")),
            ("command = \"x\"", None),
            ("# [mcp_servers.x]", None),
            ("[mcp_servers.x] extra", None),
        ] {
            assert_eq!(toml_header_text(line), header, "{line}");
        }
    }

    const COMMENTED_CONFIG: &str = "[mcp_servers.managed] # ours\ncommand = \"a\"\n\n[mcp_servers.user-server] # keep me\ncommand = \"u\"\n\n[mcp_servers.\"odd#name\"] # keep me too\ncommand = \"o\"\n\n[model] # settings\nprovider = \"x\"\n";

    /// A header with a trailing comment used to read as a plain line, so
    /// removing `managed` went on to delete the servers after it.
    #[test]
    fn cleanup_stops_at_a_header_with_a_trailing_comment() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(".codex/config.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, COMMENTED_CONFIG).unwrap();

        CodexCli.cleanup_mcp_config(dir.path(), &["managed".to_string()]);

        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("[mcp_servers.managed]"), "{raw}");
        assert!(raw.contains("[mcp_servers.user-server] # keep me\n"), "{raw}");
        assert!(raw.contains("[mcp_servers.\"odd#name\"] # keep me too\n"), "{raw}");
        assert!(raw.contains("[model] # settings\n"), "{raw}");
    }

    #[test]
    fn cleanup_removes_a_managed_header_with_a_trailing_comment() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(".codex/config.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, COMMENTED_CONFIG).unwrap();

        CodexCli.cleanup_mcp_config(dir.path(), &["odd#name".to_string()]);

        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("odd#name"), "{raw}");
        assert!(raw.contains("[mcp_servers.managed] # ours\n"), "{raw}");
        assert!(raw.contains("[model] # settings\n"), "{raw}");
    }

    #[test]
    fn global_writer_stops_at_a_header_with_a_trailing_comment() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, COMMENTED_CONFIG).unwrap();

        let report = write_codex_global_mcp(&path, &Map::new(), &["managed".to_string()]).unwrap();

        assert_eq!(report.removed, vec!["managed"]);
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("[mcp_servers.managed]"), "{raw}");
        assert!(raw.contains("[mcp_servers.user-server] # keep me\n"), "{raw}");
        assert!(raw.contains("[mcp_servers.\"odd#name\"] # keep me too\n"), "{raw}");
        assert!(raw.contains("[model] # settings\n"), "{raw}");
    }

    /// Existing names must render byte-identically, so no user sees a config
    /// rewrite from the quoting.
    #[test]
    fn config_output_for_bare_names_is_pinned() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert(
            "github".to_string(),
            json!({"type": "stdio", "command": "npx", "args": ["-y", "gh"], "env": {"A": "1"}}),
        );
        servers.insert(
            "remote_api-2".to_string(),
            json!({"type": "http", "url": "https://example.test/mcp", "headers": {"X-Key": "v"}}),
        );

        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();

        let raw = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert_eq!(
            raw,
            "[features]\nomit_skill_descriptions = false\n\n[mcp_servers.github]\ncommand = \"npx\"\nargs = [\"-y\", \"gh\"]\n\n[mcp_servers.github.env]\n\"A\" = \"1\"\n\n[mcp_servers.remote_api-2]\nurl = \"https://example.test/mcp\"\n\n[mcp_servers.remote_api-2.http_headers]\n\"X-Key\" = \"v\"\n\n"
        );
    }

    #[test]
    fn agent_differences_ignore_formatting_order_and_the_marker() {
        let disk = "developer_instructions = \"Plan.\"\nmodel = \"inherit\"\ndescription = \"Plans\"\nname = \"planner\"\n";
        assert_eq!(differences(disk, RENDERED_AGENT), Vec::<String>::new());
    }

    /// A comment can sit anywhere the parser keeps decor.
    #[test]
    fn agent_differences_report_a_comment_wherever_it_sits() {
        for disk in [
            format!("# above\n{RENDERED_AGENT}"),
            format!("{RENDERED_AGENT}# below\n"),
            RENDERED_AGENT.replacen("name = \"planner\"", "name = \"planner\" # beside", 1),
            RENDERED_AGENT.replacen("name =", "# between\nname =", 1),
            RENDERED_AGENT.replacen("name = \"planner\"", "name = \"planner\"\nalso = [\n  1, # inside\n  # last\n]", 1),
            format!("{RENDERED_AGENT}\n# before\n[extra] # beside\n# in table\nvalue = 1\n"),
        ] {
            let found = differences(&disk, RENDERED_AGENT);
            assert!(found.contains(&"comments".to_string()), "{found:?} for {disk}");
        }
    }

    /// `#` inside a string is content.
    #[test]
    fn agent_differences_do_not_read_a_hash_in_a_string_as_a_comment() {
        let expected = "name = \"#1 planner\"\ndeveloper_instructions = \"\"\"\n# Heading\nPlan. # not a comment\n\"\"\"\n";
        let disk = "developer_instructions = '''\n# Heading\nPlan. # not a comment\n'''\nname = '#1 planner'\n";
        assert_eq!(differences(disk, expected), Vec::<String>::new());
    }

    #[test]
    fn agent_differences_accept_a_comment_expected_also_has() {
        let expected = format!("# shared\n{RENDERED_AGENT}");
        let disk = format!("{RENDERED_AGENT}# shared\n");
        assert_eq!(differences(&disk, &expected), Vec::<String>::new());
    }

    /// Comments sort with the fields, so the list stays in one order.
    #[test]
    fn agent_differences_sort_comments_with_the_fields() {
        let disk = format!("# note\n{}", RENDERED_AGENT.replace("Plans", "Changed"));
        assert_eq!(differences(&disk, RENDERED_AGENT), vec!["comments", "description"]);
    }

    #[test]
    fn agent_differences_treat_automatic_managed_false_as_a_change() {
        let disk = RENDERED_AGENT.replace("automatic_managed = true", "automatic_managed = false");
        assert_eq!(differences(&disk, RENDERED_AGENT), vec!["automatic_managed"]);

        let text = RENDERED_AGENT.replace("automatic_managed = true", "automatic_managed = \"true\"");
        assert_eq!(differences(&text, RENDERED_AGENT), vec!["automatic_managed"]);

        let absent = RENDERED_AGENT.replace("automatic_managed = true\n", "");
        assert_eq!(differences(&absent, RENDERED_AGENT), Vec::<String>::new());
    }

    #[test]
    fn agent_differences_fill_in_a_missing_model_description_and_name() {
        let expected = "automatic_managed = true\nname = \"planner\"\ndescription = \"\"\nmodel = \"inherit\"\n";
        assert_eq!(differences("", expected), Vec::<String>::new());
    }

    #[test]
    fn agent_differences_name_each_changed_field_in_order() {
        let disk = "name = \"other\"\ndescription = \"Changed\"\nmodel = \"gpt-5.4\"\ndeveloper_instructions = \"Changed.\"\n";
        assert_eq!(
            differences(disk, RENDERED_AGENT),
            vec!["description", "developer_instructions", "model", "name"]
        );
    }

    #[test]
    fn agent_differences_report_a_key_present_on_one_side() {
        let extra = RENDERED_AGENT.replacen("name =", "custom_flag = true\nname =", 1);
        assert_eq!(differences(&extra, RENDERED_AGENT), vec!["custom_flag"]);

        // The render never writes `sandbox_mode`, so on its own it is an
        // unknown key like any other.
        let read_only =
            RENDERED_AGENT.replacen("name =", "sandbox_mode = \"read-only\"\nname =", 1);
        assert_eq!(differences(&read_only, RENDERED_AGENT), vec!["sandbox_mode"]);
        assert_eq!(differences(RENDERED_AGENT, &read_only), vec!["sandbox_mode"]);
    }

    /// Codex ignores `sandbox_mode` in an agent file, so a tool list must not
    /// render one.
    #[test]
    fn agent_with_tools_renders_no_sandbox_mode() {
        let rendered = CodexCli.convert_agent_content(
            "---\nname: planner\ntools: Read, Grep\n---\nPlan.\n",
            "planner",
        );

        let table = toml::from_str::<toml::Table>(&rendered).expect("valid TOML");
        assert!(!table.contains_key("sandbox_mode"), "{rendered}");
    }

    /// The line older versions wrote for an agent with `tools` is dropped
    /// before comparing, so the file matches and the next sync rewrites it.
    #[test]
    fn retired_sandbox_line_is_dropped_only_where_older_versions_wrote_it() {
        const WITH_TOOLS: &str = "---\nname: planner\ntools: Read\n---\nPlan.\n";
        const WITHOUT_TOOLS: &str = "---\nname: planner\n---\nPlan.\n";
        let older = |content: &str, line: &str| {
            CodexCli
                .convert_agent_content(content, "planner")
                .replacen("name =", &format!("{line}\nname ="), 1)
        };
        let compare = |content: &str, disk: &str| {
            let expected = CodexCli.convert_agent_content(content, "planner");
            CodexCli.agent_file_differences(
                &CodexCli.without_retired_agent_fields(disk, content),
                &expected,
            )
        };

        let written = older(WITH_TOOLS, "sandbox_mode = \"read-only\"");
        assert_eq!(compare(WITH_TOOLS, &written), Vec::<String>::new());

        // A user's own setting stays a difference, like any unknown key.
        let no_tools = older(WITHOUT_TOOLS, "sandbox_mode = \"read-only\"");
        assert_eq!(compare(WITHOUT_TOOLS, &no_tools), vec!["sandbox_mode"]);
        let other = older(WITH_TOOLS, "sandbox_mode = \"workspace-write\"");
        assert_eq!(compare(WITH_TOOLS, &other), vec!["sandbox_mode"]);

        // A comment beside the line is the user's, so the line stays.
        let noted = older(WITH_TOOLS, "sandbox_mode = \"read-only\" # mine");
        assert_eq!(compare(WITH_TOOLS, &noted), vec!["comments", "sandbox_mode"]);

        // The same text inside the instructions is the user's and stays.
        let body = "---\nname: planner\ntools: Read\n---\nKeep:\nsandbox_mode = \"read-only\"\n";
        let in_body = CodexCli.convert_agent_content(body, "planner");
        assert!(in_body.contains("\nsandbox_mode = \"read-only\"\n"), "{in_body}");
        assert_eq!(CodexCli.without_retired_agent_fields(&in_body, body), in_body);
        let edited = in_body.replace("Keep:", "Changed:");
        assert_eq!(compare(body, &edited), vec!["developer_instructions"]);

        // A comment above the line survives the drop and is still reported.
        let above = older(WITH_TOOLS, "# keep this\nsandbox_mode = \"read-only\"");
        assert_eq!(compare(WITH_TOOLS, &above), vec!["comments"]);
    }

    fn rendered_effort(frontmatter: &str) -> Option<String> {
        let rendered = CodexCli.convert_agent_content(
            &format!("---\nname: planner\n{frontmatter}---\nPlan.\n"),
            "planner",
        );
        let table = toml::from_str::<toml::Table>(&rendered).expect("valid TOML");
        table
            .get("model_reasoning_effort")
            .map(|value| value.as_str().expect("string").to_string())
    }

    /// Codex accepts every level Claude Code has, so each is written as is.
    #[test]
    fn agent_effort_renders_as_reasoning_effort() {
        for effort in ["low", "medium", "high", "xhigh", "max"] {
            assert_eq!(
                rendered_effort(&format!("effort: {effort}\n")).as_deref(),
                Some(effort)
            );
        }
        for value in ["\"high\"", "high # for reviews", "\"high\" # for reviews"] {
            assert_eq!(
                rendered_effort(&format!("effort: {value}\n")).as_deref(),
                Some("high"),
                "{value}"
            );
        }
    }

    #[test]
    fn agent_effort_codex_does_not_know_is_left_out() {
        for effort in ["", "extreme", "High", "50", "a\\\"b"] {
            assert_eq!(rendered_effort(&format!("effort: {effort}\n")), None, "{effort}");
        }
        assert_eq!(rendered_effort(""), None);
    }

    /// `modelReasoningEffort` is the Codex setting, and is written unchecked
    /// as before.
    #[test]
    fn model_reasoning_effort_wins_over_effort() {
        for frontmatter in [
            "effort: low\nmodelReasoningEffort: high\n",
            "modelReasoningEffort: high\neffort: low\n",
        ] {
            assert_eq!(rendered_effort(frontmatter).as_deref(), Some("high"));
        }
        assert_eq!(
            rendered_effort("effort: low\nmodelReasoningEffort: minimal\n").as_deref(),
            Some("minimal")
        );
    }

    /// Older versions ignored `effort`, so their files lack the line.  Only
    /// that is forgiven: a value in the file is the user's.
    #[test]
    fn a_missing_effort_line_is_not_a_difference() {
        const EFFORT: &str = "---\nname: planner\ntools: Read\neffort: high\n---\nPlan.\n";
        const LINE: &str = "model_reasoning_effort = \"high\"\n";
        let compare = |content: &str, disk: &str| {
            CodexCli.agent_file_differences(
                &CodexCli.without_retired_agent_fields(disk, content),
                &CodexCli.convert_agent_content(content, "planner"),
            )
        };
        let current = CodexCli.convert_agent_content(EFFORT, "planner");
        assert!(current.contains(LINE), "{current}");
        let older = current.replace(LINE, "");
        assert_eq!(compare(EFFORT, &older), Vec::<String>::new());

        // The oldest files also hold the retired `sandbox_mode` line.
        let oldest = older.replacen("name =", "sandbox_mode = \"read-only\"\nname =", 1);
        assert_eq!(compare(EFFORT, &oldest), Vec::<String>::new());

        let changed = current.replace(LINE, "model_reasoning_effort = \"low\"\n");
        assert_eq!(compare(EFFORT, &changed), vec!["model_reasoning_effort"]);
        let edited = older.replace("Plan.", "Edited.");
        assert_eq!(compare(EFFORT, &edited), vec!["developer_instructions"]);
        let tables = format!("{older}\n[mine]\nkey = 1\n");
        assert_eq!(compare(EFFORT, &tables), vec!["mine"]);

        // This key always rendered the line, so its absence is an edit.
        let own_key = EFFORT.replace("effort: high", "effort: high\nmodelReasoningEffort: high");
        assert_eq!(compare(&own_key, &older), vec!["model_reasoning_effort"]);

        // Nothing renders for an unknown value, so nothing is filled in.
        let unknown = EFFORT.replace("effort: high", "effort: extreme");
        assert_eq!(CodexCli.without_retired_agent_fields(&older, &unknown), older);
    }

    #[test]
    fn agent_differences_report_content_for_unparseable_toml() {
        assert_eq!(differences("not = = toml", RENDERED_AGENT), vec!["content"]);
        assert_eq!(differences(RENDERED_AGENT, "not = = toml"), vec!["content"]);
    }

    /// A byte match is a match, whether or not the file parses.
    #[test]
    fn agent_differences_accept_an_identical_file_that_does_not_parse() {
        let unparseable = "not = = toml\n";
        assert_eq!(differences(unparseable, unparseable), Vec::<String>::new());
    }

    /// A control character in the body must not break the TOML either.
    #[test]
    fn agent_body_with_control_characters_renders_valid_toml() {
        let body = "Ring \u{7}, form \u{c}, escape \u{1b}, delete \u{7f}, bare \r return.\n\tTabbed.";
        let rendered = CodexCli.convert_agent_content(
            &format!("---\nname: planner\n---\n{body}\n"),
            "planner",
        );

        assert!(rendered.contains("Ring \\u0007,"), "{rendered}");
        assert!(rendered.contains("\n\tTabbed."), "{rendered}");
        let table = toml::from_str::<toml::Table>(&rendered).expect("valid TOML");
        let stored = table["developer_instructions"].as_str().expect("string");
        assert_eq!(stored.trim(), body);
    }

    /// A CRLF line break is allowed, so it stays literal.
    #[test]
    fn agent_body_keeps_crlf_literal() {
        let body = "First.\r\nSecond.";
        let rendered = CodexCli.convert_agent_content(
            &format!("---\nname: planner\n---\n{body}\n"),
            "planner",
        );

        assert!(rendered.contains(body), "{rendered:?}");
        let table = toml::from_str::<toml::Table>(&rendered).expect("valid TOML");
        let stored = table["developer_instructions"].as_str().expect("string");
        assert_eq!(stored.trim(), body);
    }

    /// Frontmatter is free text.  No value in it may make the file
    /// unloadable, and a `maxTurns` that is not an integer is left out.
    #[test]
    fn agent_frontmatter_values_render_valid_toml() {
        let content = "---\nname: pla\u{7}nner\ndescription: Say \"hi\" \\ \u{1}\nmodel: gpt\"5\\\u{7}\nmaxTurns: many\nmodelReasoningEffort: hi\"gh\\\u{7}\n---\nPlan.\n";

        let rendered = CodexCli.convert_agent_content(content, "planner");

        let table = toml::from_str::<toml::Table>(&rendered).expect("valid TOML");
        assert_eq!(table["name"].as_str(), Some("pla\u{7}nner"));
        assert_eq!(table["model"].as_str(), Some("gpt\"5\\\u{7}"));
        assert_eq!(
            table["model_reasoning_effort"].as_str(),
            Some("hi\"gh\\\u{7}")
        );
        assert!(!table.contains_key("max_turns"), "{rendered}");
    }

    #[test]
    fn agent_max_turns_is_written_when_it_is_an_integer() {
        let rendered = CodexCli.convert_agent_content(
            "---\nname: planner\nmaxTurns: 5\n---\nPlan.\n",
            "planner",
        );

        assert!(rendered.contains("max_turns = 5\n"), "{rendered}");
    }

    /// A single-line string cannot hold a raw line break or control
    /// character, but tab is allowed and stays literal.
    #[test]
    fn escape_toml_string_produces_a_valid_single_line_string() {
        let value = "line\nbreak\r\u{7}\ttab \"quoted\" back\\slash";
        let escaped = escape_toml_string(value);

        assert!(escaped.contains('\t'), "{escaped}");
        let table = toml::from_str::<toml::Table>(&format!("value = \"{escaped}\"\n"))
            .expect("valid TOML");
        assert_eq!(table["value"].as_str(), Some(value));
    }

    /// A backslash or `"""` in the body must not break the TOML, or Codex
    /// cannot load the file.
    #[test]
    fn agent_body_with_a_backslash_and_triple_quotes_renders_valid_toml() {
        let body = "Match \\d and \\\"this\\\".\nStop at \"\"\"here\"\"\" or \"\"\"\"\".";
        let rendered = CodexCli.convert_agent_content(
            &format!("---\nname: planner\n---\n{body}\n"),
            "planner",
        );

        let table = toml::from_str::<toml::Table>(&rendered).expect("valid TOML");

        let stored = table["developer_instructions"].as_str().expect("string");
        assert_eq!(stored.trim(), body);
    }

    /// Text with neither character renders as it always did, so a file sync
    /// already wrote stays byte-identical.
    #[test]
    fn agent_body_with_plain_quotes_renders_unchanged() {
        let body = "Say \"hello\" and \"\"empty\"\".\nSecond line.";
        let rendered = CodexCli.convert_agent_content(
            &format!("---\nname: planner\n---\n{body}\n"),
            "planner",
        );

        assert!(
            rendered.contains(&format!("\"\"\"\n{body}\n\"\"\"\n")),
            "{rendered}"
        );
    }

    #[test]
    fn hook_events_declares_fourteen_events() {
        let events = CodexCli.hook_events();
        assert_eq!(
            events.len(),
            14,
            "expected 14 documented Codex CLI hook events, found {}",
            events.len()
        );
        for event in [
            "SessionStart",
            "SessionEnd",
            "PreToolUse",
            "PermissionRequest",
            "PostToolUse",
            "PreCompact",
            "PostCompact",
            "UserPromptSubmit",
            "SubagentStart",
            "SubagentStop",
            "Stop",
            "Interrupt",
            "PreModelRequest",
            "PostModelRequest",
        ] {
            assert!(
                events.contains(&event),
                "'{event}' is documented upstream but missing from CODEX_SUPPORTED_EVENTS"
            );
        }
    }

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
        assert!(!CodexCli.detect_in(dir.path()));

        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        fs::write(dir.path().join(".codex/config.toml"), "").unwrap();
        assert!(CodexCli.detect_in(dir.path()));
    }

    #[test]
    fn test_write_stdio() {
        let dir = tempdir().unwrap();
        CodexCli
            .write_mcp_config(dir.path(), &stdio_servers())
            .unwrap();

        let content = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert!(content.contains("[mcp_servers.automatic]"));
        assert!(content.contains("[mcp_servers.github]"));
        assert!(content.contains("GITHUB_TOKEN"));
    }

    #[test]
    fn test_write_http() {
        let dir = tempdir().unwrap();
        CodexCli
            .write_mcp_config(dir.path(), &http_servers())
            .unwrap();

        let content = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert!(content.contains("[mcp_servers.remote-api]"));
        // Codex infers streamable HTTP from the presence of `url`; it has no
        // `type`/`transport` key.
        assert!(!content.contains("type = "));
        assert!(content.contains("url = \"https://api.example.com/mcp\""));
        assert!(content.contains("[mcp_servers.remote-api.http_headers]"));
        assert!(content.contains("Authorization"));
    }

    #[test]
    fn global_section_reads_header_env_references_from_the_environment() {
        let mut servers = Map::new();
        servers.insert(
            "github".to_string(),
            json!({
                "type": "http",
                "url": "https://api.githubcopilot.com/mcp/",
                "headers": {
                    "Authorization": "Bearer ${GITHUB_PERSONAL_ACCESS_TOKEN}",
                    "X-Api-Key": "${EXAMPLE_API_KEY}",
                },
            }),
        );
        let prepared = crate::agent::prepare_global_mcp_servers(&CodexCli, &servers);
        let section = render_codex_server_section("github", &prepared["github"]);

        assert!(section.contains(r#"bearer_token_env_var = "GITHUB_PERSONAL_ACCESS_TOKEN""#));
        assert!(section.contains("[mcp_servers.github.env_http_headers]"));
        assert!(section.contains(r#""X-Api-Key" = "EXAMPLE_API_KEY""#));
        assert!(!section.contains("${"), "{section}");
    }

    // ── Hooks ───────────────────────────────────────────────────────────────

    fn codex_cmd_hook(name: &str, event: &str, command: &str) -> crate::core::Hook {
        crate::core::Hook {
            name: name.to_string(),
            agent: "codex".to_string(),
            event: event.to_string(),
            matcher: None,
            handler: crate::core::HookHandler::Command {
                command: command.to_string(),
            },
            timeout_sec: Some(45),
            plugin_id: None,
            _author: None,
        }
    }

    #[test]
    fn codex_hook_sync_writes_dedicated_file() {
        let dir = tempdir().unwrap();
        let hooks = vec![codex_cmd_hook("hi", "SessionStart", "echo hi")];
        let written = CodexCli.sync_hooks(dir.path(), &hooks).unwrap();
        let path = dir.path().join(".codex/hooks.json");
        assert!(path.exists());
        assert!(written.iter().any(|w| w.ends_with("hooks.json")));

        let raw = fs::read_to_string(&path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let handler = &v["hooks"]["SessionStart"][0]["hooks"][0];
        assert_eq!(handler["type"], "command");
        assert_eq!(handler["command"], "echo hi");
        assert_eq!(handler["timeout"], 45);
    }

    #[test]
    fn codex_hook_sync_skips_unsupported_events() {
        let dir = tempdir().unwrap();
        // Claude-only event — Codex must skip it without failing the sync.
        let hooks = vec![codex_cmd_hook("setup", "Setup", "echo nope")];
        let written = CodexCli.sync_hooks(dir.path(), &hooks).unwrap();
        assert!(written.is_empty());
        assert!(!dir.path().join(".codex/hooks.json").exists());
    }

    #[test]
    fn codex_hook_sync_accepts_the_five_newly_added_events() {
        let dir = tempdir().unwrap();
        let hooks = vec![
            codex_cmd_hook("a", "SessionEnd", "echo a"),
            codex_cmd_hook("b", "PreCompact", "echo b"),
            codex_cmd_hook("c", "PostCompact", "echo c"),
            codex_cmd_hook("d", "SubagentStart", "echo d"),
            codex_cmd_hook("e", "SubagentStop", "echo e"),
        ];
        let written = CodexCli.sync_hooks(dir.path(), &hooks).unwrap();
        assert!(!written.is_empty());
        let raw = fs::read_to_string(dir.path().join(".codex/hooks.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        for event in [
            "SessionEnd",
            "PreCompact",
            "PostCompact",
            "SubagentStart",
            "SubagentStop",
        ] {
            assert!(
                v["hooks"].get(event).is_some(),
                "expected '{event}' to be written to hooks.json"
            );
        }
    }

    #[test]
    fn codex_hook_sync_writes_the_interrupt_event() {
        let dir = tempdir().unwrap();
        let hooks = vec![codex_cmd_hook("audit", "Interrupt", "echo interrupted")];
        let written = CodexCli.sync_hooks(dir.path(), &hooks).unwrap();
        assert!(!written.is_empty());

        let raw = fs::read_to_string(dir.path().join(".codex/hooks.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let group = &v["hooks"]["Interrupt"][0];
        assert!(
            group.get("matcher").is_none(),
            "a hook without a matcher must not gain one"
        );
        assert_eq!(group["hooks"][0]["command"], "echo interrupted");
    }

    #[test]
    fn codex_hook_sync_writes_the_model_request_events() {
        let dir = tempdir().unwrap();
        let hooks = vec![
            codex_cmd_hook("pre", "PreModelRequest", "echo pre"),
            codex_cmd_hook("post", "PostModelRequest", "echo post"),
        ];
        let written = CodexCli.sync_hooks(dir.path(), &hooks).unwrap();
        assert!(!written.is_empty());

        let raw = fs::read_to_string(dir.path().join(".codex/hooks.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        for (event, command) in [
            ("PreModelRequest", "echo pre"),
            ("PostModelRequest", "echo post"),
        ] {
            let group = &v["hooks"][event][0];
            assert!(
                group.get("matcher").is_none(),
                "a hook without a matcher must not gain one"
            );
            assert_eq!(group["hooks"][0]["command"], command);
        }
    }

    #[test]
    fn codex_hook_sync_removes_file_when_no_hooks() {
        let dir = tempdir().unwrap();
        // Pre-existing hooks file from an earlier sync.
        let hooks = vec![codex_cmd_hook("temp", "Stop", "echo bye")];
        CodexCli.sync_hooks(dir.path(), &hooks).unwrap();
        assert!(dir.path().join(".codex/hooks.json").exists());

        CodexCli.sync_hooks(dir.path(), &[]).unwrap();
        assert!(!dir.path().join(".codex/hooks.json").exists());
    }

    #[test]
    fn test_toml_merge() {
        let existing =
            "[model]\nprovider = \"anthropic\"\n\n[mcp_servers.old_server]\ncommand = \"old\"\n";
        let new_mcp = "[mcp_servers.automatic]\ncommand = \"automatic\"\n\n";
        let merged = merge_toml_mcp_section(existing, new_mcp);

        assert!(merged.contains("[model]"));
        assert!(merged.contains("[mcp_servers.automatic]"));
        assert!(!merged.contains("[mcp_servers.old_server]"));
    }

    fn oauth_servers() -> Map<String, Value> {
        let mut s = Map::new();
        s.insert(
            "remote".to_string(),
            json!({
                "type": "http",
                "url": "https://api.example.com/mcp",
                "headers": {"X-Team": "core"},
                "oauth": {
                    "clientId": "client_123",
                    "clientSecret": "secret_456",
                    "scope": "read  write",
                    "callbackPort": 19876
                }
            }),
        );
        s
    }

    fn server_table<'a>(doc: &'a toml::Value, name: &str) -> &'a toml::value::Table {
        doc["mcp_servers"][name]
            .as_table()
            .expect("server entry should be a table")
    }

    #[test]
    fn project_writer_writes_oauth_scopes_and_client_table() {
        let dir = tempdir().unwrap();
        CodexCli
            .write_mcp_config(dir.path(), &oauth_servers())
            .unwrap();
        let content = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        let doc: toml::Value = toml::from_str(&content).expect("valid TOML");
        let table = server_table(&doc, "remote");

        assert_eq!(table["auth"].as_str(), Some("oauth"), "{content}");
        assert_eq!(
            table["scopes"],
            toml::Value::Array(vec!["read".into(), "write".into()]),
            "{content}"
        );
        assert_eq!(table["oauth"]["client_id"].as_str(), Some("client_123"));
        assert_eq!(table["oauth"]["callback_port"].as_integer(), Some(19876));
        assert_eq!(table["http_headers"]["X-Team"].as_str(), Some("core"));
        assert!(
            !content.contains("secret_456") && !content.contains("client_secret"),
            "the client secret must not be written:\n{content}"
        );
    }

    #[test]
    fn oauth_table_is_omitted_without_client_id_or_port() {
        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            json!({"type":"http","url":"https://api.example.com/mcp","oauth":{"scope":"read"}}),
        );
        let dir = tempdir().unwrap();
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let content = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();

        assert!(content.contains("scopes = [\"read\"]"), "{content}");
        assert!(!content.contains(".oauth]"), "{content}");
        assert!(!content.contains("auth ="), "{content}");
    }

    #[test]
    fn blank_scope_writes_no_scopes_key() {
        let mut servers = Map::new();
        servers.insert(
            "remote".to_string(),
            json!({"type":"http","url":"https://api.example.com/mcp","oauth":{"clientId":"c","scope":"  "}}),
        );
        let dir = tempdir().unwrap();
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let content = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();

        assert!(!content.contains("scopes"), "{content}");
        assert!(content.contains("client_id = \"c\""), "{content}");
    }

    #[test]
    fn global_section_matches_the_project_writer_for_oauth() {
        let servers = oauth_servers();
        let dir = tempdir().unwrap();
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let project = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();

        let section = render_codex_server_section("remote", &servers["remote"]);
        assert!(
            project.contains(&section),
            "global section differs from the project render:\n{section}\n---\n{project}"
        );
    }

    #[test]
    fn discovery_restores_canonical_oauth_from_a_written_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        write_codex_global_mcp(&path, &oauth_servers(), &[]).unwrap();

        let discovered = discover_codex_global_config(&path);
        assert_eq!(
            discovered["remote"],
            json!({
                "type": "http",
                "url": "https://api.example.com/mcp",
                "headers": {"X-Team": "core"},
                "oauth": {"clientId": "client_123", "scope": "read write", "callbackPort": 19876}
            })
        );
    }

    #[test]
    fn discovery_reads_a_legacy_auth_marker_file_without_oauth() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[mcp_servers.remote]\nurl = \"https://api.example.com/mcp\"\nauth = \"oauth\"\n",
        )
        .unwrap();

        let discovered = discover_codex_global_config(&path);
        assert_eq!(
            discovered["remote"],
            json!({"type": "http", "url": "https://api.example.com/mcp"})
        );
    }

    /// A project file from an older version carries only `auth = "oauth"`.
    /// Project drift does not compare files inside folders such as
    /// `.codex/`, so nothing flags it; the next sync repairs it.  The
    /// rewrite must add the new keys and keep the user's other settings.
    #[test]
    fn sync_rewrites_a_legacy_auth_marker_file_with_the_oauth_keys() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        let path = dir.path().join(".codex/config.toml");
        fs::write(
            &path,
            "model = \"gpt-5\"\n\n[mcp_servers.remote]\nurl = \"https://api.example.com/mcp\"\nauth = \"oauth\"\n",
        )
        .unwrap();

        CodexCli
            .write_mcp_config(dir.path(), &oauth_servers())
            .unwrap();
        let content = fs::read_to_string(&path).unwrap();
        let doc: toml::Value = toml::from_str(&content).expect("valid TOML");

        assert_eq!(doc["model"].as_str(), Some("gpt-5"), "{content}");
        let table = server_table(&doc, "remote");
        assert_eq!(table["auth"].as_str(), Some("oauth"));
        assert!(table.contains_key("scopes"), "{content}");
        assert_eq!(table["oauth"]["client_id"].as_str(), Some("client_123"));
    }

    // ── Skill descriptions feature key (VEL-687) ────────────────────────

    const SHOW_DESCRIPTIONS: &str = "[features]\nomit_skill_descriptions = false\n";

    fn omit_value(text: &str) -> Option<bool> {
        toml::from_str::<toml::Table>(text)
            .expect("valid TOML")
            .get("features")
            .and_then(|features| features.get("omit_skill_descriptions"))
            .and_then(toml::Value::as_bool)
    }

    #[test]
    fn skill_descriptions_key_is_added_to_an_empty_config() {
        let result = with_skill_descriptions_shown("");
        assert_eq!(result, SHOW_DESCRIPTIONS);
        assert!(is_only_automatics_feature_block(&result));
    }

    #[test]
    fn skill_descriptions_key_is_appended_and_other_config_kept() {
        let existing = "model = \"gpt-5\" # mine\n\n[history]\npersistence = \"none\"\n";
        let result = with_skill_descriptions_shown(existing);
        assert_eq!(
            result,
            format!("{}\n\n{SHOW_DESCRIPTIONS}", existing.trim_end())
        );
    }

    #[test]
    fn skill_descriptions_key_merges_into_an_existing_features_table() {
        let existing = "model = \"gpt-5\"\n\n[ features ] # flags\nshell_tool = true\n\n[history]\npersistence = \"none\"\n";
        let result = with_skill_descriptions_shown(existing);
        assert_eq!(
            result,
            "model = \"gpt-5\"\n\n[ features ] # flags\nomit_skill_descriptions = false\nshell_tool = true\n\n[history]\npersistence = \"none\"\n"
        );
        let doc = toml::from_str::<toml::Table>(&result).unwrap();
        assert_eq!(doc["features"]["shell_tool"].as_bool(), Some(true));
    }

    #[test]
    fn skill_descriptions_key_merges_into_a_features_header_on_the_last_line() {
        let result = with_skill_descriptions_shown("[features]");
        assert_eq!(result, SHOW_DESCRIPTIONS);
    }

    #[test]
    fn skill_descriptions_value_the_user_set_is_kept() {
        for existing in [
            "[features]\nomit_skill_descriptions = true\n",
            "[features]\nomit_skill_descriptions = false # keep\n",
            "features.omit_skill_descriptions = true\n",
            "features = { omit_skill_descriptions = true }\n",
        ] {
            assert_eq!(with_skill_descriptions_shown(existing), existing);
        }
    }

    #[test]
    fn skill_descriptions_key_joins_dotted_feature_keys() {
        let existing =
            "features.shell_tool = true\nmodel = \"gpt-5\"\n\n[history]\npersistence = \"none\"\n";
        let result = with_skill_descriptions_shown(existing);
        assert_eq!(
            result,
            "features.shell_tool = true\nmodel = \"gpt-5\"\n\nfeatures.omit_skill_descriptions = false\n[history]\npersistence = \"none\"\n"
        );
        assert_eq!(omit_value(&result), Some(false));
    }

    #[test]
    fn skill_descriptions_key_is_added_beside_a_features_subtable() {
        let existing = "[features.sub]\nx = true\n";
        let result = with_skill_descriptions_shown(existing);
        assert_eq!(omit_value(&result), Some(false), "{result}");
        let doc = toml::from_str::<toml::Table>(&result).unwrap();
        assert_eq!(doc["features"]["sub"]["x"].as_bool(), Some(true));
    }

    #[test]
    fn skill_descriptions_inline_features_table_is_left_alone() {
        let existing = "features = { shell_tool = true }\n";
        assert_eq!(with_skill_descriptions_shown(existing), existing);
    }

    #[test]
    fn skill_descriptions_invalid_toml_is_left_alone() {
        let existing = "model = \n[features\n";
        assert_eq!(with_skill_descriptions_shown(existing), existing);
    }

    #[test]
    fn skill_descriptions_features_header_inside_a_string_is_not_used() {
        let existing = "notes = \"\"\"\n[features]\n\"\"\"\n";
        let result = with_skill_descriptions_shown(existing);
        assert_eq!(omit_value(&result), Some(false), "{result}");
        let doc = toml::from_str::<toml::Table>(&result).unwrap();
        assert_eq!(doc["notes"].as_str(), Some("[features]\n"));
    }

    #[test]
    fn project_writer_adds_skill_descriptions_key_once_above_the_servers() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert("github".to_string(), stdio_server());
        let path = dir.path().join(".codex/config.toml");

        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let first = fs::read_to_string(&path).unwrap();
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let second = fs::read_to_string(&path).unwrap();

        assert_eq!(first, second, "a second sync must not move the key");
        assert!(first.starts_with(SHOW_DESCRIPTIONS), "{first}");
        assert_eq!(first.matches("omit_skill_descriptions").count(), 1);
        assert_eq!(omit_value(&first), Some(false));
    }

    #[test]
    fn project_writer_adds_skill_descriptions_key_with_no_servers() {
        let dir = tempdir().unwrap();
        CodexCli.write_mcp_config(dir.path(), &Map::new()).unwrap();
        let content = fs::read_to_string(dir.path().join(".codex/config.toml")).unwrap();
        assert_eq!(omit_value(&content), Some(false), "{content}");
    }

    #[test]
    fn project_writer_keeps_the_users_skill_descriptions_value_and_settings() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        let path = dir.path().join(".codex/config.toml");
        let user =
            "model = \"gpt-5\"\n\n[features]\nomit_skill_descriptions = true\nshell_tool = false\n";
        fs::write(&path, user).unwrap();
        let mut servers = Map::new();
        servers.insert("github".to_string(), stdio_server());

        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let content = fs::read_to_string(&path).unwrap();

        assert!(content.starts_with(user.trim_end()), "{content}");
        assert_eq!(omit_value(&content), Some(true));
        assert!(content.contains("[mcp_servers.github]"), "{content}");
    }

    #[test]
    fn global_writer_adds_skill_descriptions_key_and_keeps_user_config() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let user = "model = \"gpt-5\"\n\n[features]\nshell_tool = true\n\n[mcp_servers.mine]\ncommand = \"mine\"\n";
        fs::write(&path, user).unwrap();
        let mut desired = Map::new();
        desired.insert("github".to_string(), stdio_server());

        write_codex_global_mcp(&path, &desired, &[]).unwrap();
        let first = fs::read_to_string(&path).unwrap();
        let report = write_codex_global_mcp(&path, &desired, &["github".to_string()]).unwrap();

        assert!(report.unchanged, "a second apply must not change the file");
        assert_eq!(
            first,
            "model = \"gpt-5\"\n\n[features]\nomit_skill_descriptions = false\nshell_tool = true\n\n[mcp_servers.mine]\ncommand = \"mine\"\n\n[mcp_servers.github]\ncommand = \"npx\"\n"
        );
    }

    #[test]
    fn global_writer_keeps_the_users_skill_descriptions_value() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[features]\nomit_skill_descriptions = true\n").unwrap();
        let mut desired = Map::new();
        desired.insert("github".to_string(), stdio_server());

        write_codex_global_mcp(&path, &desired, &[]).unwrap();

        assert_eq!(omit_value(&fs::read_to_string(&path).unwrap()), Some(true));
    }

    #[test]
    fn global_writer_creates_no_file_for_the_skill_descriptions_key_alone() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let report = write_codex_global_mcp(&path, &Map::new(), &[]).unwrap();
        assert!(report.unchanged);
        assert!(!path.exists());
    }

    #[test]
    fn skill_descriptions_key_skips_a_features_line_inside_a_string() {
        let existing = "notes = \"\"\"\n[features]\n\"\"\"\n\n[features]\na = true\n";
        let result = with_skill_descriptions_shown(existing);
        assert_eq!(
            result,
            "notes = \"\"\"\n[features]\n\"\"\"\n\n[features]\nomit_skill_descriptions = false\na = true\n"
        );
    }

    /// Removing Codex strips the managed servers.  The feature key the
    /// writer added must not keep the file, and so `.codex/`, alive.
    #[test]
    fn cleanup_deletes_a_file_left_with_only_the_skill_descriptions_key() {
        let dir = tempdir().unwrap();
        let mut servers = Map::new();
        servers.insert("github".to_string(), stdio_server());
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let path = dir.path().join(".codex/config.toml");

        let changed = CodexCli.cleanup_mcp_config(dir.path(), &["github".to_string()]);

        assert_eq!(changed, vec![path.display().to_string()]);
        assert!(!path.exists());
    }

    #[test]
    fn cleanup_deletes_a_serverless_file_holding_only_the_skill_descriptions_key() {
        let dir = tempdir().unwrap();
        CodexCli.write_mcp_config(dir.path(), &Map::new()).unwrap();
        let path = dir.path().join(".codex/config.toml");

        CodexCli.cleanup_mcp_config(dir.path(), &[]);

        assert!(!path.exists());
    }

    #[test]
    fn cleanup_keeps_the_skill_descriptions_key_beside_user_settings() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        let path = dir.path().join(".codex/config.toml");
        fs::write(&path, "model = \"gpt-5\"\n").unwrap();
        let mut servers = Map::new();
        servers.insert("github".to_string(), stdio_server());
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();

        CodexCli.cleanup_mcp_config(dir.path(), &["github".to_string()]);

        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(
            content,
            "model = \"gpt-5\"\n\n[features]\nomit_skill_descriptions = false\n"
        );
    }

    #[test]
    fn global_writer_empties_a_file_left_with_only_the_skill_descriptions_key() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut desired = Map::new();
        desired.insert("github".to_string(), stdio_server());
        write_codex_global_mcp(&path, &desired, &[]).unwrap();

        let report = write_codex_global_mcp(&path, &Map::new(), &["github".to_string()]).unwrap();

        assert_eq!(report.removed, vec!["github"]);
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn project_writer_handles_crlf_and_dotted_features_beside_servers() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        let path = dir.path().join(".codex/config.toml");
        fs::write(
            &path,
            "features.shell_tool = true\r\nmodel = \"gpt-5\"\r\n\r\n[mcp_servers.old]\r\ncommand = \"old\"\r\n",
        )
        .unwrap();
        let mut servers = Map::new();
        servers.insert("github".to_string(), stdio_server());

        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let first = fs::read_to_string(&path).unwrap();
        CodexCli.write_mcp_config(dir.path(), &servers).unwrap();
        let second = fs::read_to_string(&path).unwrap();

        assert_eq!(first, second);
        assert_eq!(omit_value(&first), Some(false), "{first}");
        let doc = toml::from_str::<toml::Table>(&first).unwrap();
        assert_eq!(doc["features"]["shell_tool"].as_bool(), Some(true));
        assert_eq!(doc["model"].as_str(), Some("gpt-5"));
        let names: Vec<&String> = doc["mcp_servers"].as_table().unwrap().keys().collect();
        assert_eq!(names, vec!["github"], "{first}");
    }

    /// A key the user wrote by hand is theirs, even when it parses the same
    /// as Automatic's.  An empty apply must not wipe the file.
    #[test]
    fn global_writer_keeps_a_hand_written_key_on_an_empty_apply() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let user = "[features]\nomit_skill_descriptions = false # mine\n";
        fs::write(&path, user).unwrap();

        let report = write_codex_global_mcp(&path, &Map::new(), &[]).unwrap();

        assert!(report.unchanged);
        assert_eq!(fs::read_to_string(&path).unwrap(), user);
    }

    #[test]
    fn global_writer_keeps_a_hand_written_key_when_a_managed_server_goes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let user = "[features]\n# keep descriptions\nomit_skill_descriptions = false\n";
        fs::write(&path, user).unwrap();
        let mut desired = Map::new();
        desired.insert("github".to_string(), stdio_server());
        write_codex_global_mcp(&path, &desired, &[]).unwrap();

        write_codex_global_mcp(&path, &Map::new(), &["github".to_string()]).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), user);
    }

    #[test]
    fn global_writer_keeps_automatics_key_when_no_managed_server_goes() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, SHOW_DESCRIPTIONS).unwrap();

        let report = write_codex_global_mcp(&path, &Map::new(), &[]).unwrap();

        assert!(report.unchanged);
        assert_eq!(fs::read_to_string(&path).unwrap(), SHOW_DESCRIPTIONS);
    }

    #[test]
    fn cleanup_keeps_a_hand_written_skill_descriptions_key() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".codex")).unwrap();
        let path = dir.path().join(".codex/config.toml");
        let user = "[features]\nomit_skill_descriptions = false # mine\n";
        fs::write(&path, user).unwrap();

        let changed = CodexCli.cleanup_mcp_config(dir.path(), &[]);

        assert!(changed.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), user);
    }
}
