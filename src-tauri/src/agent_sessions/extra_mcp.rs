//! MCP servers added to one launch, outside any config file.
//!
//! Orchestrator runs get the orchestrator tools and the library MCP servers
//! their orchestrator lists. No secret (an `env` value, a header, the run's
//! token) is put on the command line, and each secret reaches only the
//! server that needs it, never the agent's shell.
//!
//! - Claude Code: a `--mcp-config` file with the values written in. The
//!   caller writes it where only the user can read it, and removes it when
//!   the run ends. Claude's environment gets no secrets, so its Bash tool
//!   and other stdio servers cannot read them.
//! - Codex: `-c mcp_servers.<name>.*` overrides (checked with 0.172.0). A
//!   bearer header uses `bearer_token_env_var`, other headers
//!   `env_http_headers`, under generated names `AUTOMATIC_MCP_TOKEN_<n>`. A
//!   stdio server's `env` uses `env_vars`, which forwards variables by
//!   their own names. Codex's shell leaves out every variable whose name
//!   holds `KEY` or `TOKEN` by default (checked in 0.172.0), so every value
//!   set here has such a name. A stdio server's value whose real name the
//!   shell would see travels under a generated name, and the server is
//!   started through `automatic mcp-env-exec`, which gives it the real name
//!   (see [`crate::mcp_env_exec`]). The launch turns those
//!   defaults on with `shell_environment_policy.ignore_default_excludes=false`.
//!   It sets no `exclude` list, which would replace the user's own, and
//!   which Codex refuses beside the newer `filters`. Codex starts a stdio server with
//!   its own short list of variables plus `env_vars`, so the run's token
//!   does not reach a library server (Codex 0.172.0's documented
//!   behaviour; not checked here).
//! - Cursor: ACP `mcpServers` entries, sent with `session/new` and
//!   `session/load` over the protocol, so nothing reaches argv or Cursor's
//!   environment. A stdio server gets `env: [{name, value}]`, which
//!   reached the server but not the agent's shell (checked with
//!   2026.10.22). An inherited variable is left out, and Cursor does not
//!   pass its own environment on: a stdio server gets only `HOME`,
//!   `LOGNAME`, `PATH`, `SHELL`, `TERM`, `USER` and the variables listed.
//!   No launch adds a library server to Cursor today (orchestrators do not
//!   run on it), so nothing depends on this yet. A remote server gets
//!   `type` `http` or `sse` and `headers: [{name, value}]`. ACP has no
//!   per-server approval, so the protocol itself answers the permission
//!   requests of an auto-approved server's tools. The servers of the
//!   session folder's own `.cursor/mcp.json` travel the same way, and are
//!   never auto-approved: see [`super::cursor_mcp`].
//!
//! [`render`] is pure.

use serde_json::{json, Map, Value};

use super::AgentKind;

/// One header whose value is kept out of argv.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretHeader {
    pub name: String,
    /// Text before the secret, such as `Bearer `. Empty for none.
    pub prefix: String,
    pub value: String,
}

impl std::fmt::Debug for SecretHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretHeader").field("name", &self.name).field("value", &"<redacted>").finish()
    }
}

/// One server to add.
#[derive(Clone, PartialEq, Eq)]
pub enum ExtraServer {
    /// A remote server. `sse` is the older transport.
    Http {
        name: String,
        url: String,
        sse: bool,
        headers: Vec<SecretHeader>,
        /// Its tools run without asking. Only for Automatic's own local
        /// endpoint, so it must be on 127.0.0.1.
        auto_approve: bool,
    },
    /// A local command. An `env` value of `None` inherits the variable.
    Stdio { name: String, command: String, args: Vec<String>, env: Vec<(String, Option<String>)> },
}

impl std::fmt::Debug for ExtraServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtraServer::Http { name, url, .. } => write!(f, "Http({}, {})", name, url),
            ExtraServer::Stdio { name, command, .. } => write!(f, "Stdio({}, {})", name, command),
        }
    }
}

impl ExtraServer {
    fn name(&self) -> &str {
        match self {
            ExtraServer::Http { name, .. } | ExtraServer::Stdio { name, .. } => name,
        }
    }
}

