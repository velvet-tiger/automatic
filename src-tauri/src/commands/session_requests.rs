// ── Session request commands ─────────────────────────────────────────────────
//
// The app's side of `crate::agent_sessions::session_requests`: what an agent
// asks the user to start, and the one command that starts it, which only the
// user's click on the card calls. Also the app's side of the tools that list
// and message orchestrators.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager, State};

use super::agent_sessions::{self as sessions_cmd, blocking};
use super::orchestrators::{check_project_trusted, undo_worktree, worker_worktree, worktree_branch, WorkerWorktree};
use crate::agent_sessions::activity::SessionActivity;
use crate::agent_sessions::events::{MoveRequest, PromptOrigin, ServerStartRequest, SessionEvent, SessionRequest, WorkTypeRequest};
use crate::agent_sessions::move_requests::MoveSessionParams;
use crate::agent_sessions::queues::QueueCall;
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::session::SessionCommand;
use crate::agent_sessions::server_tools::{started_message, ServerAnswer, ServerCall};
use crate::agent_sessions::session_requests::{
    agent_and_plan, check_choice, check_move_text, check_work_type_text, config_root, names_a_choice, progress_in, settle, worth_keeping, Answer, Asker, Ended, Kept,
    Pending, Place, Progress, RequestBook, RequestHost, SessionToolAccess, SessionTools, StartSessionParams,
};
use crate::agent_sessions::task_links::{read_for_agent, readable_task, ReadableTask};
use crate::agent_sessions::transcript::{SessionRecord, TranscriptStore};
use crate::agent_sessions::trust::TrustStore;
use crate::agent_sessions::waiting::SessionWait;
use crate::agent_sessions::work_type_requests::{check_unchanged, requested, types_text, WorkTypeParams};
use crate::agent_sessions::work_types::{WorkTypeList, WorkTypeStore};
use crate::agent_sessions::{attachments, setup, AgentKind};
use crate::core::tasks::linear::LinearClient;
use crate::orchestrators::tools::{Awaited, SessionMessageParams, SessionSender};
use crate::orchestrators::{Hub, Running};
use crate::sync::{UntrackedFiles, WorktreeRemoval};

/// How long a running session gets to record a session request event.
const RECORD_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// How long a new session that is given up gets to end.
const STOP_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);

/// The request rules and the tools endpoint. Held in Tauri state.
#[derive(Default)]
pub struct SessionRequests {
    book: std::sync::OnceLock<Arc<RequestBook>>,
    tools: SessionTools,
}

