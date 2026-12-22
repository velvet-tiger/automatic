//! New sessions an agent asks the user to start.
//!
//! An ordinary session gets two tools from a local MCP endpoint:
//! `start_session` records a request, and `list_session_requests` says how
//! the user answered. Neither starts anything. The request becomes a card
//! in the chat, drawn by Automatic, and only the user's press of Start
//! session, a Tauri command that calls [`RequestBook::answer`], starts the
//! session. The window sends back the request it showed, and only that exact
//! request starts. The agent CLI's own permission prompt is not the gate, because
//! Allow all turns it off. So the CLI is told to allow the tools, and the
//! user is asked exactly once, in every mode.
//!
//! `start_session` returns at once instead of waiting for the user, who may
//! be away for longer than a CLI lets a tool call run.
//!
//! Requests live in the asking session's transcript, as
//! [`SessionEvent::SessionRequested`] and the events that follow it.
//! Nothing else stores them, so they survive a restart. [`requests_in`]
//! reads them back.
//!
//! A request counts as started only once the new agent CLI has opened a
//! session of its own and holds the brief ([`Progress::Taken`]). A CLI that
//! fails first reopens the card with its error. One that has not answered
//! after [`CONFIRM_LIMIT`] is left running, since a CLI can be that slow:
//! the card then says the start is not confirmed, and closes by itself when
//! the CLI answers.
//!
//! Orchestrator runs have tools of their own and their workers are bound by
//! their orchestrator's limits, so neither gets these tools.
//!
//! [`RequestBook`] holds the rules and reaches the app through
//! [`RequestHost`], so tests drive it without one.

use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::handler::server::tool::{Extension, ToolRouter};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler};
use serde::Deserialize;
use serde_json::json;

use super::choice::{ModelChoice, ModelOption};
use super::events::{PromptOrigin, SessionEvent, SessionRequest, SessionRequestOutcome};
use super::extra_mcp::{ExtraServer, SecretHeader};
use super::mode::PermissionMode;
use super::transcript::TITLE_CHARS;
use super::AgentKind;
use crate::core::{SessionChoice, SessionDefaults};
use crate::orchestrators::endpoint::{Endpoint, Grants};
use crate::orchestrators::tools::{one_line, shown_text};

/// The MCP server's name in the agent's config.
pub const SERVER_NAME: &str = "automatic-sessions";

/// The most requests one session may have open at a time, so an agent in a
/// loop cannot bury the chat in cards.
pub const MAX_OPEN: usize = 3;

/// How long an approval waits for the new agent CLI to open its session.
/// Claude Code can take tens of seconds to start.
pub const CONFIRM_LIMIT: Duration = Duration::from_secs(60);

/// How often a start is looked at while it is not confirmed.
const CONFIRM_POLL: Duration = Duration::from_millis(500);

/// The most blank lines in a row the brief may hold, and the most spaces or
/// tabs in a row in any text. More could push words out of the card's view.
const MAX_BLANK_LINES: usize = 3;
const MAX_SPACES: usize = 100;

/// Work on the app's side of a [`RequestHost`].
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

// ── Requests in a transcript ─────────────────────────────────────────────

/// One request, as the transcript leaves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestState {
    pub request: SessionRequest,
    /// Why the last approved start failed, while the request is open.
    pub error: Option<String>,
    /// The user approved it, and its session runs but has not confirmed.
    pub starting: bool,
    /// `None`: it still waits for the user.
    pub outcome: Option<SessionRequestOutcome>,
}

/// The session requests in `events`, in the order asked. Pure.
pub fn requests_in(events: &[SessionEvent]) -> Vec<RequestState> {
    let mut requests: Vec<RequestState> = Vec::new();
    for event in events {
        match event {
            SessionEvent::SessionRequested { request } => {
                requests.push(RequestState { request: request.clone(), error: None, starting: false, outcome: None })
            }
            SessionEvent::SessionRequestFailed { request_id, error } => {
                for state in requests.iter_mut().filter(|r| r.request.request_id == *request_id) {
                    state.error = Some(error.clone());
                    state.starting = false;
                }
            }
            SessionEvent::SessionRequestStarting { request_id } => {
                for state in requests.iter_mut().filter(|r| r.request.request_id == *request_id) {
                    state.error = None;
                    state.starting = true;
                }
            }
            SessionEvent::SessionRequestClosed { request_id, outcome, .. } => {
                for state in requests.iter_mut().filter(|r| r.request.request_id == *request_id) {
                    state.error = None;
                    state.starting = false;
                    state.outcome = Some(outcome.clone());
                }
            }
            _ => {}
        }
    }
    requests
}

