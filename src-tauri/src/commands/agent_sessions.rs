// ── Agent session commands ───────────────────────────────────────────────────
//
// Thin wrappers over `crate::agent_sessions`. Every session event reaches the
// frontend as one `agent-session-event` with `{ sessionId, seq, event }`, and
// is saved to the session's transcript first.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::agent_sessions::attachments::{self, OfferedFiles};
use crate::agent_sessions::choice::{self, ModelChoice, ModelOption};
use crate::agent_sessions::defaults;
use crate::agent_sessions::activity::{Attention, SessionActivity};
use crate::agent_sessions::events::{Answers, SessionEvent};
use crate::agent_sessions::handover::{handover_text, HANDOVER_LIMIT};
use crate::agent_sessions::mode::PermissionMode;
use crate::agent_sessions::model_list;
use crate::agent_sessions::notice::{notice_for, Notice};
use crate::agent_sessions::registry::{self, AttentionSink, Emit, SessionRegistry};
use crate::agent_sessions::restart;
use crate::agent_sessions::session::SessionCommand;
use crate::agent_sessions::setup::{self, AgentSetup};
use crate::agent_sessions::transcript::{self, Recorder, SavedEvent, SessionRecord, TranscriptStore};
use crate::agent_sessions::trust::{FolderTrust, TrustStore};
use crate::agent_sessions::AgentKind;
use crate::orchestrators::control::RunAccess;
use crate::orchestrators::{Hub, SessionOrigin};
use crate::sync::{CreatedWorktree, SessionRepositories};

const SESSION_EVENT: &str = "agent-session-event";

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SessionEventPayload<'a> {
    session_id: &'a str,
    seq: u64,
    event: SessionEvent,
}

/// A saved session, whether it is running now, and what it is doing.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    #[serde(flatten)]
    record: SessionRecord,
    running: bool,
    /// What a running session is doing. `None` when it is not running.
    activity: Option<SessionActivity>,
    /// When `activity` last changed, as RFC 3339.
    activity_since: Option<String>,
}

impl SessionSummary {
    /// `record`, with what it is doing when it runs.
    pub(crate) fn new(record: SessionRecord, activity: Option<registry::LiveActivity>) -> Self {
        Self {
            running: activity.is_some(),
            activity: activity.as_ref().map(|a| a.state),
            activity_since: activity.map(|a| a.since),
            record,
        }
    }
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
pub(crate) fn project_folder(project: &str) -> Result<PathBuf, String> {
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

/// A worktree made for a session, and whether a session may start there.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionWorktree {
    #[serde(flatten)]
    created: CreatedWorktree,
    /// The worktree's trust. It is trusted already when the project folder
    /// is trusted and the worktree's agent settings add nothing to it.
    trust: FolderTrust,
}

/// Which repositories a session worktree of `project` can be made from:
/// the project folder itself, or the repositories inside it when the folder
/// is not one.
#[tauri::command]
pub async fn agent_session_worktree_repositories(project: String) -> Result<SessionRepositories, String> {
    let folder = project_folder(&project)?;
    tauri::async_runtime::spawn_blocking(move || crate::sync::session_repositories(&folder))
        .await
        .map_err(|e| format!("could not list the repositories: {}", e))?
}

/// Create a git worktree for a session to start in, on the new branch
/// `branch`. It is made from `project`'s folder, or from `repository`, a
/// name `agent_session_worktree_repositories` listed, when the folder is not
/// a repository. The project's agent config is copied in. The worktree is
/// trusted without asking only when its settings add nothing to a trusted
/// project folder's; otherwise `trust` is what the user must review.
#[tauri::command]
pub async fn agent_session_create_worktree(
    project: String,
    branch: String,
    repository: Option<String>,
) -> Result<SessionWorktree, String> {
    let folder = project_folder(&project)?;
    let trust = TrustStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let raw = crate::core::read_project(&project)?;
        let parsed: crate::core::Project =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid project data for '{}': {}", project, e))?;
        let created = crate::sync::create_session_worktree(&parsed, repository.as_deref(), &branch)?;
        let worktree = PathBuf::from(&created.folder);
        trust.trust_matching_worktree(&folder, &worktree)?;
        let trust = trust.folder_trust(&worktree)?;
        Ok(SessionWorktree { created, trust })
    })
    .await
    .map_err(|e| format!("could not create the worktree: {}", e))?
}

/// Trust a worktree of `project`'s folder for agent sessions on this
/// machine. `fingerprint` is the one `agent_session_create_worktree`
/// returned.
#[tauri::command]
pub async fn agent_session_trust_worktree(project: String, worktree: String, fingerprint: String) -> Result<(), String> {
    let main = project_folder(&project)?;
    let trust = TrustStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let folder = worktree_of(&main, Path::new(&worktree))?;
        trust.trust(&folder, &fingerprint)
    })
    .await
    .map_err(|e| format!("could not trust the worktree: {}", e))?
}

/// `worktree` as a canonical path, if it is a linked git worktree whose
/// main checkout is `project_dir`, or a session worktree of a repository
/// inside `project_dir`. Keeps the GUI from starting a session in, or
/// trusting, a folder outside the project it named. Blocks.
pub(crate) fn worktree_of(project_dir: &Path, worktree: &Path) -> Result<PathBuf, String> {
    let canonical = |p: &Path| {
        std::fs::canonicalize(p).map_err(|e| format!("Could not find the folder {}: {}", p.display(), e))
    };
    let folder = canonical(worktree)?;
    let main = canonical(&crate::sync::main_checkout_of(&folder)?)?;
    let project_dir = canonical(project_dir)?;
    if main != project_dir && !crate::core::is_nested_session_worktree(&project_dir, &folder) {
        return Err(format!("{} is not a worktree of this project", folder.display()));
    }
    Ok(folder)
}