impl SessionRequests {
    fn book(&self, app: &AppHandle) -> Arc<RequestBook> {
        Arc::clone(self.book.get_or_init(|| Arc::new(RequestBook::new(Arc::new(SessionHost::new(AppSessions { app: app.clone() }))))))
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

/// Whether `record`'s session may ask for new sessions and message
/// orchestrators: not an orchestrator run, which has tools of its own, nor a
/// worker, which is bound by its orchestrator's limits.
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

/// Answer the request `shown` that session `session_id`'s agent made.
/// `shown` is the request as the card showed it, and only that starts. See
/// [`RequestBook::answer`] for what each `answer` does and returns. Only the
/// card in the chat calls this.
#[tauri::command]
pub async fn agent_session_answer_request(
    app: AppHandle,
    requests: State<'_, SessionRequests>,
    session_id: String,
    shown: SessionRequest,
    answer: Answer,
) -> Result<Option<String>, String> {
    requests.book(&app).answer(&session_id, &shown, answer).await
}

/// Answer the move `shown` that session `session_id`'s agent proposed, as
/// the card showed it. `approve` moves the session as
/// [`sessions_cmd::agent_session_move_project`] does, which closes the
/// proposal. When that is refused the proposal stays open. Only the card in
/// the chat calls this.
#[tauri::command]
pub async fn agent_session_answer_move(
    app: AppHandle,
    requests: State<'_, SessionRequests>,
    sessions: State<'_, SessionRegistry>,
    hub: State<'_, Hub>,
    session_id: String,
    shown: MoveRequest,
    approve: bool,
) -> Result<(), String> {
    let book = requests.book(&app);
    let _claim = book.claim_move(&session_id, &shown).await?;
    if !approve {
        return book.decline_move(&session_id, &shown).await;
    }
    let (asker, request) = (session_id.clone(), shown.clone());
    blocking(move || check_move(&TranscriptStore::default_location()?.load_record(&asker)?, &request)).await?;
    sessions_cmd::move_to_project(&app, &sessions, &hub, session_id, shown.project).await
}

/// Answer the change of work type `shown` that session `session_id`'s agent
/// asked for, as the card showed it. `approve` switches the type as
/// [`sessions_cmd::agent_session_set_work_type`] does, which closes the
/// request once the agent takes the message, and returns what became of that
/// message. When the switch is refused the request stays open. `None` after a
/// decline. Only the card in the chat calls this.
#[tauri::command]
pub async fn agent_session_answer_work_type(
    app: AppHandle,
    requests: State<'_, SessionRequests>,
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    shown: WorkTypeRequest,
    approve: bool,
) -> Result<Option<sessions_cmd::PromptStatus>, String> {
    let book = requests.book(&app);
    let _claim = book.claim_work_type(&session_id, &shown).await?;
    if !approve {
        return book.decline_work_type(&session_id, &shown).await.map(|()| None);
    }
    let (asker, request) = (session_id.clone(), shown.clone());
    blocking(move || {
        let record = TranscriptStore::default_location()?.load_record(&asker)?;
        check_work_type(&record, &WorkTypeStore::default_location()?.list(), &request)
    })
    .await?;
    sessions_cmd::switch_work_type(&sessions, &session_id, shown.work_type).await.map(Some)
}

/// Answer the server start `shown` that session `session_id`'s agent asked
/// for, as the card showed it. `approve` starts the server, closes the
/// request and tells the agent. When the start fails the request stays open.
/// Only the card in the chat calls this.
#[tauri::command]
pub async fn agent_session_answer_server_start(
    app: AppHandle,
    requests: State<'_, SessionRequests>,
    sessions: State<'_, SessionRegistry>,
    session_id: String,
    shown: ServerStartRequest,
    approve: bool,
) -> Result<(), String> {
    let book = requests.book(&app);
    let _claim = book.claim_server_start(&session_id, &shown).await?;
    if !approve {
        return book.close_server_start(&session_id, &shown, false).await;
    }
    let (asker, request) = (session_id.clone(), shown.clone());
    let (record, status) = blocking(move || {
        let record = TranscriptStore::default_location()?.load_record(&asker)?;
        let status = super::session_servers::start_approved(&record, &request)?;
        Ok((record, status))
    })
    .await?;
    book.close_server_start(&session_id, &shown, true).await?;
    if takes_server_news(&record, sessions.agent_activity(&session_id)) {
        let (text, origin) = started_message(&shown.name, &status);
        // The server runs, so a message that fails must not read as a failed start.
        if let Err(e) = sessions_cmd::send_automatic_text(&sessions, &session_id, &text, origin).await {
            eprintln!("[automatic] could not tell session {} that its dev server started: {}", session_id, e);
        }
    }
    Ok(())
}

/// Whether `record`'s session, doing `activity` (`None`: it is not running),
/// gets a message that its server started. A message would end a pause or a
/// hold, and would stop a Cursor turn. Pure.
fn takes_server_news(record: &SessionRecord, activity: Option<SessionActivity>) -> bool {
    let free = match activity {
        None => false,
        Some(activity) => record.agent != AgentKind::Cursor || activity == SessionActivity::Waiting,
    };
    free && !record.paused && !record.on_hold
}

/// The running sessions, as [`SessionHost`] uses them. Apart from it, so
/// tests can put in sessions of their own.
trait Sessions: Send + Sync {
    /// Start `record`'s session for the first time.
    fn launch(&self, record: SessionRecord) -> Pending<'_, ()>;
    /// Send `text` to session `id` as `origin`'s message.
    fn send(&self, id: String, text: String, origin: PromptOrigin) -> Pending<'_, sessions_cmd::PromptStatus>;
    /// End session `id` and wait until it has. Fine when it is not running.
    fn stop(&self, id: String) -> Pending<'_, ()>;
    fn is_running(&self, id: &str) -> bool;
    /// Save `event` in session `id`'s transcript, running or not.
    fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()>;
    /// The live sessions, for asking whether a folder is in use.
    fn registry(&self) -> SessionRegistry;
    /// A session was removed from the saved list.
    fn removed(&self);
    /// The orchestrator service, started when needed. An error for the
    /// agent while orchestrators are turned off.
    fn orchestrators(&self) -> Pending<'_, Arc<Running>>;
    /// The client that reads tasks.
    fn linear(&self) -> Result<LinearClient, String>;
    /// Answer `call` of session `asker`'s agent on the user's queues.
    fn queues(&self, asker: String, call: QueueCall) -> Pending<'_, String>;
}

/// The app's own sessions.
struct AppSessions {
    app: AppHandle,
}

impl Sessions for AppSessions {
    fn launch(&self, record: SessionRecord) -> Pending<'_, ()> {
        Box::pin(async move { sessions_cmd::launch(&self.app, &self.registry(), record, None, Vec::new()).await })
    }

    fn send(&self, id: String, text: String, origin: PromptOrigin) -> Pending<'_, sessions_cmd::PromptStatus> {
        Box::pin(async move { send_brief(&self.registry(), &id, text, origin).await })
    }