/// What a launch adds: arguments, variables for the CLI's environment, for
/// Claude the text of the config file to pass with `--mcp-config`, and for
/// Cursor the ACP `mcpServers` entries.
#[derive(Default, PartialEq, Eq)]
pub struct Rendered {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Claude only. Holds secrets: write it where only the user can read.
    pub config_file: Option<String>,
    /// Cursor only. Holds secrets: never log it.
    pub acp_servers: Vec<Value>,
    /// Cursor only: the servers whose tools the protocol allows itself.
    pub auto_allow_servers: Vec<String>,
}

impl std::fmt::Debug for Rendered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("Rendered")
            .field("args", &self.args)
            .field("env", &names)
            .field("acp_servers", &self.acp_servers.len())
            .field("auto_allow_servers", &self.auto_allow_servers)
            .finish()
    }
}

fn plain_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn env_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !key.starts_with(|c: char| c.is_ascii_digit())
}

fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

fn toml_strings(values: &[String]) -> String {
    toml::Value::Array(values.iter().cloned().map(toml::Value::String).collect()).to_string()
}

/// The arguments and environment that add `servers` to a `kind` launch.
/// `removed_env` are variables the launch strips; a Codex server may not
/// ask for one of them by name. Refuses a name, header or variable that is
/// not plain, two servers with one name, an auto-approved server off
/// 127.0.0.1, an SSE server for Codex, and two Codex servers that need one
/// variable with different values.
///
/// `automatic` is the running Automatic binary's canonical path, which a
/// Codex stdio server is started through when one of its values needs
/// renaming. `None` when it cannot be found; such a server is then refused.
/// Refuses, for every agent, a server variable in the reserved
/// `AUTOMATIC_MCP_TOKEN_` space.
pub fn render(kind: AgentKind, servers: &[ExtraServer], removed_env: &[&str], automatic: Option<&str>) -> Result<Rendered, String> {
    let mut seen: Vec<&str> = Vec::new();
    for server in servers {
        if !plain_name(server.name()) {
            return Err(format!("'{}' cannot be an MCP server name here", server.name()));
        }
        if seen.contains(&server.name()) {
            return Err(format!("The MCP server '{}' is listed twice", server.name()));
        }
        seen.push(server.name());
        if let ExtraServer::Stdio { env, name, .. } = server {
            if let Some((key, _)) = env.iter().find(|(key, _)| key.to_ascii_uppercase().starts_with(crate::mcp_env_exec::GENERATED_PREFIX)) {
                return Err(format!("The MCP server '{}' uses '{}', a name Automatic keeps for its own variables", name, key));
            }
        }
        if let ExtraServer::Http { url, auto_approve: true, .. } = server {
            if !url.starts_with("http://127.0.0.1:") {
                return Err(format!("'{}' is not a local MCP endpoint", url));
            }
        }
    }
    if servers.is_empty() {
        return Ok(Rendered::default());
    }
    match kind {
        AgentKind::Claude => Ok(render_claude(servers)),
        AgentKind::Codex => render_codex(servers, removed_env, automatic),
        AgentKind::Cursor => Ok(render_acp(servers)),
    }
}

/// Refuse a Cursor launch when an MCP server the user configured for Cursor
/// has the name of an auto-approved extra server. Cursor names a call's
/// server only by name, so such a server's tools would run without asking.
pub fn check_acp_auto_allow_names(auto_allow: &[String], configured: &[String]) -> Result<(), String> {
    match auto_allow.iter().find(|name| configured.contains(name)) {
        Some(name) => Err(format!(
            "Cursor already has an MCP server called '{}'. Rename it in Cursor's MCP settings, then start again.",
            name
        )),
        None => Ok(()),
    }
}

/// ACP `mcpServers` entries for `servers`. See the module docs.
fn render_acp(servers: &[ExtraServer]) -> Rendered {
    let mut rendered = Rendered::default();
    for server in servers {
        if let ExtraServer::Http { name, auto_approve: true, .. } = server {
            rendered.auto_allow_servers.push(name.clone());
        }
        rendered.acp_servers.push(acp_entry(server));
    }
    rendered
}

