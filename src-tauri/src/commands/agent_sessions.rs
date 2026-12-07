// ── Agent session commands ───────────────────────────────────────────────────
//
// Thin wrappers over `crate::agent_sessions`. Every session event reaches the
// frontend as one `agent-session-event` with `{ sessionId, seq, event }`, and
// is saved to the session's transcript first.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::registry::{self, Emit, SessionRegistry};
use crate::agent_sessions::session::SessionCommand;
use crate::agent_sessions::setup::{self, AgentSetup};
use crate::agent_sessions::transcript::{Recorder, SavedEvent, SessionRecord, TranscriptStore};
use crate::agent_sessions::trust::{FolderTrust, TrustStore};
use crate::agent_sessions::AgentKind;

const SESSION_EVENT: &str = "agent-session-event";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SessionEventPayload<'a> {
    session_id: &'a str,
    seq: u64,
    event: SessionEvent,
}

/// A saved session and whether it is running now.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    #[serde(flatten)]
    record: SessionRecord,
    running: bool,
}

/// Whether each supported agent CLI is installed, new enough and signed
/// in, with the command that fixes it when not.
#[tauri::command]
pub async fn agent_session_list_agents() -> Result<Vec<AgentSetup>, String> {
    tauri::async_runtime::spawn_blocking(|| AgentKind::ALL.iter().map(|k| setup::check_agent(*k)).collect())
        .await
        .map_err(|e| format!("could not check the agent CLIs: {}", e))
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

/// Start a session of `agent` in `project`'s folder and return its id.
#[tauri::command]
pub async fn agent_session_start(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    project: String,
    agent: String,
) -> Result<String, String> {
    let kind = AgentKind::parse(&agent)?;
    let folder = project_folder(&project)?;
    let id = uuid::Uuid::new_v4().to_string();
    let record = SessionRecord::new(
        &id,
        kind,
        &project,
        &folder.to_string_lossy(),
        &chrono::Utc::now().to_rfc3339(),
    );
    launch(app, &sessions, record, None).await?;
    Ok(id)
}

/// Continue a saved session that is not running, in the same transcript.
#[tauri::command]
pub async fn agent_session_resume(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    session_id: String,
) -> Result<(), String> {
    let store = TranscriptStore::default_location()?;
    let record = store.load_record(&session_id)?;
    let resume = record
        .agent_session_id
        .clone()
        .ok_or("This session ended before the agent started, so there is nothing to resume")?;
    launch(app, &sessions, record, Some(resume)).await
}

/// Check, start and record a session. `resume` is the CLI's own session
/// or thread id to continue.
async fn launch(
    app: AppHandle,
    sessions: &SessionRegistry,
    record: SessionRecord,
    resume: Option<String>,
) -> Result<(), String> {
    if sessions.is_running(&record.id) {
        return Err("This session is already running".into());
    }
    let store = TranscriptStore::default_location()?;
    let trust = TrustStore::default_location()?;
    let kind = record.agent;
    let id = record.id.clone();
    // Checks the folder's trust and the CLI, then saves the record, so a
    // refused start leaves nothing behind.
    let (spec, recorder) = tauri::async_runtime::spawn_blocking(move || {
        let spec = registry::prepare_launch(kind, Path::new(&record.folder), &trust, resume.as_deref())?;
        let last_seq = store.last_seq(&record.id)?;
        store.save_record(&record)?;
        Ok::<_, String>((spec, Recorder::new(store, record, last_seq)))
    })
    .await
    .map_err(|e| format!("could not prepare the agent: {}", e))??;
    let emit: Emit = Arc::new(move |session_id: &str, seq: u64, event: SessionEvent| {
        if let Err(e) = app.emit(SESSION_EVENT, SessionEventPayload { session_id, seq, event }) {
            eprintln!("[automatic] could not send an agent session event: {}", e);
        }
    });
    sessions.start(kind, &spec, &id, registry::recording_sink(Arc::new(recorder), emit))
}

/// Every saved session, most recently used first, and whether each is
/// running now.
#[tauri::command]
pub async fn agent_session_list(sessions: State<'_, SessionRegistry>) -> Result<Vec<SessionSummary>, String> {
    let running = sessions.running();
    let store = TranscriptStore::default_location()?;
    let records = tauri::async_runtime::spawn_blocking(move || store.list_records())
        .await
        .map_err(|e| format!("could not list the sessions: {}", e))??;
    Ok(records
        .into_iter()
        .map(|record| SessionSummary {
            running: running.contains(&record.id),
            record,
        })
        .collect())
}

/// A session's saved events, in order. A page reattaching to a running
/// session reads these, then applies live events with a higher `seq`.
#[tauri::command]
pub async fn agent_session_transcript(session_id: String) -> Result<Vec<SavedEvent>, String> {
    let store = TranscriptStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || store.read_events(&session_id))
        .await
        .map_err(|e| format!("could not read the session: {}", e))?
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
/// The transcript stays, so the session can be resumed.
#[tauri::command]
pub fn agent_session_stop(sessions: State<'_, SessionRegistry>, session_id: String) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::Stop)
}