    fn stop(&self, id: String) -> Pending<'_, ()> {
        Box::pin(async move { self.registry().stop_and_wait(&id, STOP_LIMIT).await })
    }

    fn is_running(&self, id: &str) -> bool {
        self.registry().is_running(id)
    }

    fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()> {
        Box::pin(async move {
            // Through the session when it runs, so the session list and the
            // user's notification follow.
            if self.registry().record_event(&id, event.clone(), RECORD_LIMIT).await? {
                return Ok(());
            }
            sessions_cmd::record_saved_event(&self.app, &id, event).await
        })
    }

    fn registry(&self) -> SessionRegistry {
        self.app.state::<SessionRegistry>().inner().clone()
    }

    fn removed(&self) {
        sessions_cmd::announce_sessions_changed(&self.app);
    }

    fn orchestrators(&self) -> Pending<'_, Arc<Running>> {
        Box::pin(super::orchestrators::running_for_session(&self.app))
    }

    fn linear(&self) -> Result<LinearClient, String> {
        LinearClient::new().map_err(|_| "The task was not read: Automatic could not prepare the request.".to_string())
    }

    fn queues(&self, asker: String, call: QueueCall) -> Pending<'_, String> {
        Box::pin(super::queues::answer(&self.app, asker, call))
    }
}

/// Send `text` to session `id` in `registry` as `origin`'s message.
async fn send_brief(
    registry: &SessionRegistry,
    id: &str,
    text: String,
    origin: PromptOrigin,
) -> Result<sessions_cmd::PromptStatus, String> {
    let (reply, taken) = tokio::sync::oneshot::channel();
    let brief = SessionCommand::Prompt { text, attachments: Vec::new(), reply: Some(reply), origin: Some(origin) };
    sessions_cmd::send_prompt(registry, id, brief, taken, &[]).await
}

/// [`RequestHost`] over the saved sessions and the running ones.
struct SessionHost<S> {
    sessions: S,
    /// The untracked files each new worktree held before its session ran, by
    /// session id, until that session took its brief or was given up. Lost
    /// with the app: a worktree is then kept when in doubt.
    untracked: Mutex<HashMap<String, UntrackedFiles>>,
}