/// The ACP `mcpServers` entry for `server`. Holds its secrets. An inherited
/// variable is left out.
pub(super) fn acp_entry(server: &ExtraServer) -> Value {
    match server {
        ExtraServer::Http { name, url, sse, headers, .. } => {
            let headers: Vec<Value> =
                headers.iter().map(|h| json!({ "name": h.name, "value": format!("{}{}", h.prefix, h.value) })).collect();
            json!({ "type": if *sse { "sse" } else { "http" }, "name": name, "url": url, "headers": headers })
        }
        ExtraServer::Stdio { name, command, args, env } => {
            let env: Vec<Value> =
                env.iter().filter_map(|(key, value)| value.as_ref().map(|v| json!({ "name": key, "value": v }))).collect();
            json!({ "name": name, "command": command, "args": args, "env": env })
        }
    }
}

fn render_claude(servers: &[ExtraServer]) -> Rendered {
    let mut config = Map::new();
    let mut approved = Vec::new();
    for server in servers {
        let entry = match server {
            ExtraServer::Http { name, url, sse, headers, auto_approve } => {
                let headers: Map<String, Value> =
                    headers.iter().map(|h| (h.name.clone(), json!(format!("{}{}", h.prefix, h.value)))).collect();
                if *auto_approve {
                    approved.push(format!("mcp__{}", name));
                }
                json!({ "type": if *sse { "sse" } else { "http" }, "url": url, "headers": headers })
            }
            // An inherited variable is left out: Claude passes its own
            // environment to stdio servers.
            ExtraServer::Stdio { command, args, env: vars, .. } => {
                let vars: Map<String, Value> =
                    vars.iter().filter_map(|(key, value)| value.as_ref().map(|v| (key.clone(), json!(v)))).collect();
                json!({ "type": "stdio", "command": command, "args": args, "env": vars })
            }
        };
        config.insert(server.name().to_string(), entry);
    }
    let mut args = Vec::new();
    if !approved.is_empty() {
        // A server-wide rule: every tool of the server runs without asking.
        args.push("--allowedTools".into());
        args.push(approved.join(","));
    }
    Rendered { args, config_file: Some(json!({ "mcpServers": config }).to_string()), ..Rendered::default() }
}

