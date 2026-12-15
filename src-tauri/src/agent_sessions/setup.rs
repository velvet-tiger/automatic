//! Whether each agent CLI is ready for a session, and how to fix it if not.
//!
//! [`check_agent`] runs the CLI (`--version` and its sign-in status
//! command). [`choose_program`] decides which CLI that is: the location
//! the user set in Settings > Coding agents, or the one on the login
//! shell's `PATH`. The `parse_*`, `*_state` and `actions` functions are
//! pure.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::account::{self, AgentAccount};
use super::launch::{self, REMOVED_ENV};
use super::AgentKind;
use crate::core::{AgentCli, Settings};

/// How ready an agent CLI is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupState {
    /// Installed, new enough, and signed in with a plan.
    Ready,
    /// Signed in with an API key: sessions bill the API account, not the
    /// plan. Sessions still start.
    ApiKey,
    /// Installed and new enough, but not signed in.
    SignedOut,
    /// Installed but older than the protocol was tested against.
    TooOld,
    /// Not found on the login shell's `PATH`.
    NotInstalled,
    /// The location the user set is not a program Automatic can run.
    /// Automatic does not fall back to `PATH`, so sessions cannot start.
    LocationInvalid,
    /// The CLI did not answer as expected. `message` says how.
    Unknown,
}

impl SetupState {
    /// Whether a session can start in this state.
    pub fn can_start(self) -> bool {
        matches!(self, Self::Ready | Self::ApiKey)
    }
}

/// What a fix button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionId {
    SignIn,
    SignOut,
    Update,
    Install,
}

/// A command that fixes or changes an agent CLI's setup, for the user to
/// run in a terminal tab. `command` is one line that the terminal accepts
/// from chat (see `terminal::shell::checked_command`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAction {
    pub id: ActionId,
    pub label: &'static str,
    pub command: String,
}

/// An agent CLI's setup, for the GUI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSetup {
    pub agent: AgentKind,
    pub label: &'static str,
    pub state: SetupState,
    pub version: Option<String>,
    /// What is wrong, in a sentence. `None` when ready.
    pub message: Option<String>,
    /// The command that fixes it, for the user to run in a terminal. The
    /// command of the first action, when the state needs a fix.
    pub fix: Option<String>,
    /// The CLI that was checked. `None` when none was found, or the
    /// location the user set is not valid.
    pub program: Option<String>,
    /// True when `program` is the location the user set, not a `PATH`
    /// lookup.
    pub from_override: bool,
    /// The location the user set, valid or not. `None` to use `PATH`.
    pub location: Option<String>,
    /// Whether new sessions offer this agent.
    pub enabled: bool,
    /// The commands the user can run from Settings > Coding agents, first
    /// the one that fixes the state.
    pub actions: Vec<AgentAction>,
    /// Why there are no actions when the state would have some: the
    /// program's path cannot be written as a terminal command.
    pub actions_problem: Option<String>,
    /// The account Claude Code is signed in to. Always `None` for Codex,
    /// whose account is read on request (see [`account::read_codex_account`]).
    pub account: Option<AgentAccount>,
}

/// Which CLI a session of an agent runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramChoice {
    /// The CLI to run, and whether it is the location the user set.
    Found { program: PathBuf, from_override: bool },
    /// No location set and none on `PATH`.
    NotFound,
    /// The location the user set cannot run. The message names the path.
    Invalid(String),
}

/// `kind`'s settings in `settings`.
pub fn cli_settings(settings: &Settings, kind: AgentKind) -> &AgentCli {
    match kind {
        AgentKind::Claude => &settings.agent_clis.claude,
        AgentKind::Codex => &settings.agent_clis.codex,
    }
}

/// Check a location the user set for an agent CLI: a full path to a file
/// that exists and, on Unix, that someone may run. Returns the path, or
/// why it cannot be used. Reads the file's metadata.
///
/// On Unix the file it resolves to must also be safe from other users,
/// because sessions run it with the user's sign-in: it must be owned by
/// the user or root, and neither it nor its folder may be writable by
/// everyone. A group-writable file or folder is allowed, since macOS makes
/// `/usr/local/bin` writable by the admin group.
pub fn check_location(location: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(location);
    if !path.is_absolute() {
        return Err(format!("'{}' is not a full path.", location));
    }
    let meta = std::fs::metadata(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("'{}' does not exist.", location),
        _ => format!("Could not read '{}': {}", location, e),
    })?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a file.", location));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return Err(format!("'{}' is not executable.", location));
        }
        check_ownership(location, &path)?;
    }
    Ok(path)
}