impl<S: Sessions> RequestHost for SessionHost<S> {
    fn prepare(&self, asker: String, params: StartSessionParams) -> Pending<'_, SessionRequest> {
        Box::pin(async move {
            let asked = params.clone();
            let request = blocking(move || prepare_request(&asker, &asked)).await?;
            checked_choice(&params, request).await
        })
    }

    fn prepare_move(&self, asker: String, params: MoveSessionParams) -> Pending<'_, MoveRequest> {
        Box::pin(blocking(move || proposed_move(&TranscriptStore::default_location()?.load_record(&asker)?, &params)))
    }

    fn work_types(&self, asker: String) -> Pending<'_, String> {
        Box::pin(blocking(move || {
            let record = work_type_asker(&asker)?;
            Ok(types_text(&WorkTypeStore::default_location()?.list(), record.work_type.as_ref(), &saved_events(&asker)?))
        }))
    }

    fn prepare_work_type(&self, asker: String, params: WorkTypeParams) -> Pending<'_, WorkTypeRequest> {
        Box::pin(blocking(move || {
            let record = work_type_asker(&asker)?;
            let list = WorkTypeStore::default_location()?.list();
            let request = requested(&list, record.work_type.as_ref(), &params, uuid::Uuid::new_v4().to_string())?;
            check_work_type_text(&request)?;
            Ok(request)
        }))
    }

    fn events(&self, id: String) -> Pending<'_, Vec<SessionEvent>> {
        Box::pin(blocking(move || saved_events(&id)))
    }

    fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()> {
        self.sessions.record(id, event)
    }

    fn start(&self, asker: String, request: SessionRequest) -> Pending<'_, ()> {
        Box::pin(async move { self.start_requested(asker, request).await })
    }

    fn progress(&self, asker: String, id: String) -> Pending<'_, Progress> {
        // Read before the events, so a session that ends in between shows
        // as one that still waits, and the next look sees its end.
        let running = self.sessions.is_running(&id);
        Box::pin(async move {
            let looked = id.clone();
            let progress = blocking(move || {
                match saved_record(&looked)? {
                    None => Ok(Progress::Absent),
                    Some(record) if !started_for(&record, &asker) => Ok(Progress::Foreign),
                    Some(_) => Ok(progress_in(&saved_events(&looked)?, running)),
                }
            })
            .await?;
            if progress == Progress::Taken {
                self.untracked.lock().unwrap().remove(&id);
            }
            Ok(progress)
        })
    }

    fn end(&self, asker: String, id: String, by_user: bool) -> Pending<'_, Ended> {
        Box::pin(async move { self.end_session(asker, id, by_user).await })
    }

    fn list_orchestrators(&self, asker: String) -> Pending<'_, String> {
        Box::pin(async move {
            let sender = blocking(move || session_sender(&asker)).await?;
            let running = self.sessions.orchestrators().await?;
            blocking(move || running.orchestrators_for_session(&sender)).await
        })
    }

    fn message_orchestrator(&self, asker: String, params: SessionMessageParams) -> Pending<'_, String> {
        Box::pin(async move {
            let session = asker.clone();
            let sender = blocking(move || session_sender(&asker)).await?;
            let running = self.sessions.orchestrators().await?;
            let sent = blocking(move || running.message_from_session(&sender, &params)).await?;
            if let Some(Awaited { orchestrator_id, name, since }) = sent.awaited {
                let wait = SessionWait::Orchestrator { orchestrator_id, name, since, reason: None };
                // The message went either way, and an error would make the
                // agent send it again.
                if let Err(e) = self.sessions.record(session.clone(), SessionEvent::WaitChanged { wait }).await {
                    eprintln!("[automatic] could not save what agent session {} waits for: {}", session, e);
                }
            }
            Ok(sent.text)
        })
    }

    fn queues(&self, asker: String, call: QueueCall) -> Pending<'_, String> {
        self.sessions.queues(asker, call)
    }

    fn awaited(&self, asker: String, orchestrator_id: String) -> Pending<'_, Awaited> {
        Box::pin(async move {
            let sender = blocking(move || session_sender(&asker)).await?;
            let running = self.sessions.orchestrators().await?;
            blocking(move || running.awaited_by_session(&sender, &orchestrator_id)).await
        })
    }

    fn dev_servers(&self, asker: String, call: ServerCall) -> Pending<'_, ServerAnswer> {
        Box::pin(blocking(move || super::session_servers::answer(&TranscriptStore::default_location()?.load_record(&asker)?, &call)))
    }

    fn read_task(&self, asker: String) -> Pending<'_, String> {
        Box::pin(async move {
            let task = blocking({
                let asker = asker.clone();
                move || task_of(&asker)
            })
            .await?;
            let read = read_for_agent(&self.sessions.linear()?, &task).await?;
            // The user can unlink the session or turn Tasks off meanwhile.
            if blocking(move || task_of(&asker)).await? != task {
                return Err("The user changed this session's task while it was read. Call read_task again.".into());
            }
            Ok(read)
        })
    }
}

impl<S: Sessions> SessionHost<S> {
    fn new(sessions: S) -> Self {
        Self { sessions, untracked: Mutex::default() }
    }