fn render_codex(servers: &[ExtraServer], removed_env: &[&str], automatic: Option<&str>) -> Result<Rendered, String> {
    let mut rendered = Rendered::default();
    let mut generated = 0;
    let set = |args: &mut Vec<String>, key: String, value: String| {
        args.push("-c".into());
        args.push(format!("{}={}", key, value));
    };
    for server in servers {
        let base = format!("mcp_servers.{}", server.name());
        match server {
            ExtraServer::Http { url, sse, headers, auto_approve, name } => {
                if *sse {
                    return Err(format!("Codex cannot use the SSE MCP server '{}'", name));
                }
                set(&mut rendered.args, format!("{}.url", base), toml_string(url));
                for header in headers {
                    if !plain_name(&header.name) {
                        return Err(format!("'{}' is not a header name Codex can take", header.name));
                    }
                    let var = format!("AUTOMATIC_MCP_TOKEN_{}", generated);
                    generated += 1;
                    if header.name.eq_ignore_ascii_case("authorization") && header.prefix == "Bearer " {
                        set(&mut rendered.args, format!("{}.bearer_token_env_var", base), toml_string(&var));
                    } else if header.prefix.is_empty() {
                        set(&mut rendered.args, format!("{}.env_http_headers.{}", base, header.name), toml_string(&var));
                    } else {
                        return Err(format!("Codex cannot send the header '{}' of '{}'", header.name, name));
                    }
                    rendered.env.push((var, header.value.clone()));
                }
                if *auto_approve {
                    set(&mut rendered.args, format!("{}.default_tools_approval_mode", base), toml_string("approve"));
                }
            }
            ExtraServer::Stdio { command, args, env, name } => {
                let mut names = Vec::new();
                // Values whose real names the shell would see travel under a
                // generated name; `automatic mcp-env-exec` renames them as
                // the server starts. Real name, generated name.
                let mut renames: Vec<(String, String)> = Vec::new();
                for (key, value) in env {
                    if !env_key(key) || removed_env.contains(&key.as_str()) {
                        return Err(format!("Codex runs cannot pass '{}' to the MCP server '{}'", key, name));
                    }
                    if let (Some(value), false) = (value, hidden_from_codex_shell(key)) {
                        let var = format!("AUTOMATIC_MCP_TOKEN_{}", generated);
                        generated += 1;
                        rendered.env.push((var.clone(), value.clone()));
                        renames.push((key.clone(), var.clone()));
                        names.push(var);
                        continue;
                    }
                    if let Some(value) = value {
                        match rendered.env.iter().find(|(k, _)| k == key) {
                            Some((_, existing)) if existing != value => {
                                return Err(format!(
                                    "Two MCP servers need '{}' with different values, which Codex cannot do",
                                    key
                                ))
                            }
                            Some(_) => {}
                            None => rendered.env.push((key.clone(), value.clone())),
                        }
                    }
                    names.push(key.clone());
                }
                let (program, program_args) = if renames.is_empty() {
                    (command.clone(), args.clone())
                } else if cfg!(not(unix)) {
                    // TODO(orchestrators): `mcp-env-exec` has no Windows
                    // implementation yet. Agent sessions run on macOS and
                    // Linux only today.
                    return Err(format!("Codex runs cannot rename the variables of the MCP server '{}' on this system", name));
                } else {
                    let automatic = automatic.ok_or_else(|| {
                        format!("The running Automatic binary could not be found, so the MCP server '{}' cannot start", name)
                    })?;
                    let mut wrapped = vec!["mcp-env-exec".to_string()];
                    for (real, var) in &renames {
                        wrapped.push("--env".into());
                        wrapped.push(format!("{}={}", real, var));
                    }
                    wrapped.push("--".into());
                    wrapped.push(command.clone());
                    wrapped.extend(args.iter().cloned());
                    (automatic.to_string(), wrapped)
                };
                set(&mut rendered.args, format!("{}.command", base), toml_string(&program));
                set(&mut rendered.args, format!("{}.args", base), toml_strings(&program_args));
                set(&mut rendered.args, format!("{}.env_vars", base), toml_strings(&names));
            }
        }
    }
    // Every value set here has a name Codex's default excludes catch. Keep
    // those defaults on, whatever the user's own config says.
    if !rendered.env.is_empty() {
        set(&mut rendered.args, "shell_environment_policy.ignore_default_excludes".into(), "false".into());
    }
    Ok(rendered)
}

/// Whether Codex's default shell excludes (`*KEY*`, `*TOKEN*`, matched
/// without case) leave `name` out of the commands it runs.
fn hidden_from_codex_shell(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.contains("KEY") || upper.contains("TOKEN")
}