/// The ids of the requests in `events` that still wait for the user.
pub fn open_request_ids(events: &[SessionEvent]) -> Vec<String> {
    requests_in(events).into_iter().filter(|r| r.outcome.is_none()).map(|r| r.request.request_id).collect()
}

/// How far the session of an approved request has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// There is no such session.
    Absent,
    /// It runs, and its CLI has not opened a session of its own yet.
    Waiting,
    /// Its CLI has a session and the brief.
    Taken,
    /// It ended or was blocked before that, with the CLI's error.
    Failed(String),
}

/// How far the session with the saved `events` has come. `running`: its CLI
/// still runs, read before the events were. Claude opens its session only
/// once it has a message, and Codex and Cursor take a message before they
/// have one, so neither the brief nor the CLI's session is enough alone.
/// Errors when the session holds a message that did not come from a session
/// request: it is another session with the same id. Pure.
pub fn progress_in(events: &[SessionEvent], running: bool) -> Result<Progress, String> {
    let mut briefed = false;
    let mut opened = false;
    let mut blocked = false;
    let mut problem = None;
    for event in events {
        match event {
            SessionEvent::UserPrompt { origin: Some(PromptOrigin::Session { .. }), .. } => briefed = true,
            SessionEvent::UserPrompt { .. } if !briefed => {
                return Err("Another session already has this request's id, so nothing was started".into());
            }
            SessionEvent::Started { .. } => opened = true,
            SessionEvent::AuthRequired { hint } => (blocked, problem) = (true, Some(hint.clone())),
            SessionEvent::Error { message } => problem = Some(message.clone()),
            SessionEvent::TurnEnded { message, .. } => {
                blocked = true;
                problem = problem.or_else(|| message.clone());
            }
            SessionEvent::Exited { .. } => blocked = true,
            _ => {}
        }
        if briefed && opened {
            return Ok(Progress::Taken);
        }
    }
    if blocked || !running {
        return Ok(Progress::Failed(problem.unwrap_or_else(|| "The agent ended before it took the brief".into())));
    }
    Ok(Progress::Waiting)
}

// ── What the agent asks for ──────────────────────────────────────────────

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct StartSessionParams {
    /// A short name for the work, on one line. The session list shows it.
    pub title: String,
    /// The new session's first message: a complete brief. The new agent
    /// sees none of this conversation, so give the goal, the files, what
    /// you found and how to check the result.
    pub prompt: String,
    /// Why this needs its own session, in one line, for the user.
    pub reason: String,
    /// The project to start in, by name or key. Leave out for this
    /// session's own project. Any other must be in a project group this
    /// project joined.
    #[serde(default)]
    pub project: Option<String>,
    /// claude, codex or cursor. Leave out for this session's own agent.
    #[serde(default)]
    pub agent: Option<String>,
    /// The model id. Leave out unless the user named one.
    #[serde(default)]
    pub model: Option<String>,
    /// The effort level. Leave out unless the user named one.
    #[serde(default)]
    pub effort: Option<String>,
    /// Start in a new git worktree. Default true. False works in the
    /// project folder itself, beside any other work there.
    #[serde(default)]
    pub worktree: Option<bool>,
    /// For a project whose folder is not a git repository: the name of the
    /// repository inside it to make the worktree from.
    #[serde(default)]
    pub repository: Option<String>,
}

/// The session that asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asker {
    pub agent: AgentKind,
    pub plan: Option<String>,
}

/// The project a request names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub key: String,
    pub name: String,
    pub folder: String,
    /// The folder is a git repository's main checkout.
    pub is_repository: bool,
    /// When it is not: the repositories directly inside it.
    pub repositories: Vec<String>,
}

/// The agent and plan a request runs on: the asked agent, or the asker's
/// own. The asker's own agent keeps the asker's plan. Another agent runs on
/// the plan the user's defaults name for it, else on its Default plan.
pub fn agent_and_plan(
    asked: Option<&str>,
    asker: &Asker,
    defaults: &SessionDefaults,
) -> Result<(AgentKind, Option<String>), String> {
    let agent = match given(asked) {
        Some(id) => AgentKind::parse(id)?,
        None => asker.agent,
    };
    let plan = if agent == asker.agent {
        asker.plan.clone()
    } else {
        defaults.plan.clone().filter(|_| AgentKind::from(defaults.agent) == agent)
    };
    Ok((agent, plan))
}

