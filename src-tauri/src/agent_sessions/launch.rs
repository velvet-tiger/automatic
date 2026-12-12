//! Build and start an agent CLI process.
//!
//! [`launch_spec`] and [`check_version`] are pure. [`read_version`] and
//! [`spawn_cli`] run processes.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::choice::ModelChoice;
use super::mode::PermissionMode;
use super::{claude, codex, instructions, AgentKind};

/// Variables removed from the CLI's environment.
///
/// - API keys: with one set, Claude Code and Codex bill the API instead of
///   the user's plan, which is the reason this feature runs the CLIs at all.
/// - Provider switches: a base URL or a Bedrock, Vertex or Foundry switch
///   sends the session to another host or billing account.
/// - Claude Code's own markers: set when Automatic itself was started from
///   a Claude Code session, they make the child think it is nested.
pub const REMOVED_ENV: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "ANTHROPIC_BASE_URL",
    "OPENAI_BASE_URL",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SSE_PORT",
];

/// Everything needed to start one agent CLI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub removed_env: &'static [&'static str],
    /// The CLI's own session (Claude) or thread (Codex) to continue.
    pub resume: Option<String>,
    /// The model and effort. Claude has the model in `args` and gets the
    /// effort over the protocol; Codex gets both over the protocol.
    pub choice: ModelChoice,
    /// The permission mode to start in. Claude has it in `args`; Codex gets
    /// it over the protocol.
    pub mode: PermissionMode,
    /// Variables set in the CLI's environment, such as an orchestrator
    /// run's bearer token. Secrets go here, never in `args`.
    pub extra_env: Vec<(String, EnvValue)>,
}

/// A value for the CLI's environment. Its `Debug` hides the value, so a
/// logged spec never shows a token.
#[derive(Clone, PartialEq, Eq)]
pub struct EnvValue(pub String);

impl std::fmt::Debug for EnvValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// A local HTTP MCP server added to one launch, with a bearer token. Only
/// orchestrator runs get one (plan decision D6: workers never do).
#[derive(Clone, PartialEq, Eq)]
pub struct ExtraMcpServer {
    /// The server name the agent sees. Letters, digits and `_` only.
    pub name: &'static str,
    /// `http://127.0.0.1:<port>/<path>`.
    pub url: String,
    /// The environment variable the token is passed in.
    pub token_env: &'static str,
    pub token: String,
}

impl std::fmt::Debug for ExtraMcpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtraMcpServer")
            .field("name", &self.name)
            .field("url", &self.url)
            .field("token_env", &self.token_env)
            .field("token", &"<redacted>")
            .finish()
    }
}

impl LaunchSpec {
    /// This launch with `server` added for the agent, its tools allowed
    /// without asking, and its token in the environment.
    ///
    /// - Claude Code: `--mcp-config` with an `Authorization` header that
    ///   names the variable. Claude expands `${VAR}` in headers (checked
    ///   with 2.1.332), so the token never reaches argv.
    /// - Codex: `-c mcp_servers.<name>.url`, `bearer_token_env_var` and
    ///   `default_tools_approval_mode="approve"` (checked with 0.172.0).
    ///
    /// Refuses a URL that is not on 127.0.0.1, or holds characters that
    /// would need quoting, and a name or variable that is not plain.
    pub fn with_extra_mcp_server(mut self, kind: AgentKind, server: ExtraMcpServer) -> Result<Self, String> {
        let plain = |v: &str| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !plain(server.name) || !plain(server.token_env) {
            return Err("The MCP server name and token variable must be letters, digits and _".into());
        }
        let url_safe = server.url.chars().all(|c| c.is_ascii_alphanumeric() || ":/._-".contains(c));
        if !server.url.starts_with("http://127.0.0.1:") || !url_safe {
            return Err(format!("'{}' is not a local MCP endpoint", server.url));
        }
        match kind {
            AgentKind::Claude => {
                let config = serde_json::json!({
                    "mcpServers": {
                        server.name: {
                            "type": "http",
                            "url": server.url,
                            "headers": { "Authorization": format!("Bearer ${{{}}}", server.token_env) },
                        }
                    }
                });
                self.args.push("--mcp-config".into());
                self.args.push(config.to_string());
                // A server-wide rule: every tool of this server runs without
                // a permission prompt.
                self.args.push("--allowedTools".into());
                self.args.push(format!("mcp__{}", server.name));
            }
            AgentKind::Codex => {
                let key = format!("mcp_servers.{}", server.name);
                for setting in [
                    format!("{}.url=\"{}\"", key, server.url),
                    format!("{}.bearer_token_env_var=\"{}\"", key, server.token_env),
                    format!("{}.default_tools_approval_mode=\"approve\"", key),
                ] {
                    self.args.push("-c".into());
                    self.args.push(setting);
                }
            }
        }
        self.extra_env.push((server.token_env.to_string(), EnvValue(server.token)));
        Ok(self)
    }
}

