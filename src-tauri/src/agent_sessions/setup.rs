//! Whether each agent CLI is ready for a session, and how to fix it if not.
//!
//! [`check_agent`] runs the CLI (`--version` and its sign-in status
//! command). The `parse_*` and `*_state` functions are pure.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::launch::{self, REMOVED_ENV};
use super::AgentKind;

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
    /// The CLI did not answer as expected. `message` says how.
    Unknown,
}

impl SetupState {
    /// Whether a session can start in this state.
    pub fn can_start(self) -> bool {
        matches!(self, Self::Ready | Self::ApiKey)
    }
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
    /// The command that fixes it, for the user to run in a terminal.
    pub fix: Option<String>,
}

/// Find, version-check and sign-in-check `kind`'s CLI. Blocks.
pub fn check_agent(kind: AgentKind) -> AgentSetup {
    let Some(program) = crate::core::tools::find_binary_on_path_or_reprobe(kind.binary()) else {
        return setup(kind, SetupState::NotInstalled, None);
    };
    let version = match launch::read_version(&program) {
        Ok(output) => output,
        Err(message) => return unknown(kind, None, message),
    };
    let version = match launch::check_version(kind, &version) {
        Ok((major, minor, patch)) => format!("{}.{}.{}", major, minor, patch),
        Err(message) => match launch::parse_version(&version) {
            Some(_) => return setup(kind, SetupState::TooOld, Some(version.trim().to_string())),
            None => return unknown(kind, None, message),
        },
    };
    match read_sign_in(kind, &program) {
        Ok(state) => setup(kind, state, Some(version)),
        Err(message) => unknown(kind, Some(version), message),
    }
}

/// Find the CLI and refuse it unless a session can start. Blocks.
pub fn ready_program(kind: AgentKind) -> Result<PathBuf, String> {
    let checked = check_agent(kind);
    if !checked.state.can_start() {
        let message = checked.message.unwrap_or_else(|| format!("{} is not ready", kind.label()));
        return Err(match checked.fix {
            Some(fix) => format!("{} Run: {}", message, fix),
            None => message,
        });
    }
    crate::core::tools::find_binary_on_path_or_reprobe(kind.binary())
        .ok_or_else(|| format!("{} was not found on your PATH", kind.label()))
}

fn setup(kind: AgentKind, state: SetupState, version: Option<String>) -> AgentSetup {
    let (message, fix) = advice(kind, state);
    AgentSetup {
        agent: kind,
        label: kind.label(),
        state,
        version,
        message,
        fix,
    }
}

fn unknown(kind: AgentKind, version: Option<String>, message: String) -> AgentSetup {
    AgentSetup {
        agent: kind,
        label: kind.label(),
        state: SetupState::Unknown,
        version,
        message: Some(message),
        fix: None,
    }
}

/// The sentence and the fix command for a state.
pub fn advice(kind: AgentKind, state: SetupState) -> (Option<String>, Option<String>) {
    let (min_major, min_minor, min_patch) = kind.minimum_version();
    let text = |s: String| Some(s);
    match (kind, state) {
        (_, SetupState::Ready) => (None, None),
        (AgentKind::Claude, SetupState::NotInstalled) => (
            text("Claude Code is not installed.".into()),
            text("curl -fsSL https://claude.ai/install.sh | bash".into()),
        ),
        (AgentKind::Codex, SetupState::NotInstalled) => (
            text("Codex is not installed.".into()),
            text("npm install -g @openai/codex".into()),
        ),
        (AgentKind::Claude, SetupState::TooOld) => (
            text(format!("Claude Code is older than {}.{}.{}.", min_major, min_minor, min_patch)),
            text("claude update".into()),
        ),
        (AgentKind::Codex, SetupState::TooOld) => (
            text(format!("Codex is older than {}.{}.{}.", min_major, min_minor, min_patch)),
            text("npm install -g @openai/codex@latest".into()),
        ),
        (AgentKind::Claude, SetupState::SignedOut) => (
            text("Claude Code is not signed in.".into()),
            text("claude auth login".into()),
        ),
        (AgentKind::Codex, SetupState::SignedOut) => {
            (text("Codex is not signed in.".into()), text("codex login".into()))
        }
        (AgentKind::Claude, SetupState::ApiKey) => (
            text("Claude Code is signed in with an API key, so sessions bill your API account, not your Claude plan.".into()),
            text("claude auth login".into()),
        ),
        (AgentKind::Codex, SetupState::ApiKey) => (
            text("Codex is signed in with an API key, so sessions bill your API account, not your ChatGPT plan.".into()),
            text("codex login".into()),
        ),
        (_, SetupState::Unknown) => (None, None),
    }
}

/// Run the CLI's sign-in status command with the same environment a
/// session gets, so the answer matches what the session will use. Blocks,
/// for at most [`launch::CLI_CHECK_LIMIT`].
fn read_sign_in(kind: AgentKind, program: &Path) -> Result<SetupState, String> {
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
        AgentKind::Claude => parse_claude_auth(&stdout),
        AgentKind::Codex => Ok(parse_codex_login(output.status.success(), &stdout)),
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
    fn every_blocking_state_has_a_fix() {
        for kind in AgentKind::ALL {
            for state in [SetupState::NotInstalled, SetupState::TooOld, SetupState::SignedOut, SetupState::ApiKey] {
                let (message, fix) = advice(kind, state);
                assert!(message.is_some() && fix.is_some(), "{:?} {:?}", kind, state);
            }
            assert_eq!(advice(kind, SetupState::Ready), (None, None));
        }
    }

    #[test]
    fn only_plan_and_api_key_logins_can_start() {
        assert!(SetupState::Ready.can_start());
        assert!(SetupState::ApiKey.can_start());
        for state in [SetupState::SignedOut, SetupState::TooOld, SetupState::NotInstalled, SetupState::Unknown] {
            assert!(!state.can_start());
        }
    }
}