/// Refuse a location whose real file is owned by another user, or whose
/// real file or folder anyone can write. Checks the file a symlink points
/// to, since that is what runs.
#[cfg(unix)]
fn check_ownership(location: &str, path: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let target = path
        .canonicalize()
        .map_err(|e| format!("Could not resolve '{}': {}", location, e))?;
    let shown = if target == path { format!("'{}'", location) } else { format!("'{}' (the file '{}' links to)", target.display(), location) };
    let meta = std::fs::metadata(&target).map_err(|e| format!("Could not read {}: {}", shown, e))?;
    let folder = target.parent().unwrap_or(Path::new("/"));
    let folder_meta = std::fs::metadata(folder).map_err(|e| format!("Could not read '{}': {}", folder.display(), e))?;
    // Safety: getuid has no preconditions and cannot fail.
    let user = unsafe { libc::getuid() };
    match ownership_problem(&shown, folder, meta.uid(), meta.mode(), folder_meta.mode(), user) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// Why a program file owned by `owner` with `mode`, in `folder` with
/// `folder_mode`, is not safe to run for `user`, or `None`. Group write is
/// allowed; write for everyone, or another owner than `user` or root, is not.
#[cfg(unix)]
fn ownership_problem(shown: &str, folder: &Path, owner: u32, mode: u32, folder_mode: u32, user: u32) -> Option<String> {
    if owner != user && owner != 0 {
        return Some(format!("{} belongs to another user, so they could change what runs.", shown));
    }
    if mode & 0o002 != 0 {
        return Some(format!("{} can be changed by anyone on this computer.", shown));
    }
    if folder_mode & 0o002 != 0 {
        return Some(format!(
            "The folder '{}' can be changed by anyone on this computer, so the program in it could be replaced.",
            folder.display()
        ));
    }
    None
}

/// The CLI a session of `kind` runs, given its settings `cli`. A location
/// that is set must pass [`check_location`]; a wrong one is never
/// replaced by `lookup`. With no location, `lookup` searches `PATH` for
/// the binary name.
pub fn choose_program(kind: AgentKind, cli: &AgentCli, lookup: impl FnOnce(&str) -> Option<PathBuf>) -> ProgramChoice {
    match cli.path.as_deref() {
        Some(location) => match check_location(location) {
            Ok(program) => ProgramChoice::Found { program, from_override: true },
            Err(problem) => ProgramChoice::Invalid(format!(
                "The {} location you set cannot be used: {} Change it in Settings > Coding agents.",
                kind.label(),
                problem
            )),
        },
        None => match lookup(kind.binary()) {
            Some(program) => ProgramChoice::Found { program, from_override: false },
            None => ProgramChoice::NotFound,
        },
    }
}

/// Find, version-check and sign-in-check `kind`'s CLI, with its settings
/// `cli`. Blocks.
pub fn check_agent(kind: AgentKind, cli: &AgentCli) -> AgentSetup {
    let choice = choose_program(kind, cli, crate::core::tools::find_binary_on_path_or_reprobe);
    let (program, from_override) = match choice {
        ProgramChoice::Found { program, from_override } => (program, from_override),
        ProgramChoice::NotFound => return setup(kind, cli, None, SetupState::NotInstalled, None),
        ProgramChoice::Invalid(message) => {
            let mut checked = setup(kind, cli, None, SetupState::LocationInvalid, None);
            checked.message = Some(message);
            return checked;
        }
    };
    let found = Some((program.as_path(), from_override));
    let version = match launch::read_version(&program) {
        Ok(output) => output,
        Err(message) => return unknown(kind, cli, found, None, message),
    };
    let version = match launch::check_version(kind, &version) {
        Ok((major, minor, patch)) => format!("{}.{}.{}", major, minor, patch),
        Err(message) => match launch::parse_version(&version) {
            Some(_) => return setup(kind, cli, found, SetupState::TooOld, Some(version.trim().to_string())),
            None => return unknown(kind, cli, found, None, message),
        },
    };
    match read_sign_in(kind, &program) {
        Ok((state, account)) => {
            let mut checked = setup(kind, cli, found, state, Some(version));
            checked.account = account;
            checked
        }
        Err(message) => unknown(kind, cli, found, Some(version), message),
    }
}

/// Save where `kind`'s CLI is. An empty or blank `path` clears the
/// location, so the CLI is found on `PATH`. A new location is saved only
/// when [`check_location`] accepts it, and its error is returned
/// otherwise. A location the same as the stored one is left as it is,
/// unchecked; [`check_agent`] reports it either way. The comparison and
/// the check run against the settings the write is checked against, so a
/// concurrent change cannot slip past them. Nothing else changes.
pub fn save_cli_location(kind: AgentKind, path: Option<String>) -> Result<(), String> {
    let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    crate::core::try_update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        let cli = cli_settings_mut(&mut settings, kind);
        if let Some(location) = &path {
            if cli.path.as_ref() != Some(location) {
                check_location(location)?;
            }
        }
        cli.path = path.clone();
        Ok(settings)
    })
}