/// The launch for `kind`, run from `program`, in `project_dir`, with the
/// model and effort in `choice` and the permission `mode`, continuing the
/// CLI's session `resume` when given. Refuses a `choice` that
/// [`ModelChoice::check`] refuses.
pub fn launch_spec(
    kind: AgentKind,
    program: PathBuf,
    project_dir: &Path,
    resume: Option<&str>,
    choice: &ModelChoice,
    mode: PermissionMode,
) -> Result<LaunchSpec, String> {
    choice.check(kind)?;
    let args = match kind {
        AgentKind::Claude => {
            let mut args = claude::claude_args();
            args.push("--permission-mode".into());
            args.push(mode.claude().into());
            // Sent on resume too: Claude does not keep it with the session.
            args.push("--append-system-prompt".into());
            args.push(instructions::QUESTION_INSTRUCTIONS.into());
            if let Some(model) = &choice.model {
                args.push("--model".into());
                args.push(model.clone());
            }
            // No `--effort`: a later change could not undo it, so
            // "Default effort" would mean the launch value. The protocol
            // sets the effort right after `initialize` instead.
            if let Some(id) = resume {
                // Claude session ids are UUIDs. Checking keeps a damaged
                // record from passing an option in its place.
                uuid::Uuid::parse_str(id).map_err(|_| format!("'{}' is not a Claude Code session id", id))?;
                args.push("--resume".into());
                args.push(id.to_string());
            }
            args
        }
        // Codex resumes over the protocol, with `thread/resume`.
        AgentKind::Codex => codex::codex_args(),
    };
    Ok(LaunchSpec {
        program,
        args,
        cwd: project_dir.to_path_buf(),
        removed_env: REMOVED_ENV,
        resume: resume.map(str::to_string),
        choice: choice.clone(),
        mode,
        extra_env: Vec::new(),
    })
}

/// The first `major.minor.patch` in `text`, such as `--version` output.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find_map(|token| {
            let mut parts = token.split('.');
            let major = parts.next()?.parse().ok()?;
            let minor = parts.next()?.parse().ok()?;
            let patch = parts.next()?.parse().ok()?;
            Some((major, minor, patch))
        })
}

/// Refuse a CLI older than the version the protocol was tested against.
pub fn check_version(kind: AgentKind, version_output: &str) -> Result<(u32, u32, u32), String> {
    let version = parse_version(version_output).ok_or_else(|| {
        format!(
            "Could not read the {} version from '{}'",
            kind.label(),
            version_output.trim()
        )
    })?;
    let minimum = kind.minimum_version();
    if version < minimum {
        return Err(format!(
            "{} {}.{}.{} is too old. Update it to {}.{}.{} or later.",
            kind.label(),
            version.0,
            version.1,
            version.2,
            minimum.0,
            minimum.1,
            minimum.2
        ));
    }
    Ok(version)
}