    /// Start the session the user approved and send it its brief. When it
    /// fails before its record is saved, its worktree is removed here.
    async fn start_requested(&self, asker: String, request: SessionRequest) -> Result<(), String> {
        let approved = request.clone();
        let requested_by = Some(asker.clone());
        let (origin, folder, made) = blocking(move || {
            let record = TranscriptStore::default_location()?.load_record(&asker)?;
            let (folder, made) = requested_folder(&record, &approved)?;
            Ok((PromptOrigin::Session { session_id: asker, title: record.title }, folder, made))
        })
        .await?;
        let id = request.request_id.clone();
        let new = sessions_cmd::NewSession {
            id: id.clone(),
            agent: request.agent,
            plan: request.plan.clone(),
            choice: crate::agent_sessions::choice::ModelChoice { model: request.model.clone(), effort: request.effort.clone() },
            permission_mode: request.permission_mode,
            project: request.project.clone(),
            folder,
            worktree: made.as_ref().map(|(branch, made)| (branch.clone(), made.start_branch.clone())),
            repositories: Vec::new(),
            title: Some(request.title.clone()),
            external_ref: None,
            work_type: None,
            requested_by,
            // The user links a session to a task, never an agent.
            task_link: None,
        };
        let launched = match new.record().await {
            Ok(record) => self.sessions.launch(record).await,
            Err(e) => Err(e),
        };
        if let Err(error) = launched {
            // A launch can fail before or after it saved the record.
            let saved = id.clone();
            let is_saved = blocking(move || saved_record(&saved)).await?.is_some();
            let Some((branch, made)) = made else { return Err(error) };
            if is_saved {
                self.remember_untracked(id, made);
                return Err(error);
            }
            return Err(blocking(move || {
                let project = saved_project(&request.project)?;
                Ok(undo_worktree(&project, &TrustStore::default_location()?, &made, &branch, error))
            })
            .await?);
        }
        if let Some((_, made)) = made {
            self.remember_untracked(id.clone(), made);
        }
        match self.sessions.send(id, request.prompt.clone(), origin).await {
            // Pending: a slow CLI may still take it, which `progress` tells.
            Ok(sessions_cmd::PromptStatus::Sent | sessions_cmd::PromptStatus::Pending) => Ok(()),
            Err(error) => Err(format!("The new session did not take its brief: {}", error)),
        }
    }

    fn remember_untracked(&self, id: String, made: WorkerWorktree) {
        if let Some(files) = made.untracked {
            self.untracked.lock().unwrap().insert(id, files);
        }
    }

    /// [`RequestHost::end`].
    async fn end_session(&self, asker: String, id: String, by_user: bool) -> Result<Ended, String> {
        match look(&asker, &id).await? {
            Found::Absent => return Ok(Ended::Removed(None)),
            Found::Foreign => return Ok(Ended::Foreign),
            Found::Own(_, Some(why)) if !by_user => return Ok(Ended::Kept(why)),
            Found::Own(..) => {}
        }
        self.sessions.stop(id.clone()).await?;
        match self.remove_ended(&asker, id, by_user).await {
            // The session has ended, so the request must still close.
            Err(e) if by_user => Ok(Ended::Kept(Kept::Cleanup(e))),
            ended => ended,
        }
    }

    /// Delete session `id`, which was stopped, with its worktree, unless
    /// there is a reason to keep it.
    async fn remove_ended(&self, asker: &str, id: String, by_user: bool) -> Result<Ended, String> {
        // It could take its brief, or a message, until it ended.
        let record = match look(asker, &id).await? {
            Found::Absent => return Ok(Ended::Removed(None)),
            Found::Foreign => return Ok(Ended::Foreign),
            Found::Own(_, Some(why)) => return Ok(Ended::Kept(why)),
            Found::Own(record, None) => record,
        };
        let registry = self.sessions.registry();
        let untracked = self.untracked.lock().unwrap().remove(&id);
        let left = blocking(move || {
            let Some(branch) = &record.worktree_branch else { return Ok(None) };
            // Removes only a worktree without changes, and only a branch with nothing new on it.
            let removal = sessions_cmd::remove_worktree_of(&record, branch, untracked.as_ref(), &registry)?;
            let in_use = removal.worktree == WorktreeRemoval::KeptInUse;
            Ok(removal.left_behind(Path::new(&record.folder), branch).map(|left| (left, in_use)))
        })
        .await?;
        let left = match left {
            Some((_, true)) => return Ok(Ended::Kept(Kept::InUse)),
            Some((left, false)) if by_user => return Ok(Ended::Kept(Kept::Cleanup(left))),
            left => left.map(|(left, _)| left),
        };
        // The user can resume it while git works. A message needs it to run,
        // so whether it runs is asked last.
        match look(asker, &id).await? {
            Found::Absent => return Ok(Ended::Removed(left)),
            Found::Foreign => return Ok(Ended::Foreign),
            Found::Own(_, Some(why)) => return Ok(Ended::Kept(why)),
            Found::Own(_, None) => {}
        }
        if self.sessions.is_running(&id) {
            return Ok(Ended::Kept(Kept::InUse));
        }
        blocking(move || {
            attachments::remove_session(&attachments::default_root()?, &id)?;
            TranscriptStore::default_location()?.delete(&id)
        })
        .await?;
        self.sessions.removed();
        Ok(Ended::Removed(left))
    }
}