/// The request `params` makes, with every value worked out from the user's
/// `defaults` now. `plan` is the plan's id and label. The permission mode is
/// the user's default, or what the New session form uses when the agent does
/// not offer that one ([`PermissionMode::for_new_session`]). It is never
/// Allow all, and the agent has no say in it. Refuses what
/// [`check_settled`] refuses. Pure.
pub fn settle(
    params: &StartSessionParams,
    agent: AgentKind,
    plan: Option<(String, String)>,
    defaults: &SessionDefaults,
    place: Place,
    request_id: String,
) -> Result<SessionRequest, String> {
    let choice = settled_choice(params, agent, defaults);
    let permission_mode = PermissionMode::for_new_session(agent, PermissionMode::from(defaults.permission_mode));
    let worktree = params.worktree.unwrap_or(true);
    let repository = settled_repository(&place, given(params.repository.as_deref()), worktree)?;
    let (plan, plan_label) = plan.unzip();
    let request = SessionRequest {
        request_id,
        project: place.key,
        project_name: place.name,
        folder: place.folder,
        agent,
        plan,
        plan_label,
        model: choice.model,
        effort: choice.effort,
        model_unchecked: false,
        permission_mode,
        worktree,
        repository,
        title: params.title.trim().to_string(),
        prompt: params.prompt.trim().to_string(),
        reason: params.reason.trim().to_string(),
    };
    check_settled(&request)?;
    Ok(request)
}

/// Refuse a request that must never start, whoever wrote it: text that
/// could hide what it says, a model or effort that is not a plain name, and
/// Allow all or a mode the agent does not offer. Checked when the agent asks
/// and again when the user approves, because an agent that can write files
/// can edit the transcript in between. Pure.
pub fn check_settled(request: &SessionRequest) -> Result<(), String> {
    uuid::Uuid::parse_str(&request.request_id).map_err(|_| "The request has no valid id")?;
    let line = |what: &str, text: &str| one_line(what, text).and_then(|text| check_visible(what, text));
    line("title", &request.title)?;
    if request.title.chars().count() > TITLE_CHARS {
        return Err(format!("`title` can be at most {} characters", TITLE_CHARS));
    }
    check_visible("prompt", shown_text("prompt", &request.prompt)?)?;
    line("reason", &request.reason)?;
    line("project name", &request.project_name)?;
    if let Some(repository) = &request.repository {
        line("repository", repository)?;
    }
    ModelChoice { model: request.model.clone(), effort: request.effort.clone() }.check(request.agent)?;
    if request.permission_mode == PermissionMode::AllowAll {
        return Err("A session an agent asked for cannot start in Allow all".into());
    }
    request.permission_mode.check(request.agent)
}

/// Refuse text with blanks that could make it look shorter than it is:
/// characters that draw as nothing or as a space but are not one, and long
/// runs of blank lines, spaces or tabs. Refused rather than rewritten, so
/// the agent sends what the user will read.
fn check_visible(what: &str, text: &str) -> Result<(), String> {
    if let Some(c) = text.chars().find(|c| draws_blank(*c)) {
        return Err(format!(
            "`{}` holds the character U+{:04X}, which draws as a blank. Use plain spaces.",
            what,
            u32::from(c)
        ));
    }
    let mut blank_lines = 0;
    let too_many = text.split('\n').any(|line| {
        blank_lines = if line.trim().is_empty() { blank_lines + 1 } else { 0 };
        blank_lines > MAX_BLANK_LINES
    });
    if too_many {
        return Err(format!("`{}` can hold at most {} blank lines in a row", what, MAX_BLANK_LINES));
    }
    let spaces = text.split(|c| c != ' ' && c != '\t').map(str::len).max().unwrap_or(0);
    if spaces > MAX_SPACES {
        return Err(format!("`{}` can hold at most {} spaces or tabs in a row", what, MAX_SPACES));
    }
    Ok(())
}

/// Whether `c` draws as nothing or as a space, without being a plain space,
/// tab or line break or one of the format characters refused elsewhere.
fn draws_blank(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00A0 | 0x034F | 0x115F | 0x1160 | 0x1680 | 0x17B4 | 0x17B5 | 0x2000..=0x200A | 0x202F | 0x205F | 0x2800 | 0x3000 | 0x3164 | 0xFFA0
    )
}

