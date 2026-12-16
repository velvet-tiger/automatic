//! Build and start an agent CLI process.
//!
//! [`launch_spec`] and [`check_version`] are pure. [`read_version`] and
//! [`spawn_cli`] run processes.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use super::choice::ModelChoice;
use super::mode::PermissionMode;
use super::extra_mcp::{self, ExtraServer};
use super::{claude, codex, AgentKind};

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
    /// Automatic's instructions for the agent. Claude has them in `args`;
    /// Codex gets them over the protocol. Never holds a secret, since
    /// Claude's copy is on its command line.
    pub instructions: String,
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

impl LaunchSpec {
    /// This launch with `servers` added for the agent. See [`extra_mcp`]
    /// for how each CLI gets them. For Claude, `write_config` stores the
    /// config file, which holds secrets, and returns its path.
    pub fn with_extra_servers(
        mut self,
        kind: AgentKind,
        servers: &[ExtraServer],
        write_config: impl FnOnce(&str) -> Result<PathBuf, String>,
    ) -> Result<Self, String> {
        // This very build, never a CLI symlink to another install: an older
        // binary would read `mcp-env-exec` as a GUI launch.
        let automatic = crate::core::running_binary_path().ok().map(|p| p.to_string_lossy().into_owned());
        let rendered = extra_mcp::render(kind, servers, self.removed_env, automatic.as_deref())?;
        if let Some(config) = &rendered.config_file {
            let path = write_config(config)?;
            self.args.push("--mcp-config".into());
            self.args.push(path.to_string_lossy().into_owned());
        }
        self.args.extend(rendered.args);
        self.extra_env.extend(rendered.env.into_iter().map(|(k, v)| (k, EnvValue(v))));
        Ok(self)
    }
}

