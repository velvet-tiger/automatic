// ── Session request commands ─────────────────────────────────────────────────
//
// The app's side of `crate::agent_sessions::session_requests`: what an agent
// asks the user to start, and the one command that starts it, which only the
// user's click on the card calls.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Manager, State};

use super::agent_sessions as sessions_cmd;
use super::orchestrators::{check_project_trusted, worker_worktree, worktree_branch};
use crate::agent_sessions::events::{PromptOrigin, SessionEvent, SessionRequest};
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::session::SessionCommand;
use crate::agent_sessions::session_requests::{
    agent_and_plan, config_root, settle, Asker, Pending, Place, RequestBook, RequestHost, SessionToolAccess,
    SessionTools, StartSessionParams,
};
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::agent_sessions::trust::TrustStore;
use crate::agent_sessions::{attachments, setup, AgentKind};

/// How long a running session gets to record a session request event.
const RECORD_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The request rules and the tools endpoint. Held in Tauri state.
#[derive(Default)]
pub struct SessionRequests {
    book: std::sync::OnceLock<Arc<RequestBook>>,
    tools: SessionTools,
}

impl SessionRequests {
    fn book(&self, app: &AppHandle) -> Arc<RequestBook> {
        Arc::clone(self.book.get_or_init(|| Arc::new(RequestBook::new(Arc::new(AppHost { app: app.clone() })))))
    }
}

/// Start the tools endpoint, which also removes the private config files a
/// crash left behind. For app start. A failure is logged: sessions then
/// start without the tools.
pub(crate) async fn start_session_tools(app: &AppHandle) {
    let state = app.state::<SessionRequests>();
    let started = match config_root() {
        Ok(root) => state.tools.start(state.book(app), &root).await.map(|_| ()),
        Err(e) => Err(e),
    };
    if let Err(e) = started {
        eprintln!("[automatic] could not start the session tools: {}", e);
    }
}

/// Whether `record`'s session may ask for new sessions: not an orchestrator
/// run, which has tools of its own, nor a worker, which is bound by its
/// orchestrator's limits.
pub(crate) fn may_request_sessions(record: &SessionRecord) -> bool {
    record.orchestrator_run.is_none() && record.orchestrator_id.is_none()
}

/// The access to the session tools for one launch of `record`. `None` when
/// the session may not have them, or when they cannot be served, which is
/// logged: the session still starts.
pub(crate) async fn session_tool_access(app: &AppHandle, record: &SessionRecord) -> Option<SessionToolAccess> {
    if !may_request_sessions(record) {
        return None;
    }
    let state = app.state::<SessionRequests>();
    let access = match config_root() {
        Ok(root) => state.tools.access(state.book(app), &root, &record.id).await,
        Err(e) => Err(e),
    };
    access
        .map_err(|e| eprintln!("[automatic] agent session {} starts without the session tools: {}", record.id, e))
        .ok()
}

/// Answer the request `request_id` that session `session_id`'s agent made.
/// `approve` starts the new session and returns its id. Only the card in the
/// chat calls this.
#[tauri::command]
pub async fn agent_session_answer_request(
    app: AppHandle,
    requests: State<'_, SessionRequests>,
    session_id: String,
    request_id: String,
    approve: bool,
) -> Result<Option<String>, String> {
    requests.book(&app).answer(&session_id, &request_id, approve).await
}

/// [`RequestHost`] over the running app.
struct AppHost {
    app: AppHandle,
}

/// Run `work`, which blocks, off the async runtime.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| format!("The work stopped before it finished: {}", e))?
}

impl RequestHost for AppHost {
    fn prepare(&self, asker: String, params: StartSessionParams) -> Pending<'_, SessionRequest> {
        Box::pin(blocking(move || prepare_request(&asker, &params)))
    }

    fn events(&self, id: String) -> Pending<'_, Vec<SessionEvent>> {
        Box::pin(blocking(move || saved_events(&id)))
    }

    fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()> {
        Box::pin(async move {
            // Through the session when it runs, so the session list and the
            // user's notification follow.
            if self.app.state::<SessionRegistry>().record_event(&id, event.clone(), RECORD_LIMIT).await? {
                return Ok(());
            }
            sessions_cmd::record_saved_event(&self.app, &id, event).await
        })
    }

    fn start(&self, asker: String, request: SessionRequest) -> Pending<'_, ()> {
        Box::pin(async move { start_requested(&self.app, &asker, &request).await })
    }
}

fn saved_events(id: &str) -> Result<Vec<SessionEvent>, String> {
    Ok(TranscriptStore::default_location()?.read_events(id)?.into_iter().map(|saved| saved.event).collect())
}