/// Whether the agent named a model or effort, which must then be checked
/// against the CLI's list. The user's own defaults are taken as they are.
pub fn names_a_choice(params: &StartSessionParams) -> bool {
    given(params.model.as_deref()).is_some() || given(params.effort.as_deref()).is_some()
}

/// Check the model and effort the agent named against `models`, the CLI's
/// list for the plan. Refuses one the list does not have, with those it
/// does. Returns false when an effort cannot be checked, because it goes
/// with a default model the list does not name. Pure.
pub fn check_choice(params: &StartSessionParams, request: &SessionRequest, models: &[ModelOption]) -> Result<bool, String> {
    let found = match &request.model {
        Some(id) => models.iter().find(|m| m.id == *id),
        None => models.iter().find(|m| m.is_default),
    };
    if given(params.model.as_deref()).is_some() && found.is_none() {
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        return Err(format!("{} does not offer that model. Choose one of: {}.", request.agent.label(), ids.join(", ")));
    }
    if given(params.effort.as_deref()).is_none() {
        return Ok(true);
    }
    match (found, &request.effort) {
        (Some(model), Some(effort)) if !model.efforts.contains(effort) => Err(if model.efforts.is_empty() {
            format!("The effort of {} cannot be set. Leave `effort` out.", model.label)
        } else {
            format!("{} does not offer that effort. Choose one of: {}.", model.label, model.efforts.join(", "))
        }),
        (found, _) => Ok(found.is_some()),
    }
}

/// `value`, trimmed, or `None` when it is missing or blank.
fn given(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

/// The asked model and effort, else the user's defaults for `agent`. The
/// default effort belongs to the default model, so an asked model does not
/// take it.
fn settled_choice(params: &StartSessionParams, agent: AgentKind, defaults: &SessionDefaults) -> ModelChoice {
    let saved: &SessionChoice = match agent {
        AgentKind::Claude => &defaults.claude,
        AgentKind::Codex => &defaults.codex,
        AgentKind::Cursor => &defaults.cursor,
    };
    let asked_model = given(params.model.as_deref()).map(str::to_string);
    let asked_effort = given(params.effort.as_deref()).map(str::to_string);
    let choice = match asked_model {
        Some(model) => ModelChoice { model: Some(model), effort: asked_effort },
        None => ModelChoice { model: saved.model.clone(), effort: asked_effort.or_else(|| saved.effort.clone()) },
    };
    if agent == AgentKind::Cursor {
        choice.for_cursor()
    } else {
        choice
    }
}

/// The repository inside `place` a worktree is made from, or `None` when
/// the folder is the repository or no worktree is wanted.
fn settled_repository(place: &Place, asked: Option<&str>, worktree: bool) -> Result<Option<String>, String> {
    if !worktree || place.is_repository {
        return match asked {
            Some(_) => Err("Leave `repository` out: it applies only to a new worktree in a project folder that is not a repository itself.".into()),
            None => Ok(None),
        };
    }
    if place.repositories.is_empty() {
        return Err(format!("{} is not a git repository, so it has no worktrees. Pass worktree: false.", place.name));
    }
    match asked.and_then(|name| place.repositories.iter().find(|r| *r == name)) {
        Some(found) => Ok(Some(found.clone())),
        None => Err(format!(
            "The folder of {} is not a git repository. Pass repository, one of: {}.",
            place.name,
            crate::orchestrators::tools::repository_list(&place.repositories)
        )),
    }
}

// ── The rules ────────────────────────────────────────────────────────────

/// What [`RequestBook`] needs from the app.
pub trait RequestHost: Send + Sync {
    /// The request session `asker` makes with `params`, checked and with
    /// every value settled. Changes nothing.
    fn prepare(&self, asker: String, params: StartSessionParams) -> Pending<'_, SessionRequest>;
    /// Session `id`'s saved events, in order.
    fn events(&self, id: String) -> Pending<'_, Vec<SessionEvent>>;
    /// Save `event` in session `id`'s transcript, running or not.
    fn record(&self, id: String, event: SessionEvent) -> Pending<'_, ()>;
    /// Start the session `request` describes, as session
    /// `request.request_id`, and send it its brief, without waiting for the
    /// CLI to open its session. On failure nothing is left running.
    fn start(&self, asker: String, request: SessionRequest) -> Pending<'_, ()>;
    /// How far session `id` has come. Changes nothing.
    fn progress(&self, id: String) -> Pending<'_, Progress>;
    /// End and remove session `id`, which never took its brief, with the
    /// worktree made for it. Errors with what had to be left behind.
    fn discard(&self, id: String) -> Pending<'_, ()>;
}

/// How long an approval waits for the new session, and how often it looks.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub limit: Duration,
    pub poll: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { limit: CONFIRM_LIMIT, poll: CONFIRM_POLL }
    }
}

