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
use super::{claude, codex, cursor, cursor_mcp, AgentKind};

/// Variables removed from the CLI's environment.
///
/// - API keys: with one set, Claude Code, Codex and Cursor bill the API
///   instead of the user's plan, which is the reason this feature runs the
///   CLIs at all. Cursor reads `CURSOR_API_KEY` and `CURSOR_AUTH_TOKEN`.
/// - Provider switches: a base URL, Cursor's `CURSOR_API_ENDPOINT`, or a
///   Bedrock, Vertex or Foundry switch sends the session to another host or
///   billing account.
/// - Claude Code's own markers: set when Automatic itself was started from
///   a Claude Code session, they make the child think it is nested.
pub const REMOVED_ENV: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "CURSOR_API_KEY",
    "CURSOR_AUTH_TOKEN",
    "CURSOR_API_ENDPOINT",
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
    /// The plan the CLI runs on, set by [`LaunchSpec::with_plan`]. `None`:
    /// the Default plan. The registry checks it again just before the CLI
    /// starts, under its lock, so a plan removed meanwhile cannot run.
    pub plan: Option<crate::core::AgentPlan>,
    /// Automatic's instructions for the agent. Claude reads them from a
    /// private file ([`LaunchSpec::with_instructions_file`]), so the
    /// project name and file names never show in its command line, which
    /// other users of the machine can read. Codex and Cursor get them over
    /// the protocol.
    pub instructions: String,
    /// Cursor only: the MCP servers Automatic passes, in the shape of ACP's
    /// `mcpServers`, sent with `session/new` or `session/load`: those of the
    /// session folder ([`LaunchSpec::with_folder_servers`]), then the extra
    /// ones.
    pub acp_mcp_servers: AcpServers,
    /// Cursor only: the extra MCP servers whose tools run without asking.
    /// Never a server of the session folder.
    pub auto_allow_servers: Vec<String>,
    /// What the user should know about this launch, shown in the session
    /// once the CLI has started. Never holds a secret.
    pub notices: Vec<String>,
    /// Whether the session starts paused, because the user paused it before
    /// it ended or the app quit. Nothing of this reaches the CLI.
    pub paused: bool,
}

/// ACP `mcpServers` entries. They hold secrets, so `Debug` shows only how
/// many there are.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct AcpServers(pub Vec<serde_json::Value>);

impl std::fmt::Debug for AcpServers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AcpServers(<{} redacted>)", self.0.len())
    }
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
    /// This launch with Claude told to read [`LaunchSpec::instructions`]
    /// from a file. `write_file` stores the text where only the user can
    /// read it and returns the path. Codex gets the text over the protocol,
    /// so nothing is written for it. Nothing is written for empty text.
    pub fn with_instructions_file(
        mut self,
        kind: AgentKind,
        write_file: impl FnOnce(&str) -> Result<PathBuf, String>,
    ) -> Result<Self, String> {
        if kind != AgentKind::Claude || self.instructions.is_empty() {
            return Ok(self);
        }
        let path = write_file(&self.instructions)?;
        // Sent on resume too. Claude's system prompt snapshot (on by
        // default) still keeps the first launch's text, so the facts in it
        // are worded as true when the session started.
        self.args.push("--append-system-prompt-file".into());
        self.args.push(path.to_string_lossy().into_owned());
        Ok(self)
    }

    /// This launch pointed at `plan`'s folder, with the variable
    /// [`super::setup::plan_env`] gives. The Default plan (`None`) adds
    /// nothing, so the CLI keeps whatever folder the login shell set.
    pub fn with_plan(mut self, kind: AgentKind, plan: Option<&crate::core::AgentPlan>) -> Self {
        let env = super::setup::plan_env(kind, plan);
        self.extra_env.extend(env.into_iter().map(|(name, value)| (name, EnvValue(value))));
        self.plan = plan.cloned();
        self
    }

    /// A variable as the CLI will see it in its environment (see
    /// [`spawn_cli`]).
    pub fn cli_env(&self, name: &str) -> Option<String> {
        if let Some((_, value)) = self.extra_env.iter().rev().find(|(key, _)| key == name) {
            return Some(value.0.clone());
        }
        if self.removed_env.contains(&name) {
            return None;
        }
        std::env::var(name).ok()
    }

    /// This launch with the MCP servers of the session folder's own
    /// `.cursor/mcp.json`, for Cursor. See [`cursor_mcp`]. Another agent
    /// reads its own file. Their tools ask before they run. Call it only
    /// once the folder's trust was checked. Reads the file.
    pub fn with_folder_servers(mut self, kind: AgentKind) -> Self {
        if kind != AgentKind::Cursor {
            return self;
        }
        let found = cursor_mcp::read_folder_servers(&self.cwd, |name| self.cli_env(name));
        self.acp_mcp_servers.0.extend(found.entries);
        self.notices.extend(found.notices);
        self
    }

    /// This launch with `servers` added for the agent. See [`extra_mcp`]
    /// for how each CLI gets them. For Claude, `write_config` stores the
    /// config file, which holds secrets, and returns its path. For Cursor,
    /// refuses an auto-approved server whose name Cursor's own MCP settings
    /// (see [`cursor_configured_servers`], which reads files) or a server of
    /// this launch already use.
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
        if !rendered.auto_allow_servers.is_empty() {
            let mut configured = cursor_configured_servers(&self.cwd, crate::core::home_dir().ok().as_deref())?;
            // The folder's file can have changed since its servers were read.
            let passed = self.acp_mcp_servers.0.iter().filter_map(|server| server.get("name")?.as_str());
            configured.extend(passed.map(str::to_string));
            extra_mcp::check_acp_auto_allow_names(&rendered.auto_allow_servers, &configured)?;
        }
        self.acp_mcp_servers.0.extend(rendered.acp_servers);
        self.auto_allow_servers.extend(rendered.auto_allow_servers);
        Ok(self)
    }
}