/// The worktree a session starts in, as `agent_session_create_worktree`
/// returned it.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartWorktree {
    folder: String,
    branch: String,
}

/// Codex's model list, kept after the first successful read until the
/// app restarts. A failed read is not kept, so the next call tries again.
static CODEX_MODELS: Mutex<Option<Vec<ModelOption>>> = Mutex::new(None);

/// The models a session of `agent` can choose, with the effort levels each
/// accepts. Codex is asked once per app run; Claude Code's list is fixed.
#[tauri::command]
pub async fn agent_session_models(agent: String) -> Result<Vec<ModelOption>, String> {
    match AgentKind::parse(&agent)? {
        AgentKind::Claude => Ok(choice::claude_models()),
        AgentKind::Codex => {
            if let Some(models) = CODEX_MODELS.lock().unwrap().clone() {
                return Ok(models);
            }
            let program = tauri::async_runtime::spawn_blocking(|| setup::ready_program(AgentKind::Codex))
                .await
                .map_err(|e| format!("could not find Codex: {}", e))??;
            let models = model_list::read_codex_models(program).await?;
            *CODEX_MODELS.lock().unwrap() = Some(models.clone());
            Ok(models)
        }
    }
}

/// The model and effort `agent`'s CLI picks in `project`'s folder when a
/// session chooses none, as far as its settings say. Both are `None` when
/// the settings name nothing. Codex reports its defaults in
/// `agent_session_models`, so it always gets `None` here.
#[tauri::command]
pub async fn agent_session_default_choice(project: String, agent: String) -> Result<ModelChoice, String> {
    match AgentKind::parse(&agent)? {
        AgentKind::Codex => Ok(ModelChoice::default()),
        AgentKind::Claude => {
            let folder = project_folder(&project)?;
            let home = crate::core::home_dir()?;
            tauri::async_runtime::spawn_blocking(move || defaults::read_claude_defaults(&home, &folder))
                .await
                .map_err(|e| format!("could not read Claude's settings: {}", e))
        }
    }
}

/// Start a session of `agent` in `project`'s folder and return its id.
/// `model` and `effort` are optional; `None` keeps the CLI's own setting.
/// `permission_mode` is how much the agent asks before it acts.
/// `worktree`, when given, is a worktree of the project to run in instead
/// of the project folder, from `agent_session_create_worktree`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn agent_session_start(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    project: String,
    agent: String,
    model: Option<String>,
    effort: Option<String>,
    permission_mode: PermissionMode,
    worktree: Option<StartWorktree>,
) -> Result<String, String> {
    let kind = AgentKind::parse(&agent)?;
    let choice = ModelChoice { model, effort };
    choice.check(kind)?;
    let project_dir = project_folder(&project)?;
    let (folder, worktree_branch, worktrees_at_start) = match worktree {
        Some(w) => {
            let folder = tauri::async_runtime::spawn_blocking(move || worktree_of(&project_dir, Path::new(&w.folder)))
                .await
                .map_err(|e| format!("could not check the worktree: {}", e))??;
            (folder, Some(w.branch), None)
        }
        None => {
            // The Next Step bar finds a worktree the agent makes by what is
            // missing from this list.
            let dir = project_dir.clone();
            let at_start = tauri::async_runtime::spawn_blocking(move || crate::agent_sessions::next_step::worktrees_now(&dir))
                .await
                .map_err(|e| format!("could not list the project's worktrees: {}", e))?;
            (project_dir, None, Some(at_start))
        }
    };
    let id = uuid::Uuid::new_v4().to_string();
    let mut record = SessionRecord::new(
        &id,
        kind,
        &project,
        &folder.to_string_lossy(),
        &choice,
        permission_mode,
        &chrono::Utc::now().to_rfc3339(),
    );
    record.worktree_branch = worktree_branch;
    record.worktrees_at_start = worktrees_at_start;
    launch(&app, &sessions, record, None, Vec::new()).await?;
    Ok(id)
}

/// Continue a saved session that is not running, in the same transcript,
/// with the model and effort it started with and the permission mode it
/// last ran in.
#[tauri::command]
pub async fn agent_session_resume(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    session_id: String,
) -> Result<(), String> {
    let store = TranscriptStore::default_location()?;
    let record = store.load_record(&session_id)?;
    refuse_orchestrator_run(&record)?;
    let resume = record
        .agent_session_id
        .clone()
        .ok_or("This session ended before the agent started, so there is nothing to resume")?;
    let mut notices = vec![SessionEvent::Resumed];
    notices.extend(restore_removed_worktree(&record).await?);
    launch(&app, &sessions, record, Some(resume), notices).await
}

/// Make `record`'s worktree again if Automatic made it for the session and
/// it has since been removed, so the session can resume where it ran.
/// Returns the event that tells the user, or `None` when nothing was
/// missing. Re-trusts the new worktree when it adds no settings to the
/// trusted project folder, as for a newly made worktree.
async fn restore_removed_worktree(record: &SessionRecord) -> Result<Option<SessionEvent>, String> {
    let Some(branch) = record.worktree_branch.clone() else {
        return Ok(None);
    };
    let folder = PathBuf::from(&record.folder);
    if path_taken(&folder) {
        return Ok(None);
    }
    let project = record.project.clone();
    let project_dir = project_folder(&project)?;
    let trust = TrustStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let raw = crate::core::read_project(&project)?;
        let parsed: crate::core::Project =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid project data for '{}': {}", project, e))?;
        let restored = crate::sync::restore_session_worktree(&parsed, &folder, &branch)
            .map_err(|e| format!("Could not make this session's removed worktree again: {}", e))?;
        trust.trust_matching_worktree(&project_dir, &folder)?;
        Ok(Some(SessionEvent::WorktreeRestored {
            branch,
            branch_recreated: restored.branch_recreated,
            warnings: restored.warnings,
        }))
    })
    .await
    .map_err(|e| format!("could not restore the worktree: {}", e))?
}

