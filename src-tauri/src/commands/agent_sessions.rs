// ── Agent session commands ───────────────────────────────────────────────────
//
// Thin wrappers over `crate::agent_sessions`. Every session event reaches the
// frontend as one `agent-session-event` with `{ sessionId, event }`.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::registry::{self, EventSink, SessionRegistry};
use crate::agent_sessions::setup::{self, AgentSetup};
use crate::agent_sessions::session::SessionCommand;
use crate::agent_sessions::trust::{FolderTrust, TrustStore};
use crate::agent_sessions::AgentKind;

const SESSION_EVENT: &str = "agent-session-event";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SessionEventPayload<'a> {
    session_id: &'a str,
    event: SessionEvent,
}

/// Whether each supported agent CLI is installed, new enough and signed
/// in, with the command that fixes it when not.
#[tauri::command]
pub async fn agent_session_list_agents() -> Result<Vec<AgentSetup>, String> {
    tauri::async_runtime::spawn_blocking(|| AgentKind::ALL.iter().map(|k| setup::check_agent(*k)).collect())
        .await
        .map_err(|e| format!("could not check the agent CLIs: {}", e))
}

/// Start a session of `agent` in `project`'s folder and return its id.
#[tauri::command]
pub async fn agent_session_start(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    project: String,
    agent: String,
) -> Result<String, String> {
    let kind = AgentKind::parse(&agent)?;
    let directory = project_folder(&project)?;
    let trust = TrustStore::default_location()?;
    let spec = tauri::async_runtime::spawn_blocking(move || registry::prepare_launch(kind, &directory, &trust))
    .await
    .map_err(|e| format!("could not prepare the agent: {}", e))??;

    let sink: EventSink = Arc::new(move |session_id: &str, event: SessionEvent| {
        if let Err(e) = app.emit(SESSION_EVENT, SessionEventPayload { session_id, event }) {
            eprintln!("[automatic] could not send an agent session event: {}", e);
        }
    });
    sessions.start(kind, &spec, sink)
}

/// The project's folder. Errors when the project has none.
fn project_folder(project: &str) -> Result<PathBuf, String> {
    crate::core::project_directory(project)?
        .map(PathBuf::from)
        .ok_or_else(|| format!("Project '{}' has no folder set", project))
}

/// Whether `project`'s folder is trusted, and what its own agent settings
/// would do in a session.
#[tauri::command]
pub async fn agent_session_folder_trust(project: String) -> Result<FolderTrust, String> {
    let folder = project_folder(&project)?;
    let trust = TrustStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || trust.folder_trust(&folder))
        .await
        .map_err(|e| format!("could not check the folder: {}", e))?
}

/// Trust `project`'s folder for agent sessions on this machine.
/// `fingerprint` is the one `agent_session_folder_trust` returned.
#[tauri::command]
pub async fn agent_session_trust_folder(project: String, fingerprint: String) -> Result<(), String> {
    let folder = project_folder(&project)?;
    let trust = TrustStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || trust.trust(&folder, &fingerprint))
        .await
        .map_err(|e| format!("could not trust the folder: {}", e))?
}

#[tauri::command]
pub fn agent_session_prompt(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    text: String,
) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::Prompt(text))
}

#[tauri::command]
pub fn agent_session_cancel(sessions: State<'_, SessionRegistry>, session_id: String) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::Cancel)
}

#[tauri::command]
pub fn agent_session_respond_permission(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    request_id: String,
    option_id: String,
) -> Result<(), String> {
    sessions.send(
        &session_id,
        SessionCommand::RespondPermission {
            request_id,
            option_id,
        },
    )
}

/// End a session. Its `exited` event follows once the CLI has stopped.
#[tauri::command]
pub fn agent_session_stop(sessions: State<'_, SessionRegistry>, session_id: String) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::Stop)
}

/// End every session. The panel calls this when it opens, so a session
/// whose page was reloaded or closed mid-start does not keep running.
#[tauri::command]
pub fn agent_session_stop_all(sessions: State<'_, SessionRegistry>) {
    sessions.stop_all();
}