/// The session requests of every session.
pub struct RequestBook {
    host: Arc<dyn RequestHost>,
    /// Held from counting a session's open requests to recording one more.
    asking: tokio::sync::Mutex<()>,
    /// The requests being answered now, by id.
    answering: Mutex<HashSet<String>>,
    /// The requests whose unconfirmed start is being watched, by id.
    watching: Mutex<HashSet<String>>,
    timing: Timing,
}

/// Marks a request as being answered until dropped.
struct Claim<'a> {
    book: &'a RequestBook,
    request_id: String,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.book.answering.lock().unwrap().remove(&self.request_id);
    }
}

impl RequestBook {
    pub fn new(host: Arc<dyn RequestHost>) -> Self {
        Self::with_timing(host, Timing::default())
    }

    /// [`RequestBook::new`], with its own waits.
    pub fn with_timing(host: Arc<dyn RequestHost>, timing: Timing) -> Self {
        Self { host, asking: tokio::sync::Mutex::new(()), answering: Mutex::default(), watching: Mutex::default(), timing }
    }

    /// Record the request session `asker` makes, for the user to answer.
    /// Starts nothing. Asking again for the same work while it is open, as a
    /// retried tool call does, returns the open request.
    pub async fn ask(&self, asker: &str, params: StartSessionParams) -> Result<SessionRequest, String> {
        let request = self.host.prepare(asker.to_string(), params).await?;
        let _asking = self.asking.lock().await;
        let open: Vec<SessionRequest> = self
            .list(asker)
            .await?
            .into_iter()
            .filter(|state| state.outcome.is_none())
            .map(|state| state.request)
            .collect();
        let same = |other: &&SessionRequest| {
            other.project == request.project && other.title == request.title && other.prompt == request.prompt
        };
        if let Some(existing) = open.iter().find(same) {
            return Ok(existing.clone());
        }
        if open.len() >= MAX_OPEN {
            return Err(format!(
                "This session already has {} requests waiting for the user. Wait for an answer before you ask for more.",
                MAX_OPEN
            ));
        }
        self.host.record(asker.to_string(), SessionEvent::SessionRequested { request: request.clone() }).await?;
        Ok(request)
    }

    /// Every request session `asker` made, in the order asked.
    pub async fn list(&self, asker: &str) -> Result<Vec<RequestState>, String> {
        Ok(requests_in(&self.host.events(asker.to_string()).await?))
    }

    /// The user's answer to `shown`, the request as the card showed it, in
    /// session `asker`. `approve` starts the session and returns its id, or
    /// `None` while its start is not confirmed. Only the user's click may
    /// reach this: no tool calls it. A start that fails is recorded on the
    /// request, which stays open.
    ///
    /// An approval is refused when the transcript no longer holds exactly
    /// what was shown, or holds the id twice.
    pub async fn answer(self: &Arc<Self>, asker: &str, shown: &SessionRequest, approve: bool) -> Result<Option<String>, String> {
        let _claim = self.claim(&shown.request_id)?;
        let saved: Vec<RequestState> = self
            .list(asker)
            .await?
            .into_iter()
            .filter(|state| state.request.request_id == shown.request_id)
            .collect();
        let state = saved.first().ok_or("This session has no such request")?;
        if state.outcome.is_some() {
            return Err("You already answered this request".into());
        }
        if !approve {
            return self.decline(asker, shown).await;
        }
        if saved.len() > 1 || state.request != *shown {
            return Err("This request changed after the card was shown, so nothing was started. Choose Not now, and ask the agent to request the session again.".into());
        }
        check_settled(shown)?;
        self.approve(asker, shown, state.starting).await
    }