/// Whether anything, even a broken link, is at `path`.
fn path_taken(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// How long a switch waits for the old agent to stop.
const SWITCH_STOP_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Move a running session to another agent CLI, with the model and effort
/// in `model` and `effort`. The permission mode carries over. The new CLI
/// starts fresh in the same folder and transcript; the user's next message
/// carries the conversation so far to it.
///
/// Refused while a turn runs or a request waits for the user. The new
/// agent is checked before the old one stops, so a refused switch leaves
/// the session as it was.
#[tauri::command]
pub async fn agent_session_switch_agent(
    app: AppHandle,
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    agent: String,
    model: Option<String>,
    effort: Option<String>,
) -> Result<(), String> {
    let kind = AgentKind::parse(&agent)?;
    let choice = ModelChoice { model, effort };
    choice.check(kind)?;
    match sessions.activity(&session_id) {
        Some(SessionActivity::Waiting) => {}
        Some(_) => return Err("Wait for the agent to finish, or stop it, before switching".into()),
        None => return Err("Only a running session can switch agent".into()),
    }
    let store = TranscriptStore::default_location()?;
    let old = store.load_record(&session_id)?;
    refuse_orchestrator_run(&old)?;
    if old.agent == kind {
        return Err(format!("This session already uses {}", kind.label()));
    }
    let record = switched_record(&old, kind, &choice);
    // The same checks the launch makes, before anything stops.
    let check = record.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let trust = TrustStore::default_location()?;
        registry::prepare_launch(kind, Path::new(&check.folder), &trust, None, &check.choice(), check.permission_mode)
    })
    .await
    .map_err(|e| format!("could not check the agent: {}", e))??;

    sessions.stop_and_wait(&session_id, SWITCH_STOP_LIMIT).await?;
    let changed = SessionEvent::AgentChanged { agent: kind, model: choice.model, effort: choice.effort };
    launch(&app, &sessions, record, None, vec![changed]).await
}

/// Refuse to resume or switch an orchestrator run. A run only works with the
/// token it started with, which ended with it; the orchestrator starts a
/// fresh run when it is next woken.
fn refuse_orchestrator_run(record: &SessionRecord) -> Result<(), String> {
    if record.orchestrator_run.is_some() {
        return Err("An orchestrator run cannot be resumed. Send the orchestrator a message to start a new run.".into());
    }
    Ok(())
}

/// `old` moved to `kind`: a new CLI session, the new choice, and the
/// conversation still to hand over.
fn switched_record(old: &SessionRecord, kind: AgentKind, choice: &ModelChoice) -> SessionRecord {
    SessionRecord {
        agent: kind,
        agent_session_id: None,
        model: choice.model.clone(),
        effort: choice.effort.clone(),
        handover_pending: true,
        ..old.clone()
    }
}

/// The conversation to send ahead of `session_id`'s next message, if the
/// session switched agent since its last one.
fn pending_handover(store: &TranscriptStore, session_id: &str) -> Result<Option<String>, String> {
    if !store.load_record(session_id)?.handover_pending {
        return Ok(None);
    }
    Ok(handover_text(&store.read_events(session_id)?, HANDOVER_LIMIT))
}

/// Resume every session that was running when the app last quit or
/// crashed. Runs once at startup. A session that cannot resume is ended,
/// with the reason saved in its transcript.
pub async fn resume_live_sessions(app: AppHandle) {
    let store = match TranscriptStore::default_location() {
        Ok(store) => store,
        Err(e) => {
            eprintln!("[automatic] could not resume agent sessions: {}", e);
            return;
        }
    };
    let list_store = store.clone();
    let listed = tauri::async_runtime::spawn_blocking(move || list_store.list_records()).await;
    let records = match listed.map_err(|e| e.to_string()).and_then(|r| r) {
        Ok(records) => records,
        Err(e) => {
            eprintln!("[automatic] could not resume agent sessions: {}", e);
            return;
        }
    };
    let sessions = app.state::<SessionRegistry>();
    for record in records.into_iter().filter(|r| r.live) {
        let id = record.id.clone();
        // A run's token died with the app. End it; the next event starts a
        // fresh run from the ledger.
        if record.orchestrator_run.is_some() {
            let store = store.clone();
            let ended = tauri::async_runtime::spawn_blocking(move || end_run_record(&store, record)).await;
            if let Err(e) = ended.map_err(|e| e.to_string()).and_then(|r| r) {
                eprintln!("[automatic] could not end orchestrator run {}: {}", id, e);
            }
            continue;
        }
        let interrupted_turn = turn_was_open(&store, &id).await;
        let notice = SessionEvent::ResumedAfterRestart { interrupted_turn };
        let result = match record.agent_session_id.clone() {
            // Resume makes a removed worktree again. At startup it is left
            // alone, since it was most likely removed on purpose.
            Some(_) if record.worktree_branch.is_some() && !path_taken(Path::new(&record.folder)) => Err(format!(
                "its worktree {} was removed. Resume the session to make the worktree again",
                record.folder
            )),
            Some(resume) => launch(&app, &sessions, record.clone(), Some(resume), vec![notice]).await,
            None => Err("The session ended before the agent started, so it could not resume".into()),
        };
        if let Err(message) = result {
            eprintln!("[automatic] could not resume agent session {}: {}", id, message);
            let store = store.clone();
            let saved = tauri::async_runtime::spawn_blocking(move || end_unresumable(&store, record, &message)).await;
            if let Err(e) = saved.map_err(|e| e.to_string()).and_then(|r| r) {
                eprintln!("[automatic] could not end agent session {}: {}", id, e);
            }
        }
    }
}