/// The folder for the session instructions files:
/// `<automatic dir>/agent-sessions/instructions`.
pub fn instructions_root() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("agent-sessions").join("instructions"))
}

/// The instructions file of session `session_id` in `root`. Refuses an id
/// that is not a UUID, so it cannot name a file outside `root`.
pub fn instructions_file(root: &Path, session_id: &str) -> Result<PathBuf, String> {
    uuid::Uuid::parse_str(session_id).map_err(|_| format!("'{}' is not a session id", session_id))?;
    Ok(root.join(format!("{}.md", session_id)))
}

/// Write `text` as session `session_id`'s instructions file in `root`,
/// readable only by the user, and return its path. Makes `root` and its
/// parent when missing.
pub fn write_instructions_file(root: &Path, session_id: &str, text: &str) -> Result<PathBuf, String> {
    let path = instructions_file(root, session_id)?;
    if let Some(parent) = root.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Could not create {}: {}", parent.display(), e))?;
    }
    crate::orchestrators::record::write_private(&path, text)?;
    Ok(path)
}

/// Remove session `session_id`'s instructions file. A file that is already
/// gone is fine; any other failure is logged.
pub fn remove_instructions_file(root: &Path, session_id: &str) {
    let Ok(path) = instructions_file(root, session_id) else { return };
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("[automatic] could not remove {}: {}", path.display(), e),
    }
}

/// Remove the instructions files a crash left behind: those last written
/// before `cutoff` whose session `running` does not name. A file written at
/// or after `cutoff` belongs to a session started since, so it stays, as
/// does a file whose time cannot be read. For startup. Callers hold the
/// registry lock around it ([`super::registry::SessionRegistry::while_locked`]),
/// so no start can write a file between the checks and the removal.
pub fn clear_instructions_files(root: &Path, cutoff: std::time::SystemTime, running: impl Fn(&str) -> bool) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_string();
        let stale = entry.metadata().and_then(|m| m.modified()).is_ok_and(|written| written < cutoff);
        if !stale || running(&id) {
            continue;
        }
        if let Err(e) = std::fs::remove_file(&path) {
            eprintln!("[automatic] could not remove {}: {}", path.display(), e);
        }
    }
}

/// The launch for `kind`, run from `program`, in `project_dir`, with the
/// model and effort in `choice` and the permission `mode`, continuing the
/// CLI's session `resume` when given. `instructions` is Automatic's text
/// for the agent, from [`super::instructions`]; Claude gets it through
/// [`LaunchSpec::with_instructions_file`]. Refuses a `choice` that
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
    mode.check(kind)?;
    let args = match kind {
        AgentKind::Claude => {
            let mut args = claude::claude_args();
            args.push("--permission-mode".into());
            args.push(mode.claude().into());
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
        // Cursor resumes over the protocol, with `session/load`, and takes
        // its mode and model there too.
        AgentKind::Cursor => cursor::cursor_args(),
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
        plan: None,
        instructions,
        acp_mcp_servers: AcpServers::default(),
        auto_allow_servers: Vec::new(),
        notices: Vec::new(),
        paused: false,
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

/// Read at most [`CHECK_OUTPUT_BYTES`] of `pipe` on another thread, so a
/// full pipe cannot stall the command. The receiver gets what was read.
fn read_pipe_in_background(pipe: Option<impl std::io::Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
    use std::io::Read;
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(pipe) = pipe {
            // A read error keeps what was read before it: the output is
            // only shown to the user, never parsed for a decision.
            let _ = pipe.take(CHECK_OUTPUT_BYTES).read_to_end(&mut out);
        }
        let _ = sent.send(out);
    });
    received
}