    /// Decline `request`. A session an earlier approval made is not left
    /// behind: one that took its brief counts as started after all, and any
    /// other is removed.
    async fn decline(&self, asker: &str, request: &SessionRequest) -> Result<Option<String>, String> {
        match self.host.progress(request.request_id.clone()).await? {
            Progress::Taken => return Ok(Some(self.close_started(asker, request).await)),
            Progress::Absent => {}
            Progress::Waiting | Progress::Failed(_) => {
                if let Err(error) = self.host.discard(request.request_id.clone()).await {
                    return Err(self.failed(asker, request, error).await);
                }
            }
        }
        self.host.record(asker.to_string(), closed(request, SessionRequestOutcome::Declined)).await?;
        Ok(None)
    }

    /// Start `request`'s session, or pick up the one an earlier approval
    /// left, and wait for its CLI. `starting`: the transcript already says
    /// that its start is not confirmed.
    async fn approve(self: &Arc<Self>, asker: &str, request: &SessionRequest, starting: bool) -> Result<Option<String>, String> {
        let id = &request.request_id;
        let begun = match self.host.progress(id.clone()).await? {
            Progress::Taken | Progress::Waiting => Ok(()),
            Progress::Absent => self.host.start(asker.to_string(), request.clone()).await,
            Progress::Failed(_) => match self.host.discard(id.clone()).await {
                Ok(()) => self.host.start(asker.to_string(), request.clone()).await,
                Err(e) => Err(e),
            },
        };
        if let Err(error) = begun {
            return Err(self.failed(asker, request, error).await);
        }
        let deadline = tokio::time::Instant::now() + self.timing.limit;
        loop {
            let progress = self.host.progress(id.clone()).await?;
            if let Some(result) = self.conclude(asker, request, progress).await {
                return result.map(Some);
            }
            if tokio::time::Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(self.timing.poll).await;
        }
        if !starting {
            self.host.record(asker.to_string(), SessionEvent::SessionRequestStarting { request_id: id.clone() }).await?;
        }
        self.watch(asker.to_string(), request.clone());
        Ok(None)
    }

    /// Record how a start came out: the new session's id, or why it failed.
    /// `None`: it is not decided yet.
    async fn conclude(&self, asker: &str, request: &SessionRequest, progress: Progress) -> Option<Result<String, String>> {
        let error = match progress {
            Progress::Waiting => return None,
            Progress::Taken => return Some(Ok(self.close_started(asker, request).await)),
            Progress::Absent => "The new session was deleted before it took its brief".to_string(),
            Progress::Failed(error) => match self.host.discard(request.request_id.clone()).await {
                Ok(()) => error,
                Err(left) => format!("{}. {}", error.trim_end_matches('.'), left),
            },
        };
        Some(Err(self.failed(asker, request, error).await))
    }

    /// Keep looking at a start that was not confirmed in time, so the card
    /// closes or shows the error by itself. Ends when the request is decided,
    /// by this or by the user, which happens at the latest when the new
    /// session ends. An app restart ends it too: the card can then be asked
    /// to check again. Does nothing while the request is watched already.
    fn watch(self: &Arc<Self>, asker: String, request: SessionRequest) {
        if !self.watching.lock().unwrap().insert(request.request_id.clone()) {
            return;
        }
        let book = Arc::clone(self);
        tokio::spawn(async move {
            book.watch_until_decided(&asker, &request).await;
            book.watching.lock().unwrap().remove(&request.request_id);
        });
    }

    async fn watch_until_decided(&self, asker: &str, request: &SessionRequest) {
        loop {
            tokio::time::sleep(self.timing.poll).await;
            // The user is answering the card right now.
            let Ok(_claim) = self.claim(&request.request_id) else { continue };
            match self.look(asker, request).await {
                Ok(false) => {}
                Ok(true) => return,
                Err(e) => {
                    eprintln!("[automatic] stopped watching the start of session {}: {}", request.request_id, e);
                    return;
                }
            }
        }
    }

    /// One look at a watched start. Returns whether it is decided.
    async fn look(&self, asker: &str, request: &SessionRequest) -> Result<bool, String> {
        let waits = |state: &RequestState| state.request.request_id == request.request_id && state.starting;
        if !self.list(asker).await?.iter().any(waits) {
            return Ok(true);
        }
        let progress = self.host.progress(request.request_id.clone()).await?;
        Ok(self.conclude(asker, request, progress).await.is_some())
    }