/// Whether session `id` was mid-turn when the app quit. A transcript that
/// cannot be read counts as not mid-turn: the session still resumes, and
/// only the offer to restart the turn is lost.
async fn turn_was_open(store: &TranscriptStore, id: &str) -> bool {
    let store = store.clone();
    let session = id.to_string();
    let read = tauri::async_runtime::spawn_blocking(move || store.read_events(&session)).await;
    match read.map_err(|e| e.to_string()).and_then(|r| r) {
        Ok(events) => restart::open_prompt(&events).is_some(),
        Err(e) => {
            eprintln!("[automatic] could not read agent session {} to check for an open turn: {}", id, e);
            false
        }
    }
}

/// End an orchestrator run that was live when the app quit. Blocks.
fn end_run_record(store: &TranscriptStore, record: SessionRecord) -> Result<(), String> {
    let last_seq = store.last_seq(&record.id)?;
    let recorder = Recorder::new(store.clone(), record, last_seq);
    recorder.record(&SessionEvent::Exited { code: None, requested: true });
    Ok(())
}

/// Save why a live session could not resume, and end it, so it shows as
/// ended and is not tried again at the next start. Blocks.
fn end_unresumable(store: &TranscriptStore, record: SessionRecord, message: &str) -> Result<(), String> {
    let last_seq = store.last_seq(&record.id)?;
    let recorder = Recorder::new(store.clone(), record, last_seq);
    recorder.record(&SessionEvent::Error {
        message: format!("Automatic could not resume this session after it restarted: {}", message),
    });
    // A requested `exited` clears the record's live flag.
    recorder.record(&SessionEvent::Exited { code: None, requested: true });
    Ok(())
}

/// Check, start and record a session. `resume` is the CLI's own session
/// or thread id to continue. `notice`, if any, is recorded once the CLI
/// has started. The record is saved as live.
pub(crate) async fn launch(
    app: &AppHandle,
    sessions: &SessionRegistry,
    record: SessionRecord,
    resume: Option<String>,
    notices: Vec<SessionEvent>,
) -> Result<(), String> {
    launch_with(app, sessions, record, resume, notices, None).await
}

/// Start an orchestrator run: a session in the orchestrator's own folder
/// with the orchestrator tools on `access` and the library MCP servers
/// `mcp_servers`. `record.orchestrator_run` must be set.
pub(crate) async fn launch_run(
    app: &AppHandle,
    sessions: &SessionRegistry,
    record: SessionRecord,
    access: RunAccess,
    mcp_servers: Vec<String>,
) -> Result<(), String> {
    if record.orchestrator_run.is_none() {
        return Err("Only an orchestrator run gets the orchestrator tools".into());
    }
    launch_with(app, sessions, record, None, Vec::new(), Some((access, mcp_servers))).await
}

/// [`launch`], with the orchestrator tools when `access` is given.
async fn launch_with(
    app: &AppHandle,
    sessions: &SessionRegistry,
    record: SessionRecord,
    resume: Option<String>,
    notices: Vec<SessionEvent>,
    run: Option<(RunAccess, Vec<String>)>,
) -> Result<(), String> {
    let record = SessionRecord { live: true, ..record };
    if sessions.is_running(&record.id) {
        return Err("This session is already running".into());
    }
    let store = TranscriptStore::default_location()?;
    let trust = TrustStore::default_location()?;
    let kind = record.agent;
    let id = record.id.clone();
    // Checks the folder's trust and the CLI, then saves the record, so a
    // refused start leaves nothing behind.
    let saved = record.clone();
    let saved_store = store.clone();
    let (spec, recorder) = tauri::async_runtime::spawn_blocking(move || {
        let spec = match &run {
            Some((access, servers)) => {
                crate::orchestrators::run_launch_spec(kind, Path::new(&record.folder), &record.choice(), access, servers, &record.id)?
            }
            None => registry::prepare_launch(kind, Path::new(&record.folder), &trust, resume.as_deref(), &record.choice(), record.permission_mode)?,
        };
        let last_seq = store.last_seq(&record.id)?;
        store.save_record(&record)?;
        Ok::<_, String>((spec, Recorder::new(store, record, last_seq)))
    })
    .await
    .map_err(|e| format!("could not prepare the agent: {}", e))??;
    let on_attention = attention_notifier(app);
    let emitter = app.clone();
    let emit: Emit = Arc::new(move |session_id: &str, seq: u64, event: SessionEvent| {
        if let Err(e) = emitter.emit(SESSION_EVENT, SessionEventPayload { session_id, seq, event }) {
            eprintln!("[automatic] could not send an agent session event: {}", e);
        }
    });
    let recorded = registry::recording_sink(Arc::new(recorder), emit);
    let sink = observed_sink(app.clone(), &saved, Arc::clone(&recorded));
    if let Err(e) = sessions.start(kind, &spec, &id, Arc::clone(&sink), on_attention) {
        // Another start of this session won the race. It is running, so
        // its record must stay live.
        if sessions.is_running(&id) {
            return Err(e);
        }
        // The record was saved as live. Save it back as not live, so the
        // next app start does not try a session that never ran.
        let not_live = SessionRecord { live: false, ..saved };
        if let Err(save) = tauri::async_runtime::spawn_blocking(move || saved_store.save_record(&not_live))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r)
        {
            eprintln!("[automatic] could not save agent session {}: {}", id, save);
        }
        return Err(e);
    }
    app.state::<Hub>().register_sink(&id, recorded);
    for notice in notices {
        sink(&id, notice);
    }
    Ok(())
}