/// Save whether new sessions offer `kind`. Nothing else changes, so a
/// page that read the location earlier cannot write it back.
pub fn save_cli_enabled(kind: AgentKind, enabled: bool) -> Result<(), String> {
    crate::core::update_settings(crate::core::SettingsRead::Strict, |mut settings| {
        cli_settings_mut(&mut settings, kind).enabled = enabled;
        settings
    })
}

fn cli_settings_mut(settings: &mut Settings, kind: AgentKind) -> &mut AgentCli {
    match kind {
        AgentKind::Claude => &mut settings.agent_clis.claude,
        AgentKind::Codex => &mut settings.agent_clis.codex,
    }
}

/// The CLI a session of `kind` runs, refused unless a session can start.
/// Reads the agent's settings, and fails when they cannot be read rather
/// than guess. Blocks.
pub fn ready_program(kind: AgentKind) -> Result<PathBuf, String> {
    let settings = crate::core::read_settings()?;
    let checked = check_agent(kind, cli_settings(&settings, kind));
    if !checked.state.can_start() {
        let message = checked.message.unwrap_or_else(|| format!("{} is not ready", kind.label()));
        return Err(match checked.fix {
            Some(fix) => format!("{} Run: {}", message, fix),
            None => message,
        });
    }
    checked
        .program
        .map(PathBuf::from)
        .ok_or_else(|| format!("{} was checked, but its path was not kept", kind.label()))
}

/// The setup for `state`. `found` is the CLI checked and whether it is the
/// location the user set; `None` when there is none.
fn setup(kind: AgentKind, cli: &AgentCli, found: Option<(&Path, bool)>, state: SetupState, version: Option<String>) -> AgentSetup {
    let (actions, actions_problem) = match actions(kind, state, found.map(|(program, _)| program)) {
        Ok(actions) => (actions, None),
        Err(problem) => (Vec::new(), Some(problem)),
    };
    let fix = if state == SetupState::Ready { None } else { actions.first().map(|a| a.command.clone()) };
    AgentSetup {
        agent: kind,
        label: kind.label(),
        state,
        version,
        message: advice(kind, state),
        fix,
        program: found.map(|(program, _)| program.to_string_lossy().into_owned()),
        from_override: found.is_some_and(|(_, from_override)| from_override),
        location: cli.path.clone(),
        enabled: cli.enabled,
        actions,
        actions_problem,
        account: None,
    }
}

fn unknown(kind: AgentKind, cli: &AgentCli, found: Option<(&Path, bool)>, version: Option<String>, message: String) -> AgentSetup {
    let mut checked = setup(kind, cli, found, SetupState::Unknown, version);
    checked.message = Some(message);
    checked
}

/// The sentence that says what is wrong in `state`. `None` when ready.
/// [`check_agent`] replaces it for [`SetupState::LocationInvalid`] and
/// [`SetupState::Unknown`], whose cause it knows.
pub fn advice(kind: AgentKind, state: SetupState) -> Option<String> {
    let (min_major, min_minor, min_patch) = kind.minimum_version();
    let label = kind.label();
    match state {
        SetupState::Ready => None,
        SetupState::NotInstalled => Some(format!("{} is not installed.", label)),
        SetupState::TooOld => Some(format!("{} is older than {}.{}.{}.", label, min_major, min_minor, min_patch)),
        SetupState::SignedOut => Some(format!("{} is not signed in.", label)),
        SetupState::ApiKey => Some(match kind {
            AgentKind::Claude => "Claude Code is signed in with an API key, so sessions bill your API account, not your Claude plan.".into(),
            AgentKind::Codex => "Codex is signed in with an API key, so sessions bill your API account, not your ChatGPT plan.".into(),
        }),
        SetupState::LocationInvalid => Some(format!("The {} location you set cannot be used.", label)),
        SetupState::Unknown => Some(format!("{} did not answer as expected.", label)),
    }
}