/// A saved session, seen from a request with its id.
enum Found {
    Absent,
    /// It was not started for the request.
    Foreign,
    /// It was, and why it must not be deleted, if it must not.
    Own(Box<SessionRecord>, Option<Kept>),
}

/// The session `id` that a request of session `asker` names.
async fn look(asker: &str, id: &str) -> Result<Found, String> {
    let (asker, id) = (asker.to_string(), id.to_string());
    blocking(move || match saved_record(&id)? {
        None => Ok(Found::Absent),
        Some(record) if !started_for(&record, &asker) => Ok(Found::Foreign),
        Some(record) => Ok(Found::Own(Box::new(record), worth_keeping(&saved_events(&id)?, &asker))),
    })
    .await
}

/// Whether `record` is a session started for a request of session `asker`,
/// and so may be ended or deleted with that request.
fn started_for(record: &SessionRecord, asker: &str) -> bool {
    record.requested_by.as_deref() == Some(asker) && record.orchestrator_id.is_none() && record.orchestrator_run.is_none()
}

/// The saved record of session `id`, or `None` when there is none.
fn saved_record(id: &str) -> Result<Option<SessionRecord>, String> {
    Ok(TranscriptStore::default_location()?.list_records()?.into_iter().find(|record| record.id == id))
}

fn saved_project(ident: &str) -> Result<crate::core::Project, String> {
    serde_json::from_str(&crate::core::read_project(ident)?).map_err(|e| format!("Invalid project data for '{}': {}", ident, e))
}

/// `request`, after checking the model and effort the agent named in
/// `params` against the CLI's own list. When the list cannot be read, the
/// request goes on and the card says it was not checked.
async fn checked_choice(params: &StartSessionParams, request: SessionRequest) -> Result<SessionRequest, String> {
    if !names_a_choice(params) {
        return Ok(request);
    }
    let checked = match sessions_cmd::listed_models(request.agent, request.plan.clone()).await {
        Ok(models) if !models.is_empty() => check_choice(params, &request, &models)?,
        Ok(_) => false,
        Err(e) => {
            eprintln!("[automatic] the model of a session request was not checked: {}", e);
            false
        }
    };
    Ok(SessionRequest { model_unchecked: !checked, ..request })
}

fn saved_events(id: &str) -> Result<Vec<SessionEvent>, String> {
    Ok(TranscriptStore::default_location()?.read_events(id)?.into_iter().map(|saved| saved.event).collect())
}

/// The request session `asker` makes with `params`: its project found among
/// the ones it may use, its folder trusted, its CLI ready, and every value
/// settled. Blocks.
fn prepare_request(asker: &str, params: &StartSessionParams) -> Result<SessionRequest, String> {
    let record = TranscriptStore::default_location()?.load_record(asker)?;
    check_may_request(&record)?;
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
    check_startable(&record, &request, &TrustStore::default_location()?)?;
    Ok(request)
}

/// The one refusal an agent hears for a project it cannot propose. The
/// project may be outside what the agent may read, so this does not say
/// whether it exists, is shared by several, or is closed.
const NO_SUCH_TARGET: &str = "No open project can be proposed by that name or key. Pass the exact name the user gave, or one from automatic_list_projects. The user can also move the session from its right-click menu.";

/// A project a session can move to.
struct MoveTo {
    key: String,
    name: String,
    folder: String,
}

/// The registered project `ident` names, when it is neither read-only nor
/// archived. The error says why not, so it is for the user only. Blocks.
fn move_target(ident: &str) -> Result<MoveTo, String> {
    let index = crate::core::ProjectKeyIndex::load()?;
    let found = index.resolve(ident).ok_or_else(|| format!("No single project is called \"{}\"", ident))?;
    let key = crate::core::checkout_ident(found).to_string();
    if let Some(reason) = closed_reason(&key)? {
        return Err(reason);
    }
    let folder = sessions_cmd::project_folder(&key)?.to_string_lossy().into_owned();
    Ok(MoveTo { key, name: found.name.clone(), folder })
}