/// A sink that passes each event to the orchestrators, then to `sink`. A
/// run's events tell the router how the run is doing; a worker's events may
/// wake an orchestrator whose scope holds it.
fn observed_sink(app: AppHandle, record: &SessionRecord, sink: registry::EventSink) -> registry::EventSink {
    let origin = SessionOrigin {
        session_id: record.id.clone(),
        project: record.project.clone(),
        run_of: record.orchestrator_run.clone(),
        started_by: record.orchestrator_id.clone(),
        agent: record.agent,
    };
    Arc::new(move |session_id: &str, event: SessionEvent| {
        app.state::<Hub>().observe(&origin, &event);
        sink(session_id, event);
    })
}

/// An [`AttentionSink`] that shows a system notification when a session
/// starts to wait for the user. It stays quiet when the user turned
/// notifications off, or when Automatic's window has focus.
fn attention_notifier(app: &AppHandle) -> AttentionSink {
    let app = app.clone();
    Arc::new(move |session_id: &str, attention: Attention| {
        let app = app.clone();
        let session_id = session_id.to_string();
        // Reads settings and the session record, so keep it off the
        // session's own task.
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = notify_attention(&app, &session_id, attention) {
                eprintln!("[automatic] could not notify about agent session {}: {}", session_id, e);
            }
        });
    })
}

/// Show the notification for `attention` in session `session_id`, unless
/// the user turned notifications off or is looking at Automatic.
fn notify_attention(app: &AppHandle, session_id: &str, attention: Attention) -> Result<(), String> {
    if !crate::core::read_settings()?.session_notifications_enabled {
        return Ok(());
    }
    if main_window_focused(app)? {
        return Ok(());
    }
    let record = TranscriptStore::default_location()?.load_record(session_id)?;
    let Notice { title, body } = notice_for(
        attention,
        record.agent,
        &project_label(&record),
        record.worktree_branch.as_deref(),
    );
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| format!("the system refused the notification: {}", e))
}

/// Whether the main window has focus. A missing window counts as not
/// focused, so a notification still reaches the user.
pub(crate) fn main_window_focused(app: &AppHandle) -> Result<bool, String> {
    match app.get_webview_window("main") {
        Some(window) => window
            .is_focused()
            .map_err(|e| format!("could not tell whether the window has focus: {}", e)),
        None => Ok(false),
    }
}

/// The project's name for a notification. A session whose project is no
/// longer registered, or whose registry cannot be read, is named by its
/// folder instead, since the notification must still say where it is.
fn project_label(record: &SessionRecord) -> String {
    match crate::core::resolve_registry_entry(&record.project) {
        Ok(Some(entry)) => return entry.name,
        Ok(None) => {}
        Err(e) => eprintln!("[automatic] could not read the project registry for a notification: {}", e),
    }
    Path::new(&record.folder)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| record.folder.clone())
}

/// Every saved session, most recently used first, and whether each is
/// running now.
#[tauri::command]
pub async fn agent_session_list(sessions: State<'_, SessionRegistry>) -> Result<Vec<SessionSummary>, String> {
    let mut live = sessions.activities();
    let store = TranscriptStore::default_location()?;
    let records = tauri::async_runtime::spawn_blocking(move || store.list_records())
        .await
        .map_err(|e| format!("could not list the sessions: {}", e))??;
    Ok(records
        .into_iter()
        // Runs show in their orchestrator's view, not in the session list.
        .filter(|record| record.orchestrator_run.is_none())
        .map(|record| {
            let activity = live.remove(&record.id);
            SessionSummary::new(record, activity)
        })
        .collect())
}

/// How long archiving or deleting waits for a running session to stop.
const STOP_BEFORE_CHANGE_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Stops a running session and waits until it has ended. Changing its
/// transcript while the CLI runs would pull the file out from under it, so
/// archive and delete end the session first. A session that is not running
/// returns at once.
async fn stop_before_change(sessions: &SessionRegistry, session_id: &str) -> Result<(), String> {
    sessions
        .stop_and_wait(session_id, STOP_BEFORE_CHANGE_LIMIT)
        .await
        .map_err(|e| format!("Could not end the session before changing it: {}", e))
}

/// Hide a saved session from the list, or show it again. Its transcript is
/// kept either way. Archiving ends a running session first. Unarchiving a
/// running one is refused: the live session writes its own copy of the
/// record back, which would undo the change.
#[tauri::command]
pub async fn agent_session_set_archived(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    archived: bool,
) -> Result<(), String> {
    set_archived(&sessions, session_id, archived).await
}

/// Archive a session or bring it back. See [`agent_session_set_archived`].
pub(crate) async fn set_archived(sessions: &SessionRegistry, session_id: String, archived: bool) -> Result<(), String> {
    if archived {
        stop_before_change(sessions, &session_id).await?;
    } else if sessions.is_running(&session_id) {
        return Err("End the session before you unarchive it".into());
    }
    let store = TranscriptStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let record = store.load_record(&session_id)?;
        // A CLI that ended by itself leaves its record live, to resume at
        // the next start. An archived session must not resume.
        let live = record.live && !archived;
        store.save_record(&SessionRecord { archived, live, ..record })
    })
    .await
    .map_err(|e| format!("could not change the session: {}", e))?
}