/// The command that installs `kind`'s CLI.
fn install_command(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "curl -fsSL https://claude.ai/install.sh | bash",
        AgentKind::Codex => "npm install -g @openai/codex",
    }
}

/// The CLI's arguments for each action.
fn action_args(kind: AgentKind, id: ActionId) -> &'static str {
    match (kind, id) {
        (AgentKind::Claude, ActionId::SignIn) => "auth login",
        (AgentKind::Claude, ActionId::SignOut) => "auth logout",
        (AgentKind::Codex, ActionId::SignIn) => "login",
        (AgentKind::Codex, ActionId::SignOut) => "logout",
        (_, ActionId::Update) => "update",
        // Install runs no CLI; see `install_command`.
        (_, ActionId::Install) => "",
    }
}

/// The actions for `state`, first the one that fixes it. Each runs the CLI
/// at `program`, in single quotes. Errors when `program` holds a character
/// outside [`is_safe_path_char`], so the quoted path means the same in
/// bash, zsh and fish, or when the command is not one the terminal accepts.
///
/// TODO(agent-sessions): on Windows the terminal runs PowerShell, where a
/// quoted path needs `& '<path>' args` to run. Agent sessions exclude
/// Windows for now (see `launch::terminate_group`), so the actions are
/// built for POSIX shells only.
pub fn actions(kind: AgentKind, state: SetupState, program: Option<&Path>) -> Result<Vec<AgentAction>, String> {
    let wanted: &[(ActionId, &'static str)] = match state {
        SetupState::Ready => &[(ActionId::Update, "Update"), (ActionId::SignIn, "Switch account"), (ActionId::SignOut, "Sign out")],
        SetupState::ApiKey => &[(ActionId::SignIn, "Sign in with your plan")],
        SetupState::SignedOut => &[(ActionId::SignIn, "Sign in")],
        SetupState::TooOld => &[(ActionId::Update, "Update")],
        SetupState::NotInstalled => &[(ActionId::Install, "Install")],
        SetupState::LocationInvalid | SetupState::Unknown => &[],
    };
    wanted
        .iter()
        .map(|&(id, label)| {
            let command = match (id, program) {
                (ActionId::Install, _) => install_command(kind).to_string(),
                (_, Some(program)) => {
                    let text = program.to_string_lossy();
                    if let Some(bad) = text.chars().find(|c| !is_safe_path_char(*c)) {
                        return Err(format!(
                            "The path of {} holds '{}', so Automatic cannot run it safely from a terminal tab. Run the command yourself, or move {} to a path without it.",
                            kind.label(),
                            bad.escape_default(),
                            kind.binary()
                        ));
                    }
                    format!("{} {}", shell_quote(&text), action_args(kind, id))
                }
                (_, None) => return Err(format!("No {} program was found to run.", kind.label())),
            };
            let command = crate::terminal::shell::checked_command(&command)
                .map_err(|problem| format!("The path of {} cannot be run from a terminal tab. {}", kind.label(), problem))?
                .to_string();
            Ok(AgentAction { id, label, command })
        })
        .collect()
}

/// Whether a program path may hold `c` in a fix command. Letters, digits,
/// space and `/ . _ - + @ ~ ,` only: inside single quotes none of them is
/// special to bash, zsh or fish. Fish reads `\` and `'` as escapes even
/// there, so they are refused with every other shell character.
pub fn is_safe_path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ' ' | '/' | '.' | '_' | '-' | '+' | '@' | '~' | ',')
}