/// The move of `record`'s session that `params` propose: to any registered
/// project that is open. Its errors go to the agent. Blocks.
fn proposed_move(record: &SessionRecord, params: &MoveSessionParams) -> Result<MoveRequest, String> {
    let target = move_target(params.project.trim()).map_err(|e| {
        eprintln!("[automatic] agent session {} proposed a move that was refused: {}", record.id, e);
        NO_SUCH_TARGET.to_string()
    })?;
    sessions_cmd::refuse_move(record, &target.key)?;
    let request = MoveRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        project: target.key,
        project_name: target.name,
        folder: target.folder,
        reason: params.reason.trim().to_string(),
    };
    check_move_text(&request)?;
    Ok(request)
}

/// Refuse the approved move `request` of `record`'s session when it could
/// not be proposed now, or when its project was renamed or moved since the
/// card was drawn. Its errors go to the user. Blocks.
fn check_move(record: &SessionRecord, request: &MoveRequest) -> Result<(), String> {
    let now = move_target(&request.project)?;
    sessions_cmd::refuse_move(record, &now.key)?;
    check_move_text(request)?;
    if (&now.key, &now.name, &now.folder) != (&request.project, &request.project_name, &request.folder) {
        return Err(format!(
            "The project {} was moved or renamed since the agent asked. It is now {} in {}. Choose Not now, then move the session from its right-click menu.",
            request.project_name, now.name, now.folder
        ));
    }
    Ok(())
}

/// The record of session `id`, when it may ask for another work type. Blocks.
fn work_type_asker(id: &str) -> Result<SessionRecord, String> {
    let record = TranscriptStore::default_location()?.load_record(id)?;
    refuse_work_type(&record)?;
    Ok(record)
}

/// Refuse the approved `request` of `record`'s session when it could not be
/// made now, or when its card is out of date. Its errors go to the user. Pure.
fn check_work_type(record: &SessionRecord, list: &WorkTypeList, request: &WorkTypeRequest) -> Result<(), String> {
    refuse_work_type(record)?;
    check_work_type_text(request)?;
    check_unchanged(list, record.work_type.as_ref(), request)
}

/// Why `record`'s session cannot have its work type changed, if it cannot:
/// an orchestrator directs a run or a worker, and an archived session is
/// done. Pure.
fn refuse_work_type(record: &SessionRecord) -> Result<(), String> {
    if !may_request_sessions(record) {
        return Err("An orchestrator directs this session, so its work type cannot be changed here".into());
    }
    if record.archived {
        return Err("This session is archived, so its work type cannot be changed".into());
    }
    Ok(())
}

/// The task session `id`'s agent may read now. Blocks.
fn task_of(id: &str) -> Result<ReadableTask, String> {
    let record = TranscriptStore::default_location()?.load_record(id)?;
    if !may_request_sessions(&record) {
        return Err("An orchestrator directs this session, so it cannot read a task here".into());
    }
    readable_task(&record)
}

/// Session `id` as the sender of a message to an orchestrator, from its
/// saved record as it is now, so a session that moved counts for its new
/// project. Refuses runs, workers and archived sessions, and a project that
/// is not registered. Blocks.
fn session_sender(id: &str) -> Result<SessionSender, String> {
    sender_of(TranscriptStore::default_location()?.load_record(id)?)
}

/// [`session_sender`] for a record already read. Blocks.
pub(super) fn sender_of(record: SessionRecord) -> Result<SessionSender, String> {
    if !may_request_sessions(&record) {
        return Err("An orchestrator directs this session, so it cannot list or message orchestrators here".into());
    }
    if record.archived {
        return Err("This session is archived, so it cannot list or message orchestrators".into());
    }
    let project = super::orchestrators::scope_project(&record.project)?
        .ok_or("This session's project is no longer in Automatic, so no orchestrator can be reached from it")?;
    Ok(SessionSender { session_id: record.id, title: record.title, project: project.key, mode: record.permission_mode })
}