/// Put a saved session On hold, or take it off hold. Holding ends a running
/// session first, as archiving does, so the live session cannot write its
/// copy of the record back over the change. Taking a running session off
/// hold is refused for the same reason. A message or a Resume also takes a
/// session off hold, in the transcript code.
#[tauri::command]
pub async fn agent_session_set_on_hold(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    on_hold: bool,
) -> Result<(), String> {
    set_on_hold(&sessions, session_id, on_hold, None).await
}

/// Put a session on hold or take it off hold. See
/// [`agent_session_set_on_hold`]. `by` is the orchestrator placing the
/// hold, or `None` for the user.
pub(crate) async fn set_on_hold(sessions: &SessionRegistry, session_id: String, on_hold: bool, by: Option<String>) -> Result<(), String> {
    if on_hold {
        stop_before_change(sessions, &session_id).await?;
    } else if sessions.is_running(&session_id) {
        return Err("End the session before you take it off hold".into());
    }
    let store = TranscriptStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let record = store.load_record(&session_id)?;
        // A held session must not start again at the next app start, so it
        // is not left live.
        let live = record.live && !on_hold;
        let held_by = if on_hold { by } else { None };
        store.save_record(&SessionRecord { on_hold, live, held_by, ..record })
    })
    .await
    .map_err(|e| format!("could not change the session: {}", e))?
}

/// How long renaming waits for a running session to take the new title.
const RENAME_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Give a saved session a title of the user's choosing. A running session
/// is not stopped: it records the title itself, since it writes its own
/// copy of the record back. A session that is not running has its record
/// saved here. Later messages keep the chosen title.
#[tauri::command]
pub async fn agent_session_rename(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    title: String,
) -> Result<(), String> {
    let title = transcript::chosen_title(&title)?;
    if sessions.rename(&session_id, &title, RENAME_LIMIT).await? {
        return Ok(());
    }
    let store = TranscriptStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let record = store.load_record(&session_id)?;
        store.save_record(&SessionRecord { title: Some(title), ..record })
    })
    .await
    .map_err(|e| format!("could not rename the session: {}", e))?
}

/// Delete a saved session: its attachment copies, its transcript and its
/// record, in that order, so a failure leaves it listed to try again. A
/// running session is ended first. The agent's own history for the session
/// (Claude Code or Codex files) is not touched.
#[tauri::command]
pub async fn agent_session_delete(sessions: State<'_, SessionRegistry>, session_id: String) -> Result<(), String> {
    stop_before_change(&sessions, &session_id).await?;
    let store = TranscriptStore::default_location()?;
    let attachments_root = attachments::default_root()?;
    tauri::async_runtime::spawn_blocking(move || {
        attachments::remove_session(&attachments_root, &session_id)?;
        store.delete(&session_id)
    })
    .await
    .map_err(|e| format!("could not delete the session: {}", e))?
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

/// What became of a message the session did not refuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PromptStatus {
    /// The session took the message.
    Sent,
    /// The session did not answer in time. It may still take the message.
    Pending,
}

/// How long a send waits for the session to take the message. The session
/// handles commands at once unless a write to the agent is stuck, which
/// itself times out after 10 seconds.
const PROMPT_REPLY_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Send the user's message. After a switch of agent, the first message
/// also carries the conversation so far. `attachments` are the absolute
/// paths of files the user attached, each dropped on the window or
/// picked with [`agent_session_pick_files`]. Each is copied into the
/// session's attachments folder first, and the agent gets the copies.
/// Fails, with no copies left behind, when the session does not take the
/// message. Returns [`PromptStatus::Pending`] when the session has not
/// answered in time: the message may still arrive, so it must not be
/// offered for sending again.
#[tauri::command]
pub async fn agent_session_prompt(
    sessions: State<'_, SessionRegistry>,
    offered: State<'_, OfferedFiles>,
    session_id: String,
    text: String,
    attachments: Vec<String>,
) -> Result<PromptStatus, String> {
    if text.trim().is_empty() {
        return Err("The message is empty".into());
    }
    offered.check(&attachments)?;
    let project_docs = offered.project_doc_roots(&attachments);
    // Checked before copying, so a stopped session leaves no copies behind.
    if !sessions.is_running(&session_id) {
        return Err(format!("No running session '{}'", session_id));
    }
    let store = TranscriptStore::default_location()?;
    let root = attachments::default_root()?;
    let id = session_id.clone();
    // A long transcript and the file copies are read off the main thread.
    let (handover, attachments) = tauri::async_runtime::spawn_blocking(move || {
        let handover = pending_handover(&store, &id)?;
        // A folder on a rail file's path may have changed since the offer.
        attachments::recheck_project_docs(&project_docs)?;
        let attachments = attachments::copy_into_session(&root, &id, &attachments)?;
        Ok::<_, String>((handover, attachments))
    })
    .await
    .map_err(|e| format!("could not read the session: {}", e))??;

    let (reply, taken) = tokio::sync::oneshot::channel();
    let command = match handover {
        Some(context) => SessionCommand::PromptWithContext {
            text,
            context,
            attachments: attachments.clone(),
            reply: Some(reply),
        },
        None => SessionCommand::Prompt {
            text,
            attachments: attachments.clone(),
            reply: Some(reply),
        },
    };
    send_prompt(&sessions, &session_id, command, taken, &attachments).await
}