/// `text` as one POSIX shell word: in single quotes, with each single
/// quote written as `'\''`.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Run the CLI's sign-in status command with the same environment a
/// session gets, so the answer matches what the session will use. Blocks,
/// for at most [`launch::CLI_CHECK_LIMIT`].
fn read_sign_in(kind: AgentKind, program: &Path) -> Result<(SetupState, Option<AgentAccount>), String> {
    let args: &[&str] = match kind {
        AgentKind::Claude => &["auth", "status", "--json"],
        AgentKind::Codex => &["login", "status"],
    };
    let mut command = crate::spawn_safe::safe_command_captured(program);
    command.args(args);
    for name in REMOVED_ENV {
        command.env_remove(name);
    }
    let what = format!("the {} sign-in check", kind.label());
    let output = launch::output_within(command, launch::CLI_CHECK_LIMIT, &what)
        .map_err(|e| format!("Could not check whether {} is signed in: {}", kind.label(), e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match kind {
        AgentKind::Claude => Ok((parse_claude_auth(&stdout)?, account::parse_claude_account(&stdout))),
        AgentKind::Codex => Ok((parse_codex_login(output.status.success(), &stdout), None)),
    }
}

/// The account `kind`'s CLI at `program` is signed in to, or `None` when
/// it is signed out. Claude Code answers through its sign-in status;
/// Codex through its app-server, which takes about a second. Each is
/// time-limited to [`launch::CLI_CHECK_LIMIT`].
pub async fn read_account(kind: AgentKind, program: PathBuf) -> Result<Option<AgentAccount>, String> {
    match kind {
        AgentKind::Claude => tokio::task::spawn_blocking(move || read_sign_in(kind, &program))
            .await
            .map_err(|e| format!("Could not check the Claude Code account: {}", e))?
            .map(|(_, account)| account),
        AgentKind::Codex => account::read_codex_account(program).await,
    }
}

/// `claude auth status --json`: `loggedIn`, and `authMethod` of
/// `claude.ai` for a plan login.
pub fn parse_claude_auth(stdout: &str) -> Result<SetupState, String> {
    let json: Value = serde_json::from_str(stdout.trim())
        .map_err(|_| "Could not read the output of `claude auth status`".to_string())?;
    match (json.get("loggedIn").and_then(Value::as_bool), json.get("authMethod").and_then(Value::as_str)) {
        (Some(false), _) => Ok(SetupState::SignedOut),
        (Some(true), Some("claude.ai")) => Ok(SetupState::Ready),
        (Some(true), _) => Ok(SetupState::ApiKey),
        (None, _) => Err("`claude auth status` did not say whether it is signed in".to_string()),
    }
}

/// `codex login status`: exits 0 when signed in and names the method,
/// such as "Logged in using ChatGPT".
pub fn parse_codex_login(success: bool, stdout: &str) -> SetupState {
    if !success {
        return SetupState::SignedOut;
    }
    if stdout.to_lowercase().contains("api key") {
        SetupState::ApiKey
    } else {
        SetupState::Ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claude_sign_in_states() {
        assert_eq!(
            parse_claude_auth(r#"{"loggedIn":true,"authMethod":"claude.ai"}"#),
            Ok(SetupState::Ready)
        );
        assert_eq!(
            parse_claude_auth(r#"{"loggedIn":true,"authMethod":"console"}"#),
            Ok(SetupState::ApiKey)
        );
        assert_eq!(
            parse_claude_auth(r#"{"loggedIn":false,"authMethod":"none"}"#),
            Ok(SetupState::SignedOut)
        );
        assert!(parse_claude_auth("Not JSON").is_err());
        assert!(parse_claude_auth("{}").is_err());
    }

    #[test]
    fn reads_codex_sign_in_states() {
        assert_eq!(parse_codex_login(true, "Logged in using ChatGPT\n"), SetupState::Ready);
        assert_eq!(parse_codex_login(true, "Logged in using an API key - sk-***\n"), SetupState::ApiKey);
        assert_eq!(parse_codex_login(false, "Not logged in\n"), SetupState::SignedOut);
    }

    #[test]
    fn every_blocking_state_has_a_message_and_a_fix() {
        let program = Path::new("/usr/local/bin/agent");
        for kind in AgentKind::ALL {
            for state in [SetupState::NotInstalled, SetupState::TooOld, SetupState::SignedOut, SetupState::ApiKey] {
                let found = (state != SetupState::NotInstalled).then_some((program, false));
                let checked = setup(kind, &AgentCli::default(), found, state, None);
                assert!(checked.message.is_some() && checked.fix.is_some(), "{:?} {:?}", kind, state);
                assert_eq!(checked.fix.as_deref(), checked.actions.first().map(|a| a.command.as_str()));
            }
            let ready = setup(kind, &AgentCli::default(), Some((program, false)), SetupState::Ready, None);
            assert_eq!((ready.message, ready.fix), (None, None));
        }
    }

    #[test]
    fn each_state_offers_its_actions() {
        let program = Some(Path::new("/opt/bin/claude"));
        let ids = |state| actions(AgentKind::Claude, state, program).unwrap().iter().map(|a| (a.id, a.label)).collect::<Vec<_>>();
        assert_eq!(
            ids(SetupState::Ready),
            vec![(ActionId::Update, "Update"), (ActionId::SignIn, "Switch account"), (ActionId::SignOut, "Sign out")]
        );
        assert_eq!(ids(SetupState::ApiKey), vec![(ActionId::SignIn, "Sign in with your plan")]);
        assert_eq!(ids(SetupState::SignedOut), vec![(ActionId::SignIn, "Sign in")]);
        assert_eq!(ids(SetupState::TooOld), vec![(ActionId::Update, "Update")]);
        assert!(ids(SetupState::LocationInvalid).is_empty());
        assert!(ids(SetupState::Unknown).is_empty());
        let install = actions(AgentKind::Codex, SetupState::NotInstalled, None).unwrap();
        assert_eq!(install[0].command, "npm install -g @openai/codex");
    }

    #[test]
    fn action_commands_run_the_chosen_program() {
        let claude = actions(AgentKind::Claude, SetupState::Ready, Some(Path::new("/opt/bin/claude"))).unwrap();
        let commands: Vec<&str> = claude.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["'/opt/bin/claude' update", "'/opt/bin/claude' auth login", "'/opt/bin/claude' auth logout"]);
        let codex = actions(AgentKind::Codex, SetupState::Ready, Some(Path::new("/opt/bin/codex"))).unwrap();
        let commands: Vec<&str> = codex.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["'/opt/bin/codex' update", "'/opt/bin/codex' login", "'/opt/bin/codex' logout"]);
    }

    #[test]
    fn quotes_paths_with_spaces() {
        assert_eq!(shell_quote("/Applications/My Tools/claude"), "'/Applications/My Tools/claude'");
        assert_eq!(shell_quote("/Users/o'brien/bin/claude"), "'/Users/o'\\''brien/bin/claude'");
        let checked = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/Users/me/My Tools/claude"))).unwrap();
        assert_eq!(checked[0].command, "'/Users/me/My Tools/claude' auth login");
        let checked = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/opt/a+b/x@1,y~/claude-2.1_x"))).unwrap();
        assert_eq!(checked[0].command, "'/opt/a+b/x@1,y~/claude-2.1_x' auth login");
    }

    #[test]
    fn a_path_with_shell_characters_gives_no_actions() {
        for bad in ["\\", "'", "\"", "$", "`", ";", "&", "|", "<", ">", "(", ")", "*", "?", "[", "]", "{", "}", "!", "#", "\n", "\t"] {
            let path = format!("/Users/me/x{}y/claude", bad);
            let err = actions(AgentKind::Claude, SetupState::Ready, Some(Path::new(&path))).unwrap_err();
            assert!(err.contains("cannot run it safely"), "{:?}: {}", bad, err);
        }
        // The fish break-out from the review: `\'` then a command.
        let err = actions(AgentKind::Codex, SetupState::SignedOut, Some(Path::new("/tmp/a\\';touch x;'/codex"))).unwrap_err();
        assert!(err.contains("cannot run it safely"), "{}", err);
        let checked = setup(AgentKind::Claude, &AgentCli::default(), Some((Path::new("/x/$(id)/claude"), true)), SetupState::Ready, None);
        assert!(checked.actions.is_empty() && checked.actions_problem.is_some());
        // Install runs no path, so it is still offered.
        assert_eq!(actions(AgentKind::Codex, SetupState::NotInstalled, None).unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn quoted_paths_reach_the_shell_as_one_word() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("my tools");
        std::fs::create_dir(&folder).unwrap();
        let script = folder.join("agent");
        std::fs::write(&script, "#!/bin/sh\necho \"ran $1 $2\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let command = actions(AgentKind::Claude, SetupState::SignedOut, Some(&script)).unwrap().remove(0).command;
        let output = std::process::Command::new("/bin/sh").args(["-c", &command]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "ran auth login\n");
    }

    #[test]
    fn a_path_the_terminal_refuses_gives_no_actions() {
        let err = actions(AgentKind::Claude, SetupState::SignedOut, Some(Path::new("/Users/zoë/bin/claude"))).unwrap_err();
        assert!(err.contains("cannot run it safely"), "{}", err);
        let checked = setup(AgentKind::Claude, &AgentCli::default(), Some((Path::new("/Users/zoë/bin/claude"), true)), SetupState::SignedOut, None);
        assert!(checked.actions.is_empty() && checked.fix.is_none() && checked.actions_problem.is_some());
    }

    #[test]
    fn without_a_location_the_path_lookup_decides() {
        let cli = AgentCli::default();
        let found = choose_program(AgentKind::Codex, &cli, |name| Some(PathBuf::from(format!("/usr/bin/{}", name))));
        assert_eq!(found, ProgramChoice::Found { program: PathBuf::from("/usr/bin/codex"), from_override: false });
        assert_eq!(choose_program(AgentKind::Codex, &cli, |_| None), ProgramChoice::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn a_valid_location_wins_over_path() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cli = AgentCli { path: Some(program.to_string_lossy().into_owned()), enabled: true };
        let chosen = choose_program(AgentKind::Claude, &cli, |_| panic!("PATH is not searched"));
        assert_eq!(chosen, ProgramChoice::Found { program, from_override: true });
    }

    #[test]
    fn a_wrong_location_never_falls_back_to_path() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let cases = [
            ("claude".to_string(), "is not a full path"),
            (missing.to_string_lossy().into_owned(), "does not exist"),
            (dir.path().to_string_lossy().into_owned(), "is not a file"),
        ];
        for (location, problem) in cases {
            let cli = AgentCli { path: Some(location.clone()), enabled: true };
            match choose_program(AgentKind::Claude, &cli, |_| panic!("PATH is not searched")) {
                ProgramChoice::Invalid(message) => {
                    assert!(message.contains(&location) && message.contains(problem), "{}", message)
                }
                other => panic!("{:?} for {}", other, location),
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_location_that_cannot_run_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude");
        std::fs::write(&program, "not a program").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = check_location(&program.to_string_lossy()).unwrap_err();
        assert!(err.contains("is not executable"), "{}", err);
    }

    #[test]
    fn an_invalid_location_cannot_start_and_says_why() {
        let cli = AgentCli { path: Some("/nowhere/claude".into()), enabled: true };
        let checked = check_agent(AgentKind::Claude, &cli);
        assert_eq!(checked.state, SetupState::LocationInvalid);
        assert!(!checked.state.can_start());
        assert!(checked.message.unwrap().contains("/nowhere/claude"));
        assert_eq!((checked.program, checked.location.as_deref()), (None, Some("/nowhere/claude")));
        assert!(checked.actions.is_empty() && checked.fix.is_none());
    }

    #[test]
    fn only_plan_and_api_key_logins_can_start() {
        assert!(SetupState::Ready.can_start());
        assert!(SetupState::ApiKey.can_start());
        for state in [SetupState::SignedOut, SetupState::TooOld, SetupState::NotInstalled, SetupState::LocationInvalid, SetupState::Unknown] {
            assert!(!state.can_start());
        }
    }

    /// An executable at `dir/name` running `body`, mode 0755.
    #[cfg(unix)]
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{}", body)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn saving_a_location_checks_it_and_changes_nothing_else() {
        let _home = crate::core::temp_test_home();
        crate::core::update_settings(crate::core::SettingsRead::Strict, |s| Settings { sync_mode: "copy".into(), ..s }).unwrap();
        save_cli_enabled(AgentKind::Codex, false).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "codex", "");
        let location = program.to_string_lossy().into_owned();

        save_cli_location(AgentKind::Codex, Some(format!("  {}  ", location))).unwrap();
        let stored = crate::core::read_settings().unwrap();
        assert_eq!(stored.agent_clis.codex, AgentCli { path: Some(location.clone()), enabled: false }, "the switch is kept");
        assert_eq!(stored.agent_clis.claude, AgentCli::default());
        assert_eq!(stored.sync_mode, "copy");

        // A wrong new location is refused and nothing changes.
        let err = save_cli_location(AgentKind::Codex, Some("/nowhere/codex".into())).unwrap_err();
        assert!(err.contains("/nowhere/codex"), "{}", err);
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.codex.path.as_deref(), Some(location.as_str()));

        // Saving the stored location again is not checked, even once it went wrong.
        std::fs::remove_file(&program).unwrap();
        save_cli_location(AgentKind::Codex, Some(location.clone())).unwrap();

        // Blank clears it.
        save_cli_location(AgentKind::Codex, Some("   ".into())).unwrap();
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.codex, AgentCli { path: None, enabled: false });
    }

    #[cfg(unix)]
    #[test]
    fn the_switch_changes_only_enabled() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let location = script(dir.path(), "claude", "").to_string_lossy().into_owned();
        save_cli_location(AgentKind::Claude, Some(location.clone())).unwrap();
        save_cli_enabled(AgentKind::Claude, false).unwrap();
        assert_eq!(
            crate::core::read_settings().unwrap().agent_clis.claude,
            AgentCli { path: Some(location.clone()), enabled: false }
        );
        // The location went wrong meanwhile: the switch still saves and keeps it.
        std::fs::remove_dir_all(dir.path()).unwrap();
        save_cli_enabled(AgentKind::Claude, true).unwrap();
        assert_eq!(crate::core::read_settings().unwrap().agent_clis.claude, AgentCli { path: Some(location), enabled: true });
    }

    #[cfg(unix)]
    #[test]
    fn a_location_anyone_can_change_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = script(dir.path(), "claude", "");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = check_location(&program.to_string_lossy()).unwrap_err();
        assert!(err.contains("can be changed by anyone"), "{}", err);

        let open = dir.path().join("open");
        std::fs::create_dir(&open).unwrap();
        let inside = script(&open, "claude", "");
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = check_location(&inside.to_string_lossy()).unwrap_err();
        assert!(err.contains("The folder") && err.contains("can be changed by anyone"), "{}", err);

        // A link is judged by the file it points to.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&inside, &link).unwrap();
        let err = check_location(&link.to_string_lossy()).unwrap_err();
        assert!(err.contains("can be changed by anyone"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn a_group_writable_location_is_allowed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("bin");
        std::fs::create_dir(&folder).unwrap();
        let program = script(&folder, "claude", "");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o775)).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o775)).unwrap();
        assert!(check_location(&program.to_string_lossy()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_or_root_may_own_the_program() {
        let folder = Path::new("/opt/bin");
        assert_eq!(ownership_problem("'x'", folder, 501, 0o755, 0o755, 501), None);
        assert_eq!(ownership_problem("'x'", folder, 0, 0o755, 0o775, 501), None, "root, and a group-writable folder");
        let other = ownership_problem("'x'", folder, 502, 0o755, 0o755, 501).unwrap();
        assert!(other.contains("belongs to another user"), "{}", other);
        assert!(ownership_problem("'x'", folder, 501, 0o757, 0o755, 501).unwrap().contains("anyone"));
        assert!(ownership_problem("'x'", folder, 501, 0o755, 0o1777, 501).unwrap().contains("The folder '/opt/bin'"));
    }

    #[cfg(unix)]
    #[test]
    fn ready_program_refuses_a_saved_location_that_is_wrong() {
        let _home = crate::core::temp_test_home();
        save_cli_enabled(AgentKind::Claude, true).unwrap();
        crate::core::update_settings(crate::core::SettingsRead::Strict, |mut s| {
            s.agent_clis.claude.path = Some("/nowhere/claude".into());
            s
        })
        .unwrap();
        let err = ready_program(AgentKind::Claude).unwrap_err();
        assert!(err.contains("/nowhere/claude") && err.contains("cannot be used"), "{}", err);
    }

    #[cfg(unix)]
    #[test]
    fn ready_program_runs_the_saved_location_and_reads_its_account() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let program = script(
            dir.path(),
            "claude",
            r#"case "$1" in
  --version) echo "9.9.9 (Claude Code)" ;;
  auth) echo '{"loggedIn":true,"authMethod":"claude.ai","email":"you@example.com","planTier":"max_5x"}' ;;
  *) exit 2 ;;
esac
"#,
        );
        save_cli_location(AgentKind::Claude, Some(program.to_string_lossy().into_owned())).unwrap();
        assert_eq!(ready_program(AgentKind::Claude).unwrap(), program);

        let settings = crate::core::read_settings().unwrap();
        let checked = check_agent(AgentKind::Claude, cli_settings(&settings, AgentKind::Claude));
        assert_eq!(checked.state, SetupState::Ready);
        assert!(checked.from_override);
        assert_eq!(checked.version.as_deref(), Some("9.9.9"));
        let account = checked.account.expect("the account from auth status");
        assert_eq!((account.email.as_str(), account.plan.as_deref()), ("you@example.com", Some("Max (5x)")));
    }
}