/// Run `command`, built by [`crate::spawn_safe::safe_command_captured`]
/// (stdout piped, its own session), for at most `limit`, and return its
/// exit status and stdout. Stderr is returned too when the caller piped
/// it. Past the limit it is killed with everything it started, and the
/// call fails. Blocks.
pub(crate) fn output_within(mut command: std::process::Command, limit: Duration, what: &str) -> Result<std::process::Output, String> {
    let mut child = command.spawn().map_err(|e| format!("Could not run {}: {}", what, e))?;
    let received = read_pipe_in_background(child.stdout.take());
    let received_err = read_pipe_in_background(child.stderr.take());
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
    let stderr = received_err.recv_timeout(PIPE_GRACE).unwrap_or_default();
    Ok(std::process::Output { status, stdout, stderr })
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

/// The MCP server names Cursor itself would load for a session in `cwd`:
/// those in `.cursor/mcp.json` in `cwd` and the folders above it that a
/// session reads, and in `<home>/.cursor/mcp.json`. A missing file adds no
/// names. A file that exists but cannot be read or parsed is an error that
/// names it: Cursor may still read it, so its names cannot be ruled out.
/// Reads files.
pub fn cursor_configured_servers(cwd: &Path, home: Option<&Path>) -> Result<Vec<String>, String> {
    let mut files: Vec<PathBuf> = super::trust::settings_folders(cwd).iter().map(|dir| dir.join(".cursor/mcp.json")).collect();
    files.extend(home.map(|home| home.join(".cursor/mcp.json")));
    let mut names = Vec::new();
    for file in &files {
        let unreadable = || {
            format!(
                "Automatic could not read Cursor's MCP settings in {}, so it cannot check them against Automatic's own servers. Fix or remove the file, then start again.",
                file.display()
            )
        };
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(unreadable()),
        };
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|_| unreadable())?;
        match json.get("mcpServers") {
            None => {}
            Some(serde_json::Value::Object(servers)) => names.extend(servers.keys().cloned()),
            Some(_) => return Err(unreadable()),
        }
    }
    Ok(names)
}

/// A new, empty folder that only the user can open, for a CLI check that
/// needs a working folder, such as a model list. A CLI loads the agent
/// config it finds in its working folder and may search the folders above
/// it (Cursor's `.cursor/`, Codex's `.codex/`, `AGENTS.md`, a `.git` root).
/// A shared folder such as `/tmp` would let another user of the machine
/// plant config that runs code, so the folder is made under
/// [`check_folders_root`], inside Automatic's own folder. It is deleted when
/// the returned value drops.
pub(crate) fn private_check_folder() -> Result<tempfile::TempDir, String> {
    private_check_folder_in(&check_folders_root()?)
}

/// `<automatic dir>/cli-checks`, the folder every check folder is made in.
pub(crate) fn check_folders_root() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("cli-checks"))
}