/// Send `command`, a message whose reply comes on `taken`, and wait for
/// the session to take it. `attachments` are the message's copies, deleted
/// when the message cannot reach the session.
pub(crate) async fn send_prompt(
    sessions: &SessionRegistry,
    session_id: &str,
    command: SessionCommand,
    taken: tokio::sync::oneshot::Receiver<Result<(), String>>,
    attachments: &[attachments::Attachment],
) -> Result<PromptStatus, String> {
    if let Err(e) = sessions.send(session_id, command) {
        attachments::remove_copies(attachments);
        return Err(e);
    }
    match tokio::time::timeout(PROMPT_REPLY_WAIT, taken).await {
        // A refused message has already had its copies removed.
        Ok(Ok(result)) => result.map(|()| PromptStatus::Sent),
        // The session ended without handling the message.
        Ok(Err(_)) => {
            attachments::remove_copies(attachments);
            Err("The session ended before it took the message".into())
        }
        // The session may still send it, so its copies stay.
        Err(_) => Ok(PromptStatus::Pending),
    }
}

/// Restart the turn that Automatic cut off when it quit, in a session it
/// resumed at startup. Sends the agent a message that quotes the user's
/// last one and asks it to carry on. Fails when there is no such turn,
/// for example because the user has sent a message since.
#[tauri::command]
pub async fn agent_session_restart_turn(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
) -> Result<PromptStatus, String> {
    if !sessions.is_running(&session_id) {
        return Err(format!("No running session '{}'", session_id));
    }
    let store = TranscriptStore::default_location()?;
    let id = session_id.clone();
    let (text, handover) = tauri::async_runtime::spawn_blocking(move || {
        let events = store.read_events(&id)?;
        let text = restart::restartable_prompt(&events)
            .map(|(text, files)| restart::restart_text(text, files))
            .ok_or_else(|| "There is no stopped turn to restart in this session".to_string())?;
        Ok::<_, String>((text, pending_handover(&store, &id)?))
    })
    .await
    .map_err(|e| format!("could not read the session: {}", e))??;

    let (reply, taken) = tokio::sync::oneshot::channel();
    let command = match handover {
        Some(context) => SessionCommand::PromptWithContext { text, context, attachments: Vec::new(), reply: Some(reply) },
        None => SessionCommand::Prompt { text, attachments: Vec::new(), reply: Some(reply) },
    };
    send_prompt(&sessions, &session_id, command, taken, &[]).await
}

/// Check that the files at `attachments` (absolute paths) can be attached,
/// without copying them. A new chat calls this before it starts a session,
/// so a bad file does not start an empty one.
#[tauri::command]
pub async fn agent_session_check_attachments(
    offered: State<'_, OfferedFiles>,
    attachments: Vec<String>,
) -> Result<(), String> {
    offered.check(&attachments)?;
    let project_docs = offered.project_doc_roots(&attachments);
    tauri::async_runtime::spawn_blocking(move || {
        attachments::recheck_project_docs(&project_docs)?;
        attachments::check_sources(&attachments)
    })
        .await
        .map_err(|e| format!("could not check the files: {}", e))?
}

/// Ask the user to pick files to attach. Returns their absolute paths, or
/// none when the user cancels. The paths count as offered, so a message
/// can attach them.
#[tauri::command]
pub async fn agent_session_pick_files(app: AppHandle, offered: State<'_, OfferedFiles>) -> Result<Vec<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_title("Attach files").pick_files(move |files| {
        // The command may have been dropped; nobody is left to tell.
        let _ = tx.send(files);
    });
    let picked = rx.await.map_err(|_| "The file picker closed without an answer".to_string())?;
    let paths = picked
        .unwrap_or_default()
        .into_iter()
        .map(|file| file.into_path().map_err(|e| format!("Could not read a picked file's path: {}", e)))
        .collect::<Result<Vec<_>, _>>()?;
    offered.offer(paths.iter().cloned());
    Ok(paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect())
}

/// Attach a file the session's project lists in `.automatic/docs.json`.
/// The page names the session, the project and the docs entry, never a
/// path: the entry is read and resolved here, and only a regular file inside
/// the project folder, reached without links, is offered. The send resolves
/// it again, in case a folder on its path changed. Returns the path to
/// attach to the next message.
#[tauri::command]
pub async fn agent_session_offer_project_doc(
    offered: State<'_, OfferedFiles>,
    session_id: String,
    project: String,
    doc_key: String,
) -> Result<String, String> {
    let store = TranscriptStore::default_location()?;
    let (path, project_root) = tauri::async_runtime::spawn_blocking(move || {
        let record = store.load_record(&session_id)?;
        crate::agent_sessions::rail::session_project_doc(&record, &project, &doc_key)
    })
    .await
    .map_err(|e| format!("could not attach the file: {}", e))??;
    offered.offer_project_doc(path.clone(), project_root);
    Ok(path.to_string_lossy().into_owned())
}

/// The git state of the worktree Automatic made for a session, looked up by
/// the session's saved record. `None` when git is not installed or the
/// folder is not a repository.
#[tauri::command]
pub async fn agent_session_worktree_git_activity(
    session_id: String,
) -> Result<Option<crate::core::git_activity::GitActivity>, String> {
    let store = TranscriptStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let record = store.load_record(&session_id)?;
        crate::agent_sessions::rail::session_worktree_git(&record)
    })
    .await
    .map_err(|e| format!("could not read the worktree's git history: {}", e))?
}

/// What a session's work needs next, for the Next Step bar: the git state
/// of its worktree, of a worktree the agent made, or of its folder. The
/// folder comes from the saved record, never from the page.
#[tauri::command]
pub async fn agent_session_next_step(
    session_id: String,
) -> Result<crate::agent_sessions::next_step::NextStep, String> {
    let store = TranscriptStore::default_location()?;
    tauri::async_runtime::spawn_blocking(move || {
        let record = store.load_record(&session_id)?;
        crate::agent_sessions::next_step::session_next_step(&record)
    })
    .await
    .map_err(|e| format!("could not read the session's git state: {}", e))?
}