/// A library server's config, as sync would write it, as an [`ExtraServer`].
/// `config` has had internal fields stripped and OAuth servers replaced by
/// `mcp-proxy` stubs, so it holds no token. Refuses a shape no CLI here
/// can take.
pub fn from_library_config(name: &str, config: &Value) -> Result<ExtraServer, String> {
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array).map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    if let Some(command) = config.get("command").and_then(Value::as_str) {
        let env = config
            .get("env")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        // An empty value is Automatic's "inherit" marker.
                        let value = v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
                        (k.clone(), value)
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Ok(ExtraServer::Stdio { name: name.into(), command: command.into(), args: strings(config.get("args")), env });
    }
    if let Some(url) = config.get("url").and_then(Value::as_str) {
        let headers = config
            .get("headers")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|v| SecretHeader { name: k.clone(), prefix: String::new(), value: v.to_string() }))
                    .collect()
            })
            .unwrap_or_default();
        let sse = config.get("type").and_then(Value::as_str) == Some("sse");
        return Ok(ExtraServer::Http { name: name.into(), url: url.into(), sse, headers, auto_approve: false });
    }
    Err(format!("The MCP server '{}' has neither a command nor a URL", name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTOMATIC: Option<&str> = Some("/app/automatic");

    fn tools() -> ExtraServer {
        ExtraServer::Http {
            name: "automatic_orchestrator".into(),
            url: "http://127.0.0.1:4100/mcp".into(),
            sse: false,
            headers: vec![SecretHeader { name: "Authorization".into(), prefix: "Bearer ".into(), value: "secret-token".into() }],
            auto_approve: true,
        }
    }

    fn linear() -> ExtraServer {
        ExtraServer::Stdio {
            name: "linear".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "linear-mcp".into()],
            env: vec![("LINEAR_API_KEY".into(), Some("lin-secret".into())), ("HOME".into(), None)],
        }
    }

    fn remote() -> ExtraServer {
        ExtraServer::Http {
            name: "docs".into(),
            url: "https://docs.example.com/mcp".into(),
            sse: false,
            headers: vec![SecretHeader { name: "X-Api-Key".into(), prefix: String::new(), value: "docs-secret".into() }],
            auto_approve: false,
        }
    }

    fn no_secret_in_args(r: &Rendered) {
        let joined = r.args.join(" ");
        for secret in ["secret-token", "lin-secret", "docs-secret"] {
            assert!(!joined.contains(secret), "{} is in argv: {}", secret, joined);
        }
    }

    #[test]
    fn claude_gets_its_secrets_in_a_file_and_none_in_argv_or_its_environment() {
        let r = render(AgentKind::Claude, &[tools(), linear(), remote()], &[], AUTOMATIC).unwrap();
        no_secret_in_args(&r);
        assert!(r.env.is_empty(), "no secret in Claude's environment, so its shell cannot read one");
        assert_eq!(r.args, ["--allowedTools".to_string(), "mcp__automatic_orchestrator".to_string()]);
        let config: Value = serde_json::from_str(r.config_file.as_deref().unwrap()).unwrap();
        let servers = &config["mcpServers"];
        assert_eq!(servers["automatic_orchestrator"]["headers"]["Authorization"], "Bearer secret-token");
        assert_eq!(servers["linear"]["env"]["LINEAR_API_KEY"], "lin-secret");
        assert!(servers["linear"]["env"].get("HOME").is_none(), "an inherited variable is left to Claude");
        assert!(servers["linear"].to_string().find("secret-token").is_none(), "the run's token reaches only the tools server");
        assert_eq!(servers["docs"]["headers"]["X-Api-Key"], "docs-secret");
        assert!(!format!("{:?}", r).contains("secret"), "Debug hides the values");
    }

    #[test]
    fn cursor_gets_acp_entries_and_nothing_in_argv_or_its_environment() {
        let sse = ExtraServer::Http { name: "old".into(), url: "https://e/sse".into(), sse: true, headers: vec![], auto_approve: false };
        let r = render(AgentKind::Cursor, &[tools(), linear(), remote(), sse], &[], AUTOMATIC).unwrap();
        assert!(r.args.is_empty() && r.env.is_empty() && r.config_file.is_none());
        assert_eq!(r.auto_allow_servers, vec!["automatic_orchestrator".to_string()]);
        assert_eq!(
            r.acp_servers,
            vec![
                json!({ "type": "http", "name": "automatic_orchestrator", "url": "http://127.0.0.1:4100/mcp",
                        "headers": [{ "name": "Authorization", "value": "Bearer secret-token" }] }),
                // An inherited variable is left to Cursor's own environment.
                json!({ "name": "linear", "command": "npx", "args": ["-y", "linear-mcp"],
                        "env": [{ "name": "LINEAR_API_KEY", "value": "lin-secret" }] }),
                json!({ "type": "http", "name": "docs", "url": "https://docs.example.com/mcp",
                        "headers": [{ "name": "X-Api-Key", "value": "docs-secret" }] }),
                json!({ "type": "sse", "name": "old", "url": "https://e/sse", "headers": [] }),
            ]
        );
        assert!(!format!("{:?}", r).contains("secret"), "Debug hides the values");
    }

    #[test]
    fn an_auto_allowed_name_cursor_already_uses_is_refused() {
        let auto = vec!["automatic_orchestrator".to_string()];
        assert!(check_acp_auto_allow_names(&auto, &["linear".to_string()]).is_ok());
        assert!(check_acp_auto_allow_names(&auto, &["automatic_orchestrator".to_string()]).is_err());
        assert!(check_acp_auto_allow_names(&[], &["automatic_orchestrator".to_string()]).is_ok());
    }

    #[test]
    fn codex_gets_overrides_and_variable_names_only() {
        let r = render(AgentKind::Codex, &[tools(), linear(), remote()], &[], AUTOMATIC).unwrap();
        no_secret_in_args(&r);
        assert!(r.config_file.is_none());
        let settings: Vec<&String> = r.args.iter().skip(1).step_by(2).collect();
        assert!(r.args.iter().step_by(2).all(|a| a == "-c"));
        assert_eq!(
            settings,
            [
                "mcp_servers.automatic_orchestrator.url=\"http://127.0.0.1:4100/mcp\"",
                "mcp_servers.automatic_orchestrator.bearer_token_env_var=\"AUTOMATIC_MCP_TOKEN_0\"",
                "mcp_servers.automatic_orchestrator.default_tools_approval_mode=\"approve\"",
                "mcp_servers.linear.command=\"npx\"",
                "mcp_servers.linear.args=[\"-y\", \"linear-mcp\"]",
                "mcp_servers.linear.env_vars=[\"LINEAR_API_KEY\", \"HOME\"]",
                "mcp_servers.docs.url=\"https://docs.example.com/mcp\"",
                "mcp_servers.docs.env_http_headers.X-Api-Key=\"AUTOMATIC_MCP_TOKEN_1\"",
                "shell_environment_policy.ignore_default_excludes=false",
            ]
        );
        assert!(r.env.contains(&("LINEAR_API_KEY".to_string(), "lin-secret".to_string())));
    }

    #[test]
    fn codex_sets_values_only_under_names_its_shell_hides() {
        let r = render(AgentKind::Codex, &[tools(), linear(), remote()], &[], AUTOMATIC).unwrap();
        for (name, _) in &r.env {
            assert!(hidden_from_codex_shell(name), "{} would reach the shell", name);
        }
        assert!(!r.args.iter().any(|a| a.starts_with("shell_environment_policy.exclude")), "the user's own list is kept");
        let visible = ExtraServer::Stdio {
            name: "db".into(),
            command: "npx".into(),
            args: vec!["pg-mcp".into()],
            env: vec![("DATABASE_URL".into(), Some("postgres://u:p@h/db".into())), ("PG_API_KEY".into(), Some("k".into()))],
        };
        let r = render(AgentKind::Codex, &[visible], &[], AUTOMATIC).unwrap();
        let settings: Vec<&str> = r.args.iter().skip(1).step_by(2).map(String::as_str).collect();
        assert_eq!(
            settings,
            [
                "mcp_servers.db.command=\"/app/automatic\"",
                "mcp_servers.db.args=[\"mcp-env-exec\", \"--env\", \"DATABASE_URL=AUTOMATIC_MCP_TOKEN_0\", \"--\", \"npx\", \"pg-mcp\"]",
                "mcp_servers.db.env_vars=[\"AUTOMATIC_MCP_TOKEN_0\", \"PG_API_KEY\"]",
                "shell_environment_policy.ignore_default_excludes=false",
            ]
        );
        assert_eq!(r.env[0], ("AUTOMATIC_MCP_TOKEN_0".to_string(), "postgres://u:p@h/db".to_string()));
        for (name, _) in &r.env {
            assert!(hidden_from_codex_shell(name), "{} would reach the shell", name);
        }
        // The verb's arguments, as Codex passes them, give the value its real name.
        let verb_args: Vec<String> = ["--env", "DATABASE_URL=AUTOMATIC_MCP_TOKEN_0", "--", "npx", "pg-mcp"].iter().map(|s| s.to_string()).collect();
        let plan = crate::mcp_env_exec::parse(&verb_args).unwrap();
        let codex_env = [("AUTOMATIC_MCP_TOKEN_0".into(), "postgres://u:p@h/db".into()), ("PG_API_KEY".into(), "k".into())];
        let env = crate::mcp_env_exec::child_env(&codex_env, &plan).unwrap();
        assert!(env.contains(&("DATABASE_URL".into(), "postgres://u:p@h/db".into())));
        assert!(!env.iter().any(|(k, _)| k.to_string_lossy().starts_with("AUTOMATIC_MCP_TOKEN_")));
        let inherited = ExtraServer::Stdio { name: "db".into(), command: "c".into(), args: vec![], env: vec![("DATABASE_URL".into(), None)] };
        assert!(render(AgentKind::Codex, &[inherited], &[], AUTOMATIC).is_ok(), "an inherited variable sets no value");
    }

    #[test]
    fn the_reserved_variable_names_are_refused_for_every_agent() {
        for key in ["AUTOMATIC_MCP_TOKEN_0", "automatic_mcp_token_x"] {
            for value in [None, Some("v".to_string())] {
                let server = ExtraServer::Stdio { name: "s".into(), command: "c".into(), args: vec![], env: vec![(key.into(), value)] };
                for kind in AgentKind::ALL {
                    let err = render(kind, std::slice::from_ref(&server), &[], AUTOMATIC).unwrap_err();
                    assert!(err.contains("keeps for its own"), "{:?} {}: {}", kind, key, err);
                }
            }
        }
    }

    #[test]
    fn a_rename_needs_the_running_binary_and_uses_exactly_that_path() {
        let server = ExtraServer::Stdio {
            name: "db".into(),
            command: "npx".into(),
            args: vec![],
            env: vec![("DATABASE_URL".into(), Some("u".into()))],
        };
        assert!(render(AgentKind::Codex, std::slice::from_ref(&server), &[], None).unwrap_err().contains("could not be found"));
        let r = render(AgentKind::Codex, &[server], &[], Some("/Applications/Automatic.app/Contents/MacOS/automatic")).unwrap();
        assert!(r.args.contains(&"mcp_servers.db.command=\"/Applications/Automatic.app/Contents/MacOS/automatic\"".to_string()));
    }

    #[test]
    fn unsafe_shapes_are_refused() {
        let off_box = ExtraServer::Http {
            name: "t".into(),
            url: "http://example.com/mcp".into(),
            sse: false,
            headers: vec![],
            auto_approve: true,
        };
        assert!(render(AgentKind::Claude, &[off_box], &[], AUTOMATIC).is_err(), "only local servers skip approval");
        assert!(render(AgentKind::Claude, &[linear(), linear()], &[], AUTOMATIC).is_err());
        let api_key = ExtraServer::Stdio { name: "x".into(), command: "c".into(), args: vec![], env: vec![("OPENAI_API_KEY".into(), Some("k".into()))] };
        assert!(render(AgentKind::Codex, std::slice::from_ref(&api_key), &["OPENAI_API_KEY"], AUTOMATIC).is_err(), "Codex would bill the API");
        assert!(render(AgentKind::Claude, &[api_key], &["OPENAI_API_KEY"], AUTOMATIC).is_ok(), "Claude renames it");
        let clash = ExtraServer::Stdio { name: "y".into(), command: "c".into(), args: vec![], env: vec![("LINEAR_API_KEY".into(), Some("other".into()))] };
        assert!(render(AgentKind::Codex, &[linear(), clash], &[], AUTOMATIC).is_err());
        let sse = ExtraServer::Http { name: "s".into(), url: "https://e/sse".into(), sse: true, headers: vec![], auto_approve: false };
        assert!(render(AgentKind::Codex, &[sse], &[], AUTOMATIC).is_err());
        assert_eq!(render(AgentKind::Codex, &[], &[], AUTOMATIC).unwrap(), Rendered::default());
    }

    #[test]
    fn library_configs_become_servers() {
        let stdio = from_library_config("linear", &json!({ "command": "npx", "args": ["-y"], "env": { "K": "v", "I": "" } })).unwrap();
        assert_eq!(
            stdio,
            ExtraServer::Stdio { name: "linear".into(), command: "npx".into(), args: vec!["-y".into()], env: vec![("I".into(), None), ("K".into(), Some("v".into()))] }
        );
        let http = from_library_config("d", &json!({ "type": "sse", "url": "https://e", "headers": { "X": "y" } })).unwrap();
        assert!(matches!(http, ExtraServer::Http { sse: true, ref headers, .. } if headers.len() == 1));
        assert!(from_library_config("z", &json!({})).is_err());
    }
}