fn check_may_request(record: &SessionRecord) -> Result<(), String> {
    if may_request_sessions(record) {
        return Ok(());
    }
    Err("An orchestrator directs this session, so it cannot ask for new ones".into())
}

/// Why project `ident` cannot take a new session: it is read-only or
/// archived. `None` when it can.
fn closed_reason(ident: &str) -> Result<Option<String>, String> {
    let project = saved_project(ident)?;
    Ok(if crate::core::project_is_read_only(&project)? {
        Some(format!("The project {} is read-only, so it cannot take a new session.", project.name))
    } else if crate::core::project_is_archived(&project)? {
        Some(format!("The project {} is archived, so it cannot take a new session.", project.name))
    } else {
        None
    })
}

/// The project `asked` names, or the asker's own when it names none, among
/// the asker's own project and those in the groups it joined. Refuses one
/// that cannot take a new session. Blocks.
fn requested_place(own: &str, asked: Option<&str>) -> Result<Place, String> {
    let projects = crate::mcp::own_and_joined_projects(own)?;
    let own_closed = closed_reason(&projects[0].ident)?;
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
                    let open = projects.iter().skip(usize::from(own_closed.is_some()));
                    let names: Vec<&str> = open.map(|p| p.name.as_str()).collect();
                    return Err(format!(
                        "A session here can ask for a new one only in this project or a project in a group it joined, and not in one that is read-only or archived. {}",
                        if names.is_empty() { "There is none now.".to_string() } else { format!("Choose one of: {}.", names.join(", ")) }
                    ));
                }
                many => {
                    let keys: Vec<&str> = many.iter().map(|p| p.ident.as_str()).collect();
                    return Err(format!("More than one project has that name. Pass its key, one of: {}.", keys.join(", ")));
                }
            }
        }
    };
    if let Some(reason) = own_closed.filter(|_| found.ident == projects[0].ident) {
        return Err(reason);
    }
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

/// Refuse a request that session `asker` may not make or that cannot start
/// now: an orchestrator directs the asker, the project is out of its reach,
/// closed, renamed or moved, its folder is not trusted, or the agent's CLI
/// is turned off or not ready. Checked when the agent asks and again when
/// the user approves. Blocks.
fn check_startable(asker: &SessionRecord, request: &SessionRequest, trust: &TrustStore) -> Result<(), String> {
    check_may_request(asker)?;
    let place = requested_place(&asker.project, Some(&request.project))?;
    let folder = PathBuf::from(&place.folder);
    if (&place.key, &place.name, &place.folder) != (&request.project, &request.project_name, &request.folder) {
        return Err(format!(
            "The project {} was moved or renamed since the agent asked. It is now {} in {}. Ask the agent to request the session again.",
            request.project_name, place.name, place.folder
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
    let settings = crate::core::read_settings()?;
    check_cli_enabled(&settings, request.agent)?;
    let plans = &setup::cli_settings(&settings, request.agent).plans;
    let label = request.plan.as_ref().and_then(|id| plans.iter().find(|p| p.id == *id)).map(|p| p.label.clone());
    if label != request.plan_label {
        return Err("The plan was renamed or removed since the agent asked. Ask the agent to request the session again.".into());
    }
    setup::ready_program(request.agent, request.plan.as_deref()).map(|_| ())
}

/// Refuse an agent the user turned off for new sessions.
fn check_cli_enabled(settings: &crate::core::Settings, agent: AgentKind) -> Result<(), String> {
    if setup::cli_settings(settings, agent).enabled {
        return Ok(());
    }
    Err(format!("{} is turned off in Settings > Coding agents", agent.label()))
}

/// The folder an approved request runs in, with the branch and details of
/// the worktree made for it. Makes the worktree.
/// Blocks.
fn requested_folder(asker: &SessionRecord, request: &SessionRequest) -> Result<(PathBuf, Option<(String, WorkerWorktree)>), String> {
    let trust = TrustStore::default_location()?;
    check_startable(asker, request, &trust)?;
    let project_dir = PathBuf::from(&request.folder);
    if !request.worktree {
        return Ok((project_dir, None));
    }
    let project = saved_project(&request.project)?;
    let branch = worktree_branch();
    let made = worker_worktree(&project, &project_dir, request.repository.as_deref(), &trust, &branch)?;
    Ok((made.folder.clone(), Some((branch, made))))
}

#[cfg(test)]
#[path = "session_requests_tests.rs"]
mod tests;