/// The launch for `kind`, run from `program`, in `project_dir`, with the
/// model and effort in `choice` and the permission `mode`, continuing the
/// CLI's session `resume` when given. `instructions` is Automatic's text
/// for the agent, from [`instructions`]. Refuses a `choice` that
/// [`ModelChoice::check`] refuses.
pub fn launch_spec(
    kind: AgentKind,
    program: PathBuf,
    project_dir: &Path,
    resume: Option<&str>,
    choice: &ModelChoice,
    mode: PermissionMode,
    instructions: String,
) -> Result<LaunchSpec, String> {
    choice.check(kind)?;
    let args = match kind {
        AgentKind::Claude => {
            let mut args = claude::claude_args();
            args.push("--permission-mode".into());
            args.push(mode.claude().into());
            // Sent on resume too: Claude does not keep it with the session.
            args.push("--append-system-prompt".into());
            args.push(instructions.clone());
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
        instructions,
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

/// How long a CLI check, such as `--version` or the sign-in status, may
/// run. Every session start runs both; one that waits on the network or a
/// keychain prompt must not hold the start, or an orchestrator's locks,
/// for good.
pub(crate) const CLI_CHECK_LIMIT: Duration = Duration::from_secs(30);
/// How long to wait for stdout to close after the command exited. A
/// process it left behind can hold the pipe open.
const PIPE_GRACE: Duration = Duration::from_secs(2);
/// The most stdout a check keeps.
const CHECK_OUTPUT_BYTES: u64 = 1024 * 1024;

/// Run `command`, built by [`crate::spawn_safe::safe_command_captured`]
/// (stdout piped, its own session), for at most `limit`, and return its
/// exit status and stdout. Past the limit it is killed with everything it
/// started, and the call fails. Blocks.
pub(crate) fn output_within(mut command: std::process::Command, limit: Duration, what: &str) -> Result<std::process::Output, String> {
    use std::io::Read;
    let mut child = command.spawn().map_err(|e| format!("Could not run {}: {}", what, e))?;
    let stdout = child.stdout.take();
    let (sent, received) = std::sync::mpsc::channel();
    // Read on another thread, so a full pipe cannot stall the command.
    std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(stdout) = stdout {
            let _ = stdout.take(CHECK_OUTPUT_BYTES).read_to_end(&mut out);
        }
        let _ = sent.send(out);
    });
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("Could not wait for {}: {}", what, e))? {
            break status;
        }
        if started.elapsed() >= limit {
            #[cfg(unix)]
            crate::path_env::kill_process_group(&mut child);
            #[cfg(not(unix))]
            {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(format!("{} did not answer within {} seconds", what, limit.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let stdout = received.recv_timeout(PIPE_GRACE).unwrap_or_default();
    Ok(std::process::Output { status, stdout, stderr: Vec::new() })
}

/// Run `program --version` and return what it printed. Blocks, for at most
/// [`CLI_CHECK_LIMIT`].
pub fn read_version(program: &Path) -> Result<String, String> {
    let mut command = crate::spawn_safe::safe_command_captured(program);
    command.arg("--version");
    let output = output_within(command, CLI_CHECK_LIMIT, &format!("'{} --version'", program.display()))?;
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
    crate::path_env::signal_group(pid, libc::SIGTERM);
}

#[cfg(not(unix))]
pub fn terminate_group(_pid: u32) {
    // TODO(agent-sessions): Windows is out of scope for the spike. The
    // child's `kill_on_drop` still ends the CLI itself.
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for the rendered session instructions.
    const TEXT: &str = "Automatic's instructions for this session.";

    #[cfg(unix)]
    #[test]
    fn a_check_past_its_limit_is_killed_and_fails() {
        let started = Instant::now();
        let mut slow = crate::spawn_safe::safe_command_captured("/bin/sh");
        slow.args(["-c", "sleep 30"]);
        let err = output_within(slow, Duration::from_millis(200), "the check").unwrap_err();
        assert_eq!(err, "the check did not answer within 0 seconds");
        assert!(started.elapsed() < Duration::from_secs(10), "it did not wait for the command");

        // Everything it started ends with it, with no external `kill`.
        let marker = tempfile::tempdir().unwrap();
        let file = marker.path().join("left-behind");
        let mut parent = crate::spawn_safe::safe_command_captured("/bin/sh");
        parent.args(["-c", &format!("(sleep 1; touch {}) & sleep 30", file.display())]);
        let _ = output_within(parent, Duration::from_millis(200), "the check");
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!file.exists(), "a child of the check outlived it");

        let mut quick = crate::spawn_safe::safe_command_captured("/bin/sh");
        quick.args(["-c", "echo ready; exit 3"]);
        let output = output_within(quick, Duration::from_secs(10), "the check").unwrap();
        assert_eq!((String::from_utf8_lossy(&output.stdout).as_ref(), output.status.code()), ("ready\n", Some(3)));
    }

    #[test]
    fn claude_spec_routes_permissions_to_the_host_and_strips_api_keys() {
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/work/proj"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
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
            let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), id, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
            let at = spec.args.iter().position(|a| a == "--append-system-prompt").expect("the flag is passed");
            assert_eq!(spec.args[at + 1], TEXT);
            assert_eq!(spec.instructions, TEXT);
        }
    }

    #[test]
    fn codex_keeps_the_instructions_for_the_protocol() {
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
        assert_eq!(spec.instructions, TEXT);
        assert!(!spec.args.iter().any(|a| a == TEXT), "Codex gets them over the protocol");
    }

    #[test]
    fn claude_spec_passes_the_chosen_model_and_effort() {
        let choice = ModelChoice { model: Some("opus".into()), effort: Some("xhigh".into()) };
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &choice, PermissionMode::Ask, TEXT.into()).unwrap();
        assert!(spec.args.join(" ").ends_with("--model opus"));
        assert!(!spec.args.iter().any(|a| a == "--effort"), "the protocol sets the effort");
        assert_eq!(spec.choice, choice);
        let none = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
        assert!(!none.args.iter().any(|a| a == "--model" || a == "--effort"));
        let bad = ModelChoice { model: Some("--dangerously-skip-permissions".into()), effort: None };
        assert!(launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &bad, PermissionMode::Ask, TEXT.into()).is_err());
    }

    #[test]
    fn codex_spec_keeps_the_choice_for_the_protocol() {
        let choice = ModelChoice { model: Some("gpt-x".into()), effort: Some("high".into()) };
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), None, &choice, PermissionMode::Ask, TEXT.into()).unwrap();
        assert_eq!(spec.args, vec!["app-server".to_string()]);
        assert_eq!(spec.choice, choice);
    }

    #[test]
    fn codex_spec_runs_the_app_server() {
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/work/proj"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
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
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), Some(id), &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
        assert_eq!(spec.args[spec.args.len() - 2..], ["--resume".to_string(), id.to_string()]);
        assert!(launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), Some("--dangerously-skip-permissions"), &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).is_err());
    }

    #[test]
    fn codex_resume_keeps_the_same_command_line() {
        let spec = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), Some("thread-1"), &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
        assert_eq!(spec.args, codex::codex_args());
        assert_eq!(spec.resume.as_deref(), Some("thread-1"));
    }

    fn base(kind: AgentKind) -> LaunchSpec {
        launch_spec(kind, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap()
    }

    fn tools() -> ExtraServer {
        ExtraServer::Http {
            name: "automatic_orchestrator".into(),
            url: "http://127.0.0.1:4100/mcp".into(),
            sse: false,
            headers: vec![extra_mcp::SecretHeader { name: "Authorization".into(), prefix: "Bearer ".into(), value: "secret-token".into() }],
            auto_approve: true,
        }
    }

    #[test]
    fn extra_servers_keep_their_secrets_out_of_argv() {
        let written = std::cell::RefCell::new(String::new());
        let claude = base(AgentKind::Claude)
            .with_extra_servers(AgentKind::Claude, &[tools()], |text| {
                *written.borrow_mut() = text.to_string();
                Ok(PathBuf::from("/private/run.json"))
            })
            .unwrap();
        let at = claude.args.iter().position(|a| a == "--mcp-config").unwrap();
        assert_eq!(claude.args[at + 1], "/private/run.json");
        assert!(written.borrow().contains("secret-token"), "the token is in the private file");
        assert!(claude.extra_env.is_empty(), "and not in Claude's environment");
        assert!(!claude.args.join(" ").contains("secret-token"));

        let codex = base(AgentKind::Codex)
            .with_extra_servers(AgentKind::Codex, &[tools()], |_| panic!("Codex gets no config file"))
            .unwrap();
        assert_eq!(codex.args[0], "app-server");
        assert!(!codex.args.join(" ").contains("secret-token"));
        assert_eq!(codex.extra_env, vec![("AUTOMATIC_MCP_TOKEN_0".to_string(), EnvValue("secret-token".into()))]);
        assert!(!format!("{:?}", codex).contains("secret-token"), "Debug hides the token");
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
        let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Plan, TEXT.into()).unwrap();
        let args = spec.args.join(" ");
        assert!(args.contains("--permission-mode plan"), "{}", args);
        assert!(args.contains("--allow-dangerously-skip-permissions"), "{}", args);
        let codex = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Plan, TEXT.into()).unwrap();
        assert_eq!(codex.args, codex::codex_args(), "Codex gets the mode over the protocol");
        assert_eq!(codex.mode, PermissionMode::Plan);
    }
}
