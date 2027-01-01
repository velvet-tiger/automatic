//! What the dev server tools take, and the text they answer with.
//!
//! An agent can list, start and stop the servers the user saved for the
//! session's project, and read what they print. It cannot add or change one.
//!
//! A saved server often runs a script from the checkout, which the agent can
//! edit, so a start runs what the agent wrote. Except in Allow all, the start
//! tool therefore only records a request. Automatic draws it as a card, and
//! only the user's press of Start server starts it. Stops and reads need no
//! approval. The app's side is `commands::session_servers`.
//!
//! Requests live in the session's transcript, so they survive a restart.

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::events::{PromptOrigin, ServerStartRequest, SessionEvent};
use super::mode::PermissionMode;
use crate::plugins::dev_servers::{DevServerStatus, LogLine, ServerConfig};

/// The lines a log read returns when the agent names no number, and at most.
const LOG_LINES: usize = 50;
const MAX_LOG_LINES: usize = 300;

/// Which copy of the code a server runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ServerCheckout {
    /// This session's own code: its worktree, when it has one.
    #[default]
    Session,
    /// The project's main checkout.
    Main,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
pub struct StartServerParams {
    /// The server's id from list_dev_servers, or its exact name.
    pub server: String,
    /// `session` (the default) runs this session's code. `main` runs the
    /// project's main checkout.
    #[serde(default)]
    pub checkout: ServerCheckout,
    /// Why you need it, in one line, for the user.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
pub struct ServerParams {
    /// The server's id from list_dev_servers, or its exact name.
    pub server: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
pub struct ServerLogParams {
    /// The server's id from list_dev_servers, or its exact name.
    pub server: String,
    /// How many lines, from the end. 50 when left out, 300 at most.
    #[serde(default)]
    pub lines: Option<usize>,
}

/// One call of a dev server tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerCall {
    List,
    Start(StartServerParams),
    Stop(ServerParams),
    Log(ServerLogParams),
}

impl ServerCall {
    /// Refuse a call that starts or stops a process in a mode where the
    /// agent may not run commands. Pure.
    pub fn check_mode(&self, mode: PermissionMode) -> Result<(), String> {
        let acts = matches!(self, ServerCall::Start(_) | ServerCall::Stop(_));
        if acts && matches!(mode, PermissionMode::Plan | PermissionMode::ReadOnly) {
            return Err("This session's permission mode does not let you run anything, so you cannot start or stop a server".into());
        }
        Ok(())
    }
}

/// What came of a [`ServerCall`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerAnswer {
    /// It is done. The text is for the agent.
    Done(String),
    /// Nothing started. The user has to approve this first.
    Ask(ServerStartRequest),
}

/// Whether a session in `mode` starts a server without asking: only where
/// the agent runs any command unasked. Pure.
pub fn starts_unasked(mode: PermissionMode) -> bool {
    mode == PermissionMode::AllowAll
}

/// The server starts in `events` that still wait for the user, in the order
/// asked. Pure.
pub fn open_starts(events: &[SessionEvent]) -> Vec<&ServerStartRequest> {
    let mut open: Vec<&ServerStartRequest> = Vec::new();
    for event in events {
        match event {
            SessionEvent::ServerStartRequested { request } => open.push(request),
            SessionEvent::ServerStartClosed { request_id, .. } => open.retain(|request| request.request_id != *request_id),
            _ => {}
        }
    }
    open
}

/// Whether the user declined to start the server `id` and has written
/// nothing since, so asking again would only nag. A message from Automatic
/// or another agent does not count as the user's. Pure.
pub fn just_declined(events: &[SessionEvent], id: &str) -> bool {
    events
        .iter()
        .rev()
        .take_while(|event| !matches!(event, SessionEvent::UserPrompt { origin: None, .. }))
        .any(|event| matches!(event, SessionEvent::ServerStartClosed { server_id, started: false, .. } if server_id == id))
}

/// What the agent hears after it made `request`.
pub fn asked_text(request: &ServerStartRequest) -> String {
    format!(
        "Asked the user to start the dev server \"{}\" in {}. It has NOT started. Only the user can start it, from the \
         card in the chat, and they may decline. Do not start it from your own shell instead. If your next step needs the \
         server, end your turn now: a message arrives here once it runs. Otherwise carry on.",
        request.name, request.folder
    )
}

/// Automatic's message to the agent once the user started `name`, and who
/// it is from.
pub fn started_message(name: &str, status: &str) -> (String, PromptOrigin) {
    let text = format!("The user approved your request, and the dev server \"{name}\" started. Its status:\n\n{status}");
    (text, PromptOrigin::Automatic)
}

/// The server among `configs` that `asked` names by id, or else by its shown
/// name. Pure.
pub fn named<'a>(configs: &'a [ServerConfig], asked: &str) -> Result<&'a ServerConfig, String> {
    let asked = asked.trim();
    if let Some(config) = configs.iter().find(|config| config.id == asked) {
        return Ok(config);
    }
    let mut matches = configs.iter().filter(|config| config.display_name() == asked);
    match (matches.next(), matches.next()) {
        (Some(config), None) => Ok(config),
        (None, _) => Err("This project has no saved dev server by that id or name. Call list_dev_servers".into()),
        (Some(_), Some(_)) => Err("Several dev servers have this name. Pass the id from list_dev_servers".into()),
    }
}