    /// Close `request` as started. Returns the session's id.
    async fn close_started(&self, asker: &str, request: &SessionRequest) -> String {
        let session_id = request.request_id.clone();
        let started = closed(request, SessionRequestOutcome::Started { session_id: session_id.clone() });
        if let Err(e) = self.host.record(asker.to_string(), started).await {
            // The session runs. The card stays, and pressing it again finds
            // the session by its id instead of starting another.
            eprintln!("[automatic] could not record an approved session request in {}: {}", asker, e);
        }
        session_id
    }

    /// Record that `request` failed with `error`, and return it.
    async fn failed(&self, asker: &str, request: &SessionRequest, error: String) -> String {
        let failed = SessionEvent::SessionRequestFailed { request_id: request.request_id.clone(), error: error.clone() };
        if let Err(e) = self.host.record(asker.to_string(), failed).await {
            eprintln!("[automatic] could not record a failed session request in {}: {}", asker, e);
        }
        error
    }

    fn claim(&self, request_id: &str) -> Result<Claim<'_>, String> {
        if !self.answering.lock().unwrap().insert(request_id.to_string()) {
            return Err("This request is being answered already".into());
        }
        Ok(Claim { book: self, request_id: request_id.to_string() })
    }
}

/// The event that closes `request` with `outcome`.
fn closed(request: &SessionRequest, outcome: SessionRequestOutcome) -> SessionEvent {
    SessionEvent::SessionRequestClosed { request_id: request.request_id.clone(), title: request.title.clone(), outcome }
}

// ── The tools ────────────────────────────────────────────────────────────

/// What a token allows: asking as one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionGrant {
    pub session_id: String,
}

/// The rmcp handler the endpoint serves. It acts as the session in the
/// [`SessionGrant`] the endpoint put on the HTTP request.
#[derive(Clone)]
pub struct SessionRequestsMcp {
    tool_router: ToolRouter<Self>,
    book: Arc<RequestBook>,
}

fn reply(result: Result<String, String>) -> Result<CallToolResult, McpError> {
    Ok(match result {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(text) => CallToolResult::error(vec![ContentBlock::text(text)]),
    })
}

fn grant_of(parts: &http::request::Parts) -> Result<SessionGrant, McpError> {
    parts
        .extensions
        .get::<SessionGrant>()
        .cloned()
        .ok_or_else(|| McpError::invalid_request("This call carries no session token", None))
}

/// What the agent hears after it asked.
fn asked_text(request: &SessionRequest) -> String {
    format!(
        "Asked the user to approve \"{}\" in {}. The session has NOT started. Only the user can start it, from \
         the card in the chat, and they may decline. Do not wait and do not say it started. Carry on with \
         your own work. Call list_session_requests later if you need the answer. Request id: {}",
        request.title, request.project_name, request.request_id
    )
}

/// The status tool's reply: the requests as JSON.
fn states_text(states: &[RequestState]) -> String {
    let rows: Vec<serde_json::Value> = states
        .iter()
        .map(|state| {
            let (status, session_id) = match &state.outcome {
                None if state.starting => ("approved, but the new session has not confirmed that it started", None),
                None => ("waiting for the user", None),
                Some(SessionRequestOutcome::Started { session_id }) => ("started", Some(session_id)),
                Some(SessionRequestOutcome::Declined) => ("declined", None),
            };
            json!({
                "requestId": state.request.request_id,
                "title": state.request.title,
                "project": state.request.project_name,
                "status": status,
                "sessionId": session_id,
                "lastStartError": state.error,
            })
        })
        .collect();
    serde_json::Value::from(rows).to_string()
}

#[tool_router]
impl SessionRequestsMcp {
    pub fn new(book: Arc<RequestBook>) -> Self {
        Self { tool_router: Self::tool_router(), book }
    }