/// The request session `asker` makes with `params`: its project found among
/// the ones it may use, its folder trusted, its CLI ready, and every value
/// settled. Blocks.
fn prepare_request(asker: &str, params: &StartSessionParams) -> Result<SessionRequest, String> {
    let record = TranscriptStore::default_location()?.load_record(asker)?;
    if !may_request_sessions(&record) {
        return Err("An orchestrator directs this session, so it cannot ask for new ones".into());
    }
    let place = requested_place(&record.project, params.project.as_deref())?;
    let settings = crate::core::read_settings()?;
    let defaults = &settings.agent_session_defaults;
    let (agent, plan) =
        agent_and_plan(params.agent.as_deref(), &Asker { agent: record.agent, plan: record.plan.clone() }, defaults)?;
    // The user's default can name a plan that was removed since. A new chat
    // starts on the Default plan then, and so does this.
    let cli = setup::cli_settings(&settings, agent);
    let plan = plan.and_then(|id| cli.plans.iter().find(|p| p.id == id)).map(|p| (p.id.clone(), p.label.clone()));
    let request = settle(params, agent, plan, defaults, place, uuid::Uuid::new_v4().to_string())?;
    check_startable(&request, &TrustStore::default_location()?)?;
    Ok(request)
}

/// The project `asked` names, or the asker's own when it names none, among
/// the asker's own project and those in the groups it joined. Blocks.
fn requested_place(own: &str, asked: Option<&str>) -> Result<Place, String> {
    let projects = crate::mcp::own_and_joined_projects(own)?;
    let found = match asked.map(str::trim).filter(|name| !name.is_empty()) {
        None => &projects[0],
        Some(name) => {
            let matches: Vec<_> = match projects.iter().find(|p| p.ident == name) {
                Some(exact) => vec![exact],
                None => projects.iter().filter(|p| p.name == name).collect(),
            };
            match matches.as_slice() {
                [one] => *one,
                [] => {
                    let names: Vec<&str> = projects.iter().map(|p| p.name.as_str()).collect();
                    return Err(format!(
                        "A session here can ask for a new one only in this project or a project in a group it joined: {}.",
                        names.join(", ")
                    ));
                }
                many => {
                    let keys: Vec<&str> = many.iter().map(|p| p.ident.as_str()).collect();
                    return Err(format!("More than one project has that name. Pass its key, one of: {}.", keys.join(", ")));
                }
            }
        }
    };
    let folder = sessions_cmd::project_folder(&found.ident)?;
    let repositories = crate::sync::session_repositories(&folder)?;
    Ok(Place {
        key: found.ident.clone(),
        name: found.name.clone(),
        folder: folder.to_string_lossy().into_owned(),
        is_repository: repositories.project_is_repository,
        repositories: repositories.repositories,
    })
}

/// Refuse a request that cannot start now: the project folder moved or is
/// not trusted, or the agent's CLI is turned off or not ready. Checked when
/// the agent asks and again when the user approves. Blocks.
fn check_startable(request: &SessionRequest, trust: &TrustStore) -> Result<(), String> {
    let folder = sessions_cmd::project_folder(&request.project)?;
    if folder != Path::new(&request.folder) {
        return Err(format!(
            "The project {} has moved to {} since the agent asked. Ask the agent to request the session again.",
            request.project_name,
            folder.display()
        ));
    }
    check_project_trusted(trust, &folder)?;
    if !trust.is_trusted_for(&folder, request.agent)? {
        return Err(format!(
            "The project folder {} is not trusted for {} sessions. Only the user can trust it.",
            folder.display(),
            request.agent.label()
        ));
    }
    check_cli_enabled(&crate::core::read_settings()?, request.agent)?;
    setup::ready_program(request.agent, request.plan.as_deref()).map(|_| ())
}

/// Refuse an agent the user turned off for new sessions.
fn check_cli_enabled(settings: &crate::core::Settings, agent: AgentKind) -> Result<(), String> {
    if setup::cli_settings(settings, agent).enabled {
        return Ok(());
    }
    Err(format!("{} is turned off in Settings > Coding agents", agent.label()))
}

/// The folder an approved request runs in, with the branch of the worktree
/// made for it and the branch that one started from. Makes the worktree.
/// Blocks.
fn requested_folder(request: &SessionRequest) -> Result<(PathBuf, Option<(String, Option<String>)>), String> {
    let trust = TrustStore::default_location()?;
    check_startable(request, &trust)?;
    let project_dir = PathBuf::from(&request.folder);
    if !request.worktree {
        return Ok((project_dir, None));
    }
    let raw = crate::core::read_project(&request.project)?;
    let project: crate::core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data for '{}': {}", request.project, e))?;
    let branch = worktree_branch();
    let (folder, start_branch) = worker_worktree(&project, &project_dir, request.repository.as_deref(), &trust, &branch)?;
    Ok((folder, Some((branch, start_branch))))
}