fn status_row(config: &ServerConfig, status: &DevServerStatus) -> serde_json::Value {
    json!({
        "id": config.id,
        "name": config.display_name(),
        "command": config.command_line(),
        "subdirectory": config.subdirectory,
        "port": config.port,
        "running": status.running,
        "checkout": status.checkout.as_ref().filter(|_| status.running),
        "urls": status.urls,
        "lastError": status.last_error,
        "exitCode": status.exit_code,
    })
}

/// The answer to a start or stop. Pure.
pub fn status_text(config: &ServerConfig, status: &DevServerStatus) -> String {
    status_row(config, status).to_string()
}

/// The answer to a list. `statuses` are those of `configs`, in order. Pure.
pub fn list_text(configs: &[ServerConfig], statuses: &[DevServerStatus]) -> String {
    if configs.is_empty() {
        return "The user has saved no dev servers for this project. They can add one in the project's Servers area.".into();
    }
    let rows: Vec<_> = configs.iter().zip(statuses).map(|(config, status)| status_row(config, status)).collect();
    serde_json::Value::from(rows).to_string()
}

/// The last `asked` lines of `log`, without colour codes. Pure.
pub fn log_text(log: &[LogLine], asked: Option<usize>) -> String {
    let count = asked.unwrap_or(LOG_LINES).clamp(1, MAX_LOG_LINES);
    let tail = &log[log.len().saturating_sub(count)..];
    if tail.is_empty() {
        return "The server has printed nothing since Automatic started".into();
    }
    tail.iter().map(|line| crate::plugins::dev_servers::process::plain_line(&line.text)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::dev_servers::{LogStream, PackageManager};

    fn config(id: &str, name: &str) -> ServerConfig {
        ServerConfig {
            id: id.into(),
            name: name.into(),
            package_manager: PackageManager::Npm,
            script: "dev".into(),
            subdirectory: String::new(),
            port: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn a_server_is_named_by_id_or_by_a_name_only_it_has() {
        let configs = [config("a", "web"), config("b", ""), config("c", "api"), config("d", "api")];
        assert_eq!(named(&configs, "c").unwrap().id, "c");
        assert_eq!(named(&configs, " web ").unwrap().id, "a");
        assert_eq!(named(&configs, "npm run dev").unwrap().id, "b", "a nameless server shows its command");
        assert!(named(&configs, "api").unwrap_err().contains("Several"));
        assert!(named(&configs, "db").unwrap_err().contains("no saved dev server"));
    }

    #[test]
    fn a_mode_without_commands_can_only_read() {
        let stop = ServerCall::Stop(ServerParams { server: "web".into() });
        for mode in [PermissionMode::Plan, PermissionMode::ReadOnly] {
            assert!(stop.check_mode(mode).is_err());
            assert!(ServerCall::List.check_mode(mode).is_ok());
        }
        assert!(stop.check_mode(PermissionMode::Ask).is_ok(), "the user must approve a start, but not a stop");
    }

    #[test]
    fn a_start_asks_in_every_mode_but_allow_all() {
        use PermissionMode::{AcceptEdits, AllowAll, Ask, Auto, Plan, ReadOnly};
        assert!(starts_unasked(AllowAll));
        for mode in [Ask, AcceptEdits, Auto, Plan, ReadOnly] {
            assert!(!starts_unasked(mode), "{mode:?}");
        }
    }

    #[test]
    fn a_start_is_open_until_its_own_answer_and_a_decline_holds_until_the_user_writes() {
        let asked = |id: &str| SessionEvent::ServerStartRequested {
            request: ServerStartRequest {
                request_id: id.into(),
                server_id: format!("server-{id}"),
                name: "web".into(),
                command: "npm run dev".into(),
                checkout: ServerCheckout::Session,
                folder: "/work".into(),
                reason: "R".into(),
            },
        };
        let closed = |id: &str, started| SessionEvent::ServerStartClosed {
            request_id: id.into(),
            server_id: format!("server-{id}"),
            name: "web".into(),
            started,
        };
        let wrote = |origin| SessionEvent::UserPrompt { text: "T".into(), attachments: vec![], origin };
        let events = [asked("a"), asked("b"), closed("a", false), SessionEvent::TurnStarted];
        assert_eq!(open_starts(&events).iter().map(|r| r.request_id.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(just_declined(&events, "server-a") && !just_declined(&events, "server-b"));
        assert!(just_declined(&[closed("a", false), wrote(Some(PromptOrigin::Automatic))], "server-a"));
        assert!(!just_declined(&[closed("a", false), wrote(None)], "server-a"));
        assert!(!just_declined(&[closed("a", true)], "server-a"));
    }

    #[test]
    fn a_log_read_is_bounded_and_plain() {
        let log: Vec<LogLine> =
            (0..500).map(|n| LogLine { stream: LogStream::Stdout, text: format!("\u{1b}[32mline {n}\u{1b}[0m") }).collect();
        assert_eq!(log_text(&log, Some(2)), "line 498\nline 499");
        assert_eq!(log_text(&log, None).lines().count(), LOG_LINES);
        assert_eq!(log_text(&log, Some(9_999)).lines().count(), MAX_LOG_LINES);
        assert!(log_text(&[], None).contains("nothing"));
    }
}