/// Run `program --version` and return what it printed. Blocks.
pub fn read_version(program: &Path) -> Result<String, String> {
    let output = crate::spawn_safe::safe_command_captured(program)
        .arg("--version")
        .output()
        .map_err(|e| format!("Could not run '{}': {}", program.display(), e))?;
    if !output.status.success() {
        return Err(format!("'{} --version' failed", program.display()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Start the CLI with piped stdio.
///
/// It runs in a session of its own (`setsid`), so it cannot reach the
/// terminal Automatic was started from, and its pid is the id of a process
/// group that [`terminate_group`] can end with every child it started, such
/// as MCP servers. `kill_on_drop` covers the case where the session task is
/// dropped without a clean stop.
pub fn spawn_cli(spec: &LaunchSpec) -> Result<tokio::process::Child, String> {
    let mut command = crate::spawn_safe::safe_command_captured(&spec.program);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in spec.removed_env {
        command.env_remove(name);
    }
    for (name, value) in &spec.extra_env {
        command.env(name, &value.0);
    }
    let mut command = tokio::process::Command::from(command);
    command.kill_on_drop(true);
    command
        .spawn()
        .map_err(|e| format!("Could not start '{}': {}", spec.program.display(), e))
}

/// Ask the process group led by `pid` to end.
#[cfg(unix)]
pub fn terminate_group(pid: u32) {
    // Negative pid: the whole group. A failure means it already ended.
    let _ = std::process::Command::new("kill")
        .args(["-TERM", &format!("-{}", pid)])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(unix))]
pub fn terminate_group(_pid: u32) {
    // TODO(agent-sessions): Windows is out of scope for the spike. The
    // child's `kill_on_drop` still ends the CLI itself.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_spec_routes_permissions_to_the_host_and_strips_api_keys() {
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/work/proj"), None, &ModelChoice::default(), PermissionMode::Ask).unwrap();
        assert_eq!(spec.cwd, PathBuf::from("/work/proj"));
        let args = spec.args.join(" ");
        assert!(args.contains("--input-format stream-json"));
        assert!(args.contains("--permission-prompt-tool stdio"));
        assert!(args.contains("--setting-sources user,project,local"));
        for key in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "CODEX_API_KEY", "CLAUDECODE"] {
            assert!(spec.removed_env.contains(&key), "{} is removed", key);
        }
    }

    #[test]
    fn claude_spec_asks_for_question_buttons_on_start_and_resume() {
        let resume = "0b6e4b9e-2f4c-4a8e-9a57-3f1f2d1c7b10";
        for id in [None, Some(resume)] {
            let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), id, &ModelChoice::default(), PermissionMode::Ask).unwrap();
            let at = spec.args.iter().position(|a| a == "--append-system-prompt").expect("the flag is passed");
            assert_eq!(spec.args[at + 1], instructions::QUESTION_INSTRUCTIONS);
        }
    }

    #[test]
    fn claude_spec_passes_the_chosen_model_and_effort() {
        let choice = ModelChoice { model: Some("opus".into()), effort: Some("xhigh".into()) };
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &choice, PermissionMode::Ask).unwrap();
        assert!(spec.args.join(" ").ends_with("--model opus"));
        assert!(!spec.args.iter().any(|a| a == "--effort"), "the protocol sets the effort");
        assert_eq!(spec.choice, choice);
        let none = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask).unwrap();
        assert!(!none.args.iter().any(|a| a == "--model" || a == "--effort"));
        let bad = ModelChoice { model: Some("--dangerously-skip-permissions".into()), effort: None };
        assert!(launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &bad, PermissionMode::Ask).is_err());
    }

    #[test]
    fn codex_spec_keeps_the_choice_for_the_protocol() {
        let choice = ModelChoice { model: Some("gpt-x".into()), effort: Some("high".into()) };
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), None, &choice, PermissionMode::Ask).unwrap();
        assert_eq!(spec.args, vec!["app-server".to_string()]);
        assert_eq!(spec.choice, choice);
    }

    #[test]
    fn codex_spec_runs_the_app_server() {
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/work/proj"), None, &ModelChoice::default(), PermissionMode::Ask).unwrap();
        assert_eq!(spec.args.first().map(String::as_str), Some("app-server"));
    }

    #[test]
    fn parses_versions_from_cli_output() {
        assert_eq!(parse_version("2.1.332 (Claude Code)\n"), Some((2, 1, 332)));
        assert_eq!(parse_version("codex-cli 0.172.0"), Some((0, 172, 0)));
        assert_eq!(parse_version("no version here"), None);
    }

    #[test]
    fn refuses_old_versions_and_accepts_newer_ones() {
        assert!(check_version(AgentKind::Claude, "2.1.200 (Claude Code)").is_err());
        assert!(check_version(AgentKind::Claude, "2.1.332 (Claude Code)").is_ok());
        assert!(check_version(AgentKind::Claude, "3.0.0 (Claude Code)").is_ok());
        assert!(check_version(AgentKind::Codex, "codex-cli 0.171.9").is_err());
        assert!(check_version(AgentKind::Codex, "garbage").is_err());
    }

    #[test]
    fn claude_resumes_only_a_real_session_id() {
        let id = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), Some(id), &ModelChoice::default(), PermissionMode::Ask).unwrap();
        assert_eq!(spec.args[spec.args.len() - 2..], ["--resume".to_string(), id.to_string()]);
        assert!(launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), Some("--dangerously-skip-permissions"), &ModelChoice::default(), PermissionMode::Ask).is_err());
    }

    #[test]
    fn codex_resume_keeps_the_same_command_line() {
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), Some("thread-1"), &ModelChoice::default(), PermissionMode::Ask).unwrap();
        assert_eq!(spec.args, codex::codex_args());
        assert_eq!(spec.resume.as_deref(), Some("thread-1"));
    }

    fn local_server() -> ExtraMcpServer {
        ExtraMcpServer {
            name: "automatic_orchestrator",
            url: "http://127.0.0.1:4100/mcp".into(),
            token_env: "AUTOMATIC_ORCHESTRATOR_TOKEN",
            token: "secret-token".into(),
        }
    }

    fn base(kind: AgentKind) -> LaunchSpec {
        launch_spec(kind, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask).unwrap()
    }

    #[test]
    fn claude_gets_the_extra_server_with_the_token_in_its_environment_only() {
        let spec = base(AgentKind::Claude).with_extra_mcp_server(AgentKind::Claude, local_server()).unwrap();
        let at = spec.args.iter().position(|a| a == "--mcp-config").expect("the config is passed");
        let config: serde_json::Value = serde_json::from_str(&spec.args[at + 1]).unwrap();
        let server = &config["mcpServers"]["automatic_orchestrator"];
        assert_eq!(server["type"], "http");
        assert_eq!(server["url"], "http://127.0.0.1:4100/mcp");
        assert_eq!(server["headers"]["Authorization"], "Bearer ${AUTOMATIC_ORCHESTRATOR_TOKEN}");
        let allowed = spec.args.iter().position(|a| a == "--allowedTools").expect("the tools are allowed");
        assert_eq!(spec.args[allowed + 1], "mcp__automatic_orchestrator");
        assert!(!spec.args.join(" ").contains("secret-token"), "the token is not in argv");
        assert_eq!(spec.extra_env, vec![("AUTOMATIC_ORCHESTRATOR_TOKEN".to_string(), EnvValue("secret-token".into()))]);
        assert!(!format!("{:?}", spec).contains("secret-token"), "Debug hides the token");
    }

    #[test]
    fn codex_gets_the_extra_server_as_config_overrides() {
        let spec = base(AgentKind::Codex).with_extra_mcp_server(AgentKind::Codex, local_server()).unwrap();
        assert_eq!(
            spec.args,
            vec![
                "app-server".to_string(),
                "-c".into(),
                "mcp_servers.automatic_orchestrator.url=\"http://127.0.0.1:4100/mcp\"".into(),
                "-c".into(),
                "mcp_servers.automatic_orchestrator.bearer_token_env_var=\"AUTOMATIC_ORCHESTRATOR_TOKEN\"".into(),
                "-c".into(),
                "mcp_servers.automatic_orchestrator.default_tools_approval_mode=\"approve\"".into(),
            ]
        );
        assert_eq!(spec.extra_env.len(), 1);
    }

    #[test]
    fn only_a_plain_local_endpoint_is_accepted() {
        for url in ["http://example.com:4100/mcp", "http://127.0.0.1:4100/mcp\"x", "https://127.0.0.1:1/mcp"] {
            let server = ExtraMcpServer { url: url.into(), ..local_server() };
            assert!(base(AgentKind::Codex).with_extra_mcp_server(AgentKind::Codex, server).is_err(), "{}", url);
        }
        let server = ExtraMcpServer { name: "bad name", ..local_server() };
        assert!(base(AgentKind::Claude).with_extra_mcp_server(AgentKind::Claude, server).is_err());
    }

    #[test]
    fn a_plain_launch_has_no_extra_server() {
        for kind in AgentKind::ALL {
            let spec = base(kind);
            assert!(spec.extra_env.is_empty());
            assert!(!spec.args.iter().any(|a| a == "--mcp-config" || a.contains("mcp_servers")));
        }
    }

    #[test]
    fn claude_starts_in_the_chosen_mode() {
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Plan).unwrap();
        let args = spec.args.join(" ");
        assert!(args.contains("--permission-mode plan"), "{}", args);
        assert!(args.contains("--allow-dangerously-skip-permissions"), "{}", args);
        let codex = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Plan).unwrap();
        assert_eq!(codex.args, codex::codex_args(), "Codex gets the mode over the protocol");
        assert_eq!(codex.mode, PermissionMode::Plan);
    }
}