/// Whether the transcript `events` show the session took its brief.
fn took_brief(events: &[SessionEvent]) -> bool {
    events.iter().any(|event| matches!(event, SessionEvent::UserPrompt { .. }))
}

/// Start the session the user approved and give it its brief. The new
/// session's id is the request's, so a start that a crash cut off is found
/// here: one that took its brief counts as started, and one that did not is
/// removed first.
async fn start_requested(app: &AppHandle, asker: &str, request: &SessionRequest) -> Result<(), String> {
    let sessions = app.state::<SessionRegistry>();
    let (id, asker) = (request.request_id.clone(), asker.to_string());
    let (earlier, asker_title) = blocking(move || {
        let store = TranscriptStore::default_location()?;
        let title = store.load_record(&asker)?.title;
        let earlier = store.list_records()?.into_iter().find(|record| record.id == id);
        Ok((earlier, (asker, title)))
    })
    .await?;
    if let Some(earlier) = earlier {
        let id = earlier.id.clone();
        if took_brief(&blocking(move || saved_events(&id)).await?) {
            return Ok(());
        }
        discard(&sessions, earlier).await?;
    }
    let approved = request.clone();
    let (folder, worktree) = blocking(move || requested_folder(&approved)).await?;
    let new = sessions_cmd::NewSession {
        id: request.request_id.clone(),
        agent: request.agent,
        plan: request.plan.clone(),
        choice: crate::agent_sessions::choice::ModelChoice { model: request.model.clone(), effort: request.effort.clone() },
        permission_mode: request.permission_mode,
        project: request.project.clone(),
        folder,
        worktree,
        title: Some(request.title.clone()),
        external_ref: None,
    };
    let record = new.record().await?;
    if let Err(e) = sessions_cmd::launch(app, &sessions, record.clone(), None, Vec::new()).await {
        return Err(discarded(&sessions, record, e).await);
    }
    let (reply, taken) = tokio::sync::oneshot::channel();
    let (session_id, title) = asker_title;
    let brief = SessionCommand::Prompt {
        text: request.prompt.clone(),
        attachments: Vec::new(),
        reply: Some(reply),
        origin: Some(PromptOrigin::Session { session_id, title }),
    };
    let problem = match sessions_cmd::send_prompt(&sessions, &record.id, brief, taken, &[]).await {
        Ok(sessions_cmd::PromptStatus::Sent) => return Ok(()),
        Ok(sessions_cmd::PromptStatus::Pending) => "it did not take the message in time".to_string(),
        Err(e) => e,
    };
    let error = format!("The session started but did not take its brief: {}", problem);
    // Ended before looking, so it cannot take the brief after the look.
    if let Err(e) = sessions.stop_and_wait(&record.id, std::time::Duration::from_secs(15)).await {
        return Err(format!("{}. It could not be ended either, so it is in the session list: {}", error, e));
    }
    let id = record.id.clone();
    if took_brief(&blocking(move || saved_events(&id)).await?) {
        return Ok(());
    }
    Err(discarded(&sessions, record, error).await)
}

/// `error`, after removing the session that failed with it. A removal that
/// fails is added to the message, so nothing is left behind in silence.
async fn discarded(sessions: &SessionRegistry, record: SessionRecord, error: String) -> String {
    match discard(sessions, record).await {
        Ok(()) => error,
        Err(e) => format!("{}. Automatic could not clean up after it: {}", error, e),
    }
}

/// End and delete `record`'s session, which never took its brief and so
/// holds nothing of the user's, with the worktree made for it.
async fn discard(sessions: &SessionRegistry, record: SessionRecord) -> Result<(), String> {
    sessions.stop_and_wait(&record.id, std::time::Duration::from_secs(15)).await?;
    let sessions = sessions.clone();
    blocking(move || {
        let kept = match &record.worktree_branch {
            // Removes only a clean worktree, and only a branch with nothing new on it.
            Some(branch) => sessions_cmd::remove_worktree_of(&record, branch, &sessions)?.problem,
            None => None,
        };
        attachments::remove_session(&attachments::default_root()?, &record.id)?;
        TranscriptStore::default_location()?.delete(&record.id)?;
        kept.map_or(Ok(()), Err)
    })
    .await
}

#[cfg(test)]
#[path = "session_requests_tests.rs"]
mod tests;