/// Compact the conversation of a running session: the agent replaces the
/// messages so far with a summary. Refused while a turn runs. The result
/// shows in the session as a `compacted` event, or an error.
#[tauri::command]
pub async fn agent_session_compact(sessions: State<'_, SessionRegistry>, session_id: String) -> Result<PromptStatus, String> {
    let (reply, taken) = tokio::sync::oneshot::channel();
    sessions.send(&session_id, SessionCommand::Compact { reply: Some(reply) })?;
    match tokio::time::timeout(PROMPT_REPLY_WAIT, taken).await {
        Ok(Ok(result)) => result.map(|()| PromptStatus::Sent),
        Ok(Err(_)) => Err("The session ended before it could compact".into()),
        // The session may still take it.
        Err(_) => Ok(PromptStatus::Pending),
    }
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

/// Answer a question the agent asked. `answers` maps each question id to
/// the chosen labels or typed text. `None` skips the question.
#[tauri::command]
pub fn agent_session_answer_question(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    request_id: String,
    answers: Option<Answers>,
) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::AnswerQuestion { request_id, answers })
}

/// Change a running session's permission mode. A `modeChanged` event
/// follows once the agent has taken the change.
#[tauri::command]
pub fn agent_session_set_permission_mode(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    mode: PermissionMode,
) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::SetMode(mode))
}

/// Change a running session's model and effort. `None` returns that part
/// to the value the session started with. A `choiceChanged` event follows
/// once the agent has taken the change.
#[tauri::command]
pub fn agent_session_set_choice(
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    model: Option<String>,
    effort: Option<String>,
) -> Result<(), String> {
    sessions.send(&session_id, SessionCommand::SetChoice(ModelChoice { model, effort }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

    #[tokio::test]
    async fn archiving_or_deleting_a_running_session_stops_it_first() {
        use crate::agent_sessions::launch::LaunchSpec;
        let dir = tempfile::tempdir().unwrap();
        // `cat` stays alive until its input closes, like an idle CLI.
        let spec = LaunchSpec {
            program: "/bin/cat".into(),
            args: Vec::new(),
            cwd: dir.path().to_path_buf(),
            removed_env: &[],
            resume: None,
            choice: ModelChoice::default(),
            mode: PermissionMode::Ask,
            extra_env: Vec::new(),
        };
        let registry = SessionRegistry::default();
        registry.start(AgentKind::Claude, &spec, ID, Arc::new(|_: &str, _: SessionEvent| {}), Arc::new(|_: &str, _| {})).unwrap();
        assert!(registry.is_running(ID));
        stop_before_change(&registry, ID).await.unwrap();
        assert!(!registry.is_running(ID));
        // A session that is not running has nothing to stop.
        stop_before_change(&registry, "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d").await.unwrap();
    }

    fn claude_record() -> SessionRecord {
        let choice = ModelChoice { model: Some("opus".into()), effort: Some("high".into()) };
        let mut record = SessionRecord::new(ID, AgentKind::Claude, "proj", "/work/proj", &choice, PermissionMode::Auto, "t0");
        record.agent_session_id = Some("claude-session".into());
        record.title = Some("Fix the build".into());
        record
    }

    #[test]
    fn a_switched_record_starts_fresh_and_keeps_the_rest() {
        let choice = ModelChoice { model: None, effort: Some("low".into()) };
        let switched = switched_record(&claude_record(), AgentKind::Codex, &choice);
        assert_eq!(switched.agent, AgentKind::Codex);
        assert_eq!(switched.agent_session_id, None, "the old CLI's session cannot be resumed by the new one");
        assert_eq!(switched.choice(), choice);
        assert!(switched.handover_pending);
        assert_eq!((switched.permission_mode, switched.title.as_deref()), (PermissionMode::Auto, Some("Fix the build")));
    }

    #[test]
    fn only_a_pending_session_gets_a_handover() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let recorder = Recorder::new(store.clone(), claude_record(), 0);
        recorder.record(&SessionEvent::UserPrompt { text: "The codeword is HERON".into(), attachments: vec![] });
        assert_eq!(pending_handover(&store, ID).unwrap(), None);

        let switched = switched_record(&store.load_record(ID).unwrap(), AgentKind::Codex, &ModelChoice::default());
        store.save_record(&switched).unwrap();
        let text = pending_handover(&store, ID).unwrap().expect("a handover");
        assert!(text.contains("User: The codeword is HERON"), "{}", text);
    }

    fn git(dir: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("git");
        assert!(output.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    fn only_the_projects_session_worktrees_of_its_repositories_are_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap().join("suite");
        let crm = root.join("crm");
        std::fs::create_dir_all(&crm).unwrap();
        git(&crm, &["init", "-q"]);
        git(&crm, &["commit", "-q", "--allow-empty", "-m", "init"]);
        git(&crm, &["worktree", "add", "-q", "-b", "fix", "../.automatic/worktrees/crm/fix"]);
        git(&crm, &["worktree", "add", "-q", "-b", "other", "../../elsewhere"]);

        let session = root.join(".automatic/worktrees/crm/fix");
        assert_eq!(worktree_of(&root, &session).unwrap(), session);
        let elsewhere = tmp.path().join("elsewhere");
        assert!(worktree_of(&root, &elsewhere).unwrap_err().contains("not a worktree of this project"));
        // The repository's own project accepts both, as before.
        assert!(worktree_of(&crm, &session).is_ok());
        assert!(worktree_of(&crm, &elsewhere).is_ok());
    }
}