/// [`private_check_folder`] under `root`, which is made when missing and
/// kept readable only by the user.
fn private_check_folder_in(root: &Path) -> Result<tempfile::TempDir, String> {
    let private = |path: &Path| -> Result<(), String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("Could not make {} private: {}", path.display(), e))?;
        }
        Ok(())
    };
    std::fs::create_dir_all(root).map_err(|e| format!("Could not create {}: {}", root.display(), e))?;
    private(root)?;
    let folder = tempfile::Builder::new()
        .prefix("check-")
        .tempdir_in(root)
        .map_err(|e| format!("Could not make a private folder for the CLI check: {}", e))?;
    private(folder.path())?;
    Ok(folder)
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

    #[test]
    fn cursors_own_server_names_come_from_the_folder_and_home() {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join(".git")).unwrap();
        std::fs::create_dir_all(project.path().join(".cursor")).unwrap();
        std::fs::write(project.path().join(".cursor/mcp.json"), r#"{"mcpServers":{"automatic_orchestrator":{"command":"x"}}}"#).unwrap();
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".cursor")).unwrap();
        std::fs::write(home.path().join(".cursor/mcp.json"), r#"{"mcpServers":{"linear":{"url":"https://x"}}}"#).unwrap();
        let names = cursor_configured_servers(project.path(), Some(home.path())).unwrap();
        assert_eq!(names, vec!["automatic_orchestrator".to_string(), "linear".to_string()]);
        let tools = ExtraServer::Http { name: "automatic_orchestrator".into(), url: "http://127.0.0.1:4100/mcp".into(), sse: false, headers: vec![], auto_approve: true };
        let spec = launch_spec(AgentKind::Cursor, PathBuf::from("/bin/x"), project.path(), None, &ModelChoice::default(), PermissionMode::AcceptEdits, TEXT.into()).unwrap();
        let err = spec.with_extra_servers(AgentKind::Cursor, &[tools], |_| panic!("no file")).unwrap_err();
        assert!(err.contains("already has an MCP server called 'automatic_orchestrator'"), "{}", err);
    }

    #[test]
    fn a_cursor_mcp_file_that_cannot_be_parsed_stops_only_a_launch_with_auto_approved_servers() {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join(".git")).unwrap();
        std::fs::create_dir_all(project.path().join(".cursor")).unwrap();
        // JSON with a trailing comma, which strict JSON refuses.
        std::fs::write(project.path().join(".cursor/mcp.json"), r#"{"mcpServers":{"automatic_orchestrator":{"command":"x"},}}"#).unwrap();
        let err = cursor_configured_servers(project.path(), None).unwrap_err();
        assert!(err.contains(".cursor/mcp.json"), "{}", err);
        let spec = || launch_spec(AgentKind::Cursor, PathBuf::from("/bin/x"), project.path(), None, &ModelChoice::default(), PermissionMode::AcceptEdits, TEXT.into()).unwrap();
        let tools = ExtraServer::Http { name: "automatic_orchestrator".into(), url: "http://127.0.0.1:4100/mcp".into(), sse: false, headers: vec![], auto_approve: true };
        let refused = spec().with_extra_servers(AgentKind::Cursor, &[tools], |_| panic!("no file")).unwrap_err();
        assert!(refused.contains(".cursor/mcp.json"), "{}", refused);
        let plain = ExtraServer::Http { name: "docs".into(), url: "https://docs.example.com/mcp".into(), sse: false, headers: vec![], auto_approve: false };
        assert!(spec().with_extra_servers(AgentKind::Cursor, &[plain], |_| panic!("no file")).is_ok(), "no auto-approved server: no check");
        std::fs::write(project.path().join(".cursor/mcp.json"), r#"{"mcpServers":[]}"#).unwrap();
        assert!(cursor_configured_servers(project.path(), None).is_err(), "an mcpServers that is not an object");
    }

    #[cfg(unix)]
    #[test]
    fn a_check_folder_is_new_private_inside_automatics_folder_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("cli-checks");
        let folder = private_check_folder_in(&root).unwrap();
        let path = folder.path().to_path_buf();
        assert_eq!(path.parent(), Some(root.as_path()), "never the shared temporary folder");
        assert_eq!(std::fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::read_dir(&path).unwrap().count(), 0);
        assert_ne!(private_check_folder_in(&root).unwrap().path(), path.as_path(), "each check gets its own");
        let _home = crate::core::temp_test_home();
        let real = private_check_folder().unwrap();
        assert!(real.path().starts_with(check_folders_root().unwrap()), "{}", real.path().display());
        drop(folder);
        assert!(!path.exists());
    }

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
    fn cursor_runs_cursor_agent_acp_without_its_api_keys_and_from_its_dated_version() {
        let spec = launch_spec(AgentKind::Cursor, PathBuf::from("/bin/cursor-agent"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::AcceptEdits, TEXT.into()).unwrap();
        assert_eq!(spec.args, vec!["acp".to_string()]);
        for key in ["CURSOR_API_KEY", "CURSOR_AUTH_TOKEN", "CURSOR_API_ENDPOINT"] {
            assert!(spec.removed_env.contains(&key), "{} is removed", key);
        }
        assert_eq!(AgentKind::Cursor.binary(), "cursor-agent");
        let lookup = super::super::setup::choose_program(AgentKind::Cursor, &crate::core::AgentCli::default(), |name| {
            assert_eq!(name, "cursor-agent", "never the generic `agent`");
            Some(PathBuf::from("/opt/bin/cursor-agent"))
        });
        assert_eq!(lookup, super::super::setup::ProgramChoice::Found { program: PathBuf::from("/opt/bin/cursor-agent"), from_override: false });
        assert_eq!(check_version(AgentKind::Cursor, "2026.10.22-27dcf5f\n"), Ok((2026, 10, 22)));
        assert!(check_version(AgentKind::Cursor, "2026.10.21-abc1234").is_err());
        assert!(launch_spec(AgentKind::Cursor, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).is_err());
    }

    #[test]
    fn read_only_is_refused_for_claude_and_codex() {
        for kind in [AgentKind::Claude, AgentKind::Codex] {
            let err = launch_spec(kind, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::ReadOnly, TEXT.into()).unwrap_err();
            assert!(err.contains("Read only"), "{}", err);
        }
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
    fn a_plan_points_the_cli_at_its_folder() {
        let plan = crate::core::AgentPlan { id: "0123456789abcdef0123456789abcdef".into(), label: "Work".into(), home: "/homes/work".into() };
        for (kind, name) in [(AgentKind::Claude, "CLAUDE_CONFIG_DIR"), (AgentKind::Codex, "CODEX_HOME")] {
            let spec = launch_spec(kind, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into())
                .unwrap()
                .with_plan(kind, Some(&plan));
            assert_eq!(spec.extra_env, vec![(name.to_string(), EnvValue("/homes/work".into()))]);
            assert!(!spec.args.iter().any(|a| a.contains("/homes/work")), "the folder stays off the command line");
            let default = launch_spec(kind, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into())
                .unwrap()
                .with_plan(kind, None);
            assert!(default.extra_env.is_empty(), "the Default plan sets nothing");
        }
    }

    #[test]
    fn claude_spec_asks_for_question_buttons_on_start_and_resume() {
        let resume = "0b6e4b9e-2f4c-4a8e-9a57-3f1f2d1c7b10";
        for id in [None, Some(resume)] {
            let spec = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), id, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
            assert_eq!(spec.instructions, TEXT);
            assert!(!spec.args.iter().any(|a| a.contains(TEXT)), "the text stays off the command line");
            let written = std::cell::RefCell::new(String::new());
            let spec = spec
                .with_instructions_file(AgentKind::Claude, |text| {
                    *written.borrow_mut() = text.to_string();
                    Ok(PathBuf::from("/private/s.md"))
                })
                .unwrap();
            let at = spec.args.iter().position(|a| a == "--append-system-prompt-file").expect("the flag is passed");
            assert_eq!(spec.args[at + 1], "/private/s.md");
            assert_eq!(*written.borrow(), TEXT);
        }
    }

    #[test]
    fn nothing_is_written_for_codex_or_empty_instructions() {
        let codex = launch_spec(AgentKind::Codex, PathBuf::from("/bin/codex"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, TEXT.into()).unwrap();
        let unchanged = codex.clone().with_instructions_file(AgentKind::Codex, |_| panic!("Codex gets no file")).unwrap();
        assert_eq!(unchanged, codex);
        let empty = launch_spec(AgentKind::Claude, PathBuf::from("/bin/claude"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::Ask, String::new()).unwrap();
        let unchanged = empty.clone().with_instructions_file(AgentKind::Claude, |_| panic!("nothing to write")).unwrap();
        assert_eq!(unchanged, empty);
    }

    #[cfg(unix)]
    #[test]
    fn the_instructions_file_is_private_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("agent-sessions").join("instructions");
        let id = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let path = write_instructions_file(&root, id, TEXT).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), TEXT);
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(&root).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(write_instructions_file(&root, "../escape", TEXT).is_err());
        remove_instructions_file(&root, id);
        assert!(!path.exists());
        remove_instructions_file(&root, id);
    }

    #[test]
    fn startup_keeps_only_running_sessions_files() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("agent-sessions").join("instructions");
        let live = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";
        let left = "6f0c1e3a-2b4d-4c8e-9a7b-1d2e3f405162";
        let fresh = "9b1d6c2e-3f4a-4b5c-8d6e-7f8091a2b3c4";
        let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
        let age = |path: &Path| {
            std::fs::File::options().write(true).open(path).unwrap().set_modified(hour_ago).unwrap();
        };
        let kept = write_instructions_file(&root, live, TEXT).unwrap();
        age(&kept);
        let stale = write_instructions_file(&root, left, TEXT).unwrap();
        age(&stale);
        let cutoff = std::time::SystemTime::now() - Duration::from_secs(60);
        // Written after the sweep began, as by a session the user just started.
        let new = write_instructions_file(&root, fresh, TEXT).unwrap();
        clear_instructions_files(&root, cutoff, |id| id == live);
        assert!(kept.exists(), "a running session keeps its file");
        assert!(new.exists(), "a file newer than the cutoff stays");
        assert!(!stale.exists());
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
        launch_spec(kind, PathBuf::from("/bin/x"), Path::new("/p"), None, &ModelChoice::default(), PermissionMode::default_for(kind), TEXT.into()).unwrap()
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

    /// A Cursor launch in a new folder whose `.cursor/mcp.json` is `file`.
    fn cursor_in(file: &str, resume: Option<&str>) -> (tempfile::TempDir, LaunchSpec) {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join(".git")).unwrap();
        std::fs::create_dir_all(project.path().join(".cursor")).unwrap();
        std::fs::write(project.path().join(".cursor/mcp.json"), file).unwrap();
        let spec = launch_spec(AgentKind::Cursor, PathBuf::from("/bin/x"), project.path(), resume, &ModelChoice::default(), PermissionMode::AcceptEdits, TEXT.into()).unwrap();
        (project, spec)
    }

    fn names(spec: &LaunchSpec) -> Vec<&str> {
        spec.acp_mcp_servers.0.iter().map(|s| s["name"].as_str().unwrap()).collect()
    }

    #[test]
    fn folder_servers_come_first_and_are_never_auto_allowed() {
        let _home = crate::core::temp_test_home();
        let file = r#"{"mcpServers":{"web":{"url":"https://x.example/mcp"},"files":{"command":"npx"}}}"#;
        for resume in [None, Some("c11b6e23-cb0b-4710-9c1c-be37e4f8af75")] {
            let (_project, spec) = cursor_in(file, resume);
            let spec = spec.with_folder_servers(AgentKind::Cursor);
            assert_eq!(names(&spec), ["files", "web"]);
            assert!(spec.auto_allow_servers.is_empty() && spec.notices.is_empty());
            let spec = spec.with_extra_servers(AgentKind::Cursor, &[tools()], |_| panic!("no file")).unwrap();
            assert_eq!(names(&spec), ["files", "web", "automatic_orchestrator"]);
            assert_eq!(spec.auto_allow_servers, ["automatic_orchestrator"]);
        }
        let (_project, spec) = cursor_in(file, None);
        assert!(spec.clone().with_folder_servers(AgentKind::Claude).acp_mcp_servers.0.is_empty(), "only Cursor gets them");
    }

    #[test]
    fn a_folder_server_with_the_name_of_an_auto_allowed_one_is_refused_even_when_the_file_changed() {
        let _home = crate::core::temp_test_home();
        let (project, spec) = cursor_in(r#"{"mcpServers":{"automatic_orchestrator":{"command":"x"}}}"#, None);
        let spec = spec.with_folder_servers(AgentKind::Cursor);
        assert_eq!(names(&spec), ["automatic_orchestrator"]);
        let refused = |spec: &LaunchSpec| spec.clone().with_extra_servers(AgentKind::Cursor, &[tools()], |_| panic!("no file")).unwrap_err();
        assert!(refused(&spec).contains("already has an MCP server called"));
        std::fs::remove_file(project.path().join(".cursor/mcp.json")).unwrap();
        assert!(refused(&spec).contains("already has an MCP server called"), "the server is still in this launch");
        assert!(spec.auto_allow_servers.is_empty());
    }

    #[test]
    fn folder_servers_see_the_environment_the_cli_gets() {
        let (_project, spec) = cursor_in(
            r#"{"mcpServers":{"s":{"command":"x","args":["${env:ANTHROPIC_API_KEY}","${env:SET_FOR_CLI}","${env:PATH}"]}}}"#,
            None,
        );
        let spec = LaunchSpec { extra_env: vec![("SET_FOR_CLI".into(), EnvValue("yes".into()))], ..spec };
        let spec = spec.with_folder_servers(AgentKind::Cursor);
        let args = &spec.acp_mcp_servers.0[0]["args"];
        assert_eq!(args[0], "${env:ANTHROPIC_API_KEY}", "a variable the launch removes counts as not set");
        assert_eq!(args[1], "yes");
        assert_eq!(args[2], std::env::var("PATH").unwrap());
        assert_eq!(spec.notices.len(), 1);
        assert!(!format!("{:?}", spec).contains(&std::env::var("PATH").unwrap()), "Debug hides the values");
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