    #[tool(
        name = "start_session",
        description = "Ask the user to start a new agent session for separate work, such as an unrelated bug you found or a task the user wants run alongside this one. It does NOT start the session: Automatic shows the user a card with the whole brief, and only the user can start or decline it. It returns at once, so do not wait for the answer and never say the session started. Do not use it for part of your current task (do that yourself or with a subagent), and do not ask again after the user declined. The new agent sees nothing of this conversation, so the prompt must stand on its own. A session can have 3 requests open."
    )]
    async fn start_session(
        &self,
        Extension(parts): Extension<http::request::Parts>,
        params: Parameters<StartSessionParams>,
    ) -> Result<CallToolResult, McpError> {
        let grant = grant_of(&parts)?;
        reply(self.book.ask(&grant.session_id, params.0).await.map(|request| asked_text(&request)))
    }

    #[tool(
        name = "list_session_requests",
        description = "List the sessions this session asked the user to start with start_session, and whether each one waits for the user, started or was declined. Read only."
    )]
    async fn list_session_requests(
        &self,
        Extension(parts): Extension<http::request::Parts>,
    ) -> Result<CallToolResult, McpError> {
        let grant = grant_of(&parts)?;
        reply(self.book.list(&grant.session_id).await.map(|states| states_text(&states)))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for SessionRequestsMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Ask the user to start a new agent session for separate work with start_session. \
                 Nothing starts until the user approves it in Automatic.",
            )
    }
}

// ── Access for one launch ────────────────────────────────────────────────

/// The endpoint that serves the tools, started with the first session that
/// needs it. Held in Tauri state.
#[derive(Default)]
pub struct SessionTools {
    endpoint: tokio::sync::OnceCell<Endpoint<SessionGrant>>,
}

impl SessionTools {
    /// Start the endpoint, once. The private config files in `root` are
    /// removed first: no token has been given out yet, so every file there
    /// is left from an earlier run of the app. A failed start is tried
    /// again by the next call.
    pub async fn start(&self, book: Arc<RequestBook>, root: &Path) -> Result<&Endpoint<SessionGrant>, String> {
        self.endpoint
            .get_or_try_init(|| async {
                clear_config_files(root)?;
                Endpoint::serving(move || SessionRequestsMcp::new(Arc::clone(&book)), Arc::new(Grants::default())).await
            })
            .await
    }

    /// Access to the tools for one launch of session `session_id`.
    pub async fn access(&self, book: Arc<RequestBook>, root: &Path, session_id: &str) -> Result<SessionToolAccess, String> {
        let endpoint = self.start(book, root).await?;
        let grants = endpoint.grants();
        let token = grants.issue(SessionGrant { session_id: session_id.to_string() });
        Ok(SessionToolAccess {
            url: endpoint.url(),
            token,
            // A name of its own for each launch, so an old launch that ends
            // late cannot remove the file of the next one.
            config_file: root.join(format!("{}.json", uuid::Uuid::new_v4())),
            grants,
        })
    }
}

/// One launch's access to the tools. Dropping it revokes the token and
/// removes the private config file. The launch's event sink holds it, so it
/// goes when the session ends, and at once when the launch fails.
pub struct SessionToolAccess {
    url: String,
    token: String,
    config_file: PathBuf,
    grants: Arc<Grants<SessionGrant>>,
}

impl SessionToolAccess {
    /// The server to add to the launch. The CLI runs its tools without a
    /// prompt of its own, since Automatic asks the user.
    pub fn server(&self) -> ExtraServer {
        ExtraServer::Http {
            name: SERVER_NAME.into(),
            url: self.url.clone(),
            sse: false,
            headers: vec![SecretHeader { name: "Authorization".into(), prefix: "Bearer ".into(), value: self.token.clone() }],
            auto_approve: true,
        }
    }

    /// Store the CLI config `text`, which holds the token, where only the
    /// user can read it. Returns its path.
    pub fn write_config(&self, text: &str) -> Result<PathBuf, String> {
        if let Some(parent) = self.config_file.parent().and_then(Path::parent) {
            std::fs::create_dir_all(parent).map_err(|e| format!("Could not create {}: {}", parent.display(), e))?;
        }
        crate::orchestrators::record::write_private(&self.config_file, text)?;
        Ok(self.config_file.clone())
    }
}

impl Drop for SessionToolAccess {
    fn drop(&mut self) {
        self.grants.revoke(&self.token);
        match std::fs::remove_file(&self.config_file) {
            Ok(()) => {}
            // Only Claude needs the file.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!("[automatic] could not remove {}: {}", self.config_file.display(), e),
        }
    }
}

/// The folder for the private config files:
/// `<automatic dir>/agent-sessions/mcp`.
pub fn config_root() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("agent-sessions").join("mcp"))
}

/// Remove every config file in `root`. A folder that is not there is fine.
fn clear_config_files(root: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(root) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not clear {}: {}", root.display(), e)),
    }
}

#[cfg(test)]
#[path = "session_requests_tests.rs"]
pub(super) mod tests;
