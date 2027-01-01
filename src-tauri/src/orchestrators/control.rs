//! How orchestrators reach sessions.
//!
//! Tools and the run router act only through [`SessionControl`], so tests
//! drive them with a fake and the app implements it over the session
//! registry, the transcript store and the session start path
//! (`commands/orchestrators.rs`).

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use serde::Serialize;

use crate::agent_sessions::activity::SessionActivity;
use crate::agent_sessions::choice::ModelChoice;
use crate::agent_sessions::events::{Answers, EngineMessage, SessionEvent};
use crate::agent_sessions::hold::{HeldWith, HoldReason};
use crate::agent_sessions::mode::PermissionMode;
use crate::agent_sessions::AgentKind;

use super::record::{Orchestrator, Scope};
use super::work::Readiness;

/// A session call that waits on the agent.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// One project inside an orchestrator's scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeProject {
    /// The project's `local_key`, or its name while it has none.
    pub key: String,
    pub name: String,
    /// When the project folder is not a git repository: the names of the
    /// repositories directly inside it, from
    /// [`SessionControl::project_repositories`]. Filled only where a run
    /// needs them, at run start and in `orch_start_session`; empty
    /// elsewhere, and when the folder is a repository, holds none, or
    /// cannot be read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<String>,
}

/// A saved worker session, as an orchestrator sees it. Orchestrator runs
/// are never workers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerInfo {
    pub id: String,
    /// The project's key, as [`ScopeProject::key`] has it.
    pub project: String,
    pub title: Option<String>,
    pub agent: AgentKind,
    pub running: bool,
    /// What a running session is doing. `None` when it is not running.
    pub activity: Option<SessionActivity>,
    /// Whether a turn is in progress. A session whose subagent runs on
    /// after its turn is working with no turn. For the engine only.
    #[serde(skip)]
    pub turn_active: bool,
    /// Background tasks, other than subagents, that it has open. The agent
    /// starts a turn by itself when one ends.
    pub background_tasks: usize,
    /// How many of them the agent may be waiting for, for the window's
    /// counts. Orchestrators see and act on every open task.
    #[serde(skip)]
    pub awaited_background_tasks: usize,
    pub on_hold: bool,
    /// The user paused it. Orchestrators leave it alone until the user
    /// restarts it, as they do for the user's hold.
    pub paused: bool,
    pub archived: bool,
    /// The orchestrator that started it, if one did.
    pub orchestrator_id: Option<String>,
    pub external_ref: Option<String>,
    /// The branch of the worktree Automatic made for it, if any.
    pub branch: Option<String>,
    /// RFC 3339: when it was last sent a message.
    pub updated_at: String,
    /// RFC 3339: when what a running session is doing last changed, such
    /// as when its turn ended. `None` when it is not running.
    pub active_since: Option<String>,
    /// The permission mode it runs in now.
    pub permission_mode: PermissionMode,
    /// For a review worker: the session whose work it reviews.
    pub reviews: Option<String>,
    /// The orchestrator that put it on hold. `None` when it is not held, or
    /// the user held it.
    pub held_by: Option<String>,
    /// Why it is on hold. `None` when it is not held, or for a hold placed
    /// before reasons were recorded.
    pub hold_reason: Option<HoldReason>,
    /// What an orchestrator's hold cut off that it has not been told yet.
    /// Kept after a release until it takes a message.
    pub held_with: Option<HeldWith>,
}

impl WorkerInfo {
    /// RFC 3339: its last activity, the later of the last message it was
    /// sent and the last change in what it does. A turn that ran for an hour
    /// after its message ends long after `updated_at`.
    pub fn last_activity(&self) -> &str {
        let parse = super::ledger::parse_time;
        match self.active_since.as_deref() {
            Some(since) if parse(since).is_some_and(|s| parse(&self.updated_at).is_none_or(|u| s > u)) => since,
            _ => &self.updated_at,
        }
    }

    /// Whether its turn ended and something it started still runs: a
    /// subagent, or a background task such as a test run or a server. The
    /// agent starts a turn by itself when that ends.
    pub fn waits_on_own_work(&self) -> bool {
        match self.activity {
            Some(SessionActivity::Working) => !self.turn_active,
            Some(SessionActivity::Waiting) => self.background_tasks > 0,
            _ => false,
        }
    }

    /// Whether it uses one of its orchestrator's `max_live_workers` slots:
    /// it is working, waiting on a question or approval, or waiting on a
    /// background task that will start a turn when it ends. An idle worker,
    /// which waits only for a message, holds none.
    pub fn holds_slot(&self) -> bool {
        match self.activity {
            Some(SessionActivity::Working | SessionActivity::Question | SessionActivity::NeedsApproval) => true,
            Some(SessionActivity::Waiting) => self.background_tasks > 0,
            None => false,
        }
    }
}

/// Where a worker's work is in git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkPlace {
    /// The folder the worker runs in, usually its worktree.
    pub worktree: PathBuf,
    /// The branch checked out there.
    pub branch: Option<String>,
    /// The repository's main checkout, where merges happen.
    pub main_checkout: PathBuf,
    /// The branch the work merges into.
    pub target: Option<String>,
    pub readiness: Readiness,
}

/// A worker an orchestrator asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerStart {
    /// A project key inside the orchestrator's scope.
    pub project: String,
    /// The worker's first message.
    pub prompt: String,
    pub agent: AgentKind,
    /// The plan of `agent` it runs on, by id. `None`: the Default plan.
    pub plan: Option<String>,
    pub choice: ModelChoice,
    /// The permission mode it starts in, from the policy. Never Allow all.
    pub mode: PermissionMode,
    /// Start in a new worktree of the project instead of its folder.
    pub worktree: bool,
    /// The repository inside the project folder that the worktree is made
    /// from, by name from [`ScopeProject::repositories`]. Only for a project
    /// folder that is not a repository itself, and only with `worktree`.
    pub repository: Option<String>,
    /// Start in this worker's folder instead, for a review worker reading
    /// the author's work. Wins over `worktree`.
    pub folder_of: Option<String>,
    pub orchestrator_id: String,
    /// Shown in the worker's transcript as "Sent by <name>".
    pub orchestrator_name: String,
    pub external_ref: Option<String>,
    /// For a review worker: the session whose work it reviews.
    pub reviews: Option<String>,
    /// The session's title in the session list, the same as its work
    /// item's title.
    pub title: String,
}

/// How a run reaches the orchestrator tools.
#[derive(Clone, PartialEq, Eq)]
pub struct RunAccess {
    /// The local endpoint, `http://127.0.0.1:<port>/mcp`.
    pub url: String,
    /// The run's bearer token. Goes in the CLI's environment, never argv.
    pub token: String,
}

impl std::fmt::Debug for RunAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunAccess").field("url", &self.url).field("token", &"<redacted>").finish()
    }
}

/// A run to start.
#[derive(Debug, Clone)]
pub struct RunStart {
    pub orchestrator: Orchestrator,
    /// The session id the run gets. Its token is tied to it.
    pub run_id: String,
    pub access: RunAccess,
    /// The playbook, the rendered ledger and the new events.
    pub first_message: String,
    /// What the engine records beside the first message, for the chat.
    pub first_details: EngineMessage,
}

/// What went wrong while removing a merged worker's worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeProblem {
    /// The worktree is still there. False: it is gone, and a later step
    /// failed or some of its files are left.
    pub kept: bool,
    pub problem: String,
}

/// The orchestrator a message to a session comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSender {
    pub id: String,
    /// Its name, which the session's chat shows.
    pub name: String,
}

impl MessageSender {
    pub fn of(orchestrator: &super::record::Orchestrator) -> Self {
        Self { id: orchestrator.id.clone(), name: orchestrator.name.clone() }
    }
}

/// What orchestrators may do to sessions. Every method that takes a session
/// id acts on workers only; the tools check scope before they call.
pub trait SessionControl: Send + Sync {
    /// The projects in `scope`. A group lists its member projects.
    fn scope_projects(&self, scope: &Scope) -> Result<Vec<ScopeProject>, String>;
    /// The names of the repositories directly inside project `project`'s
    /// folder when the folder is not a repository itself, keeping only
    /// plain names (see `tools::plain_repository_name`). Empty when the
    /// folder is a repository or holds none. Blocks on the folder.
    fn project_repositories(&self, project: &str) -> Result<Vec<String>, String>;
    /// Whether the folder of project `project` is trusted for agent
    /// sessions. A project with no folder is an error. Blocks on the trust
    /// store.
    fn project_trusted(&self, project: &str) -> Result<bool, String>;
    /// Every saved worker session. Orchestrator runs are left out.
    fn workers(&self) -> Result<Vec<WorkerInfo>, String>;
    /// A session's saved events, in order.
    fn transcript(&self, session_id: &str) -> Result<Vec<SessionEvent>, String>;
    /// What a session's work needs next (the Next Step bar's git state), as
    /// JSON. `None` when it cannot be read.
    fn next_step(&self, session_id: &str) -> Option<serde_json::Value>;
    /// Start a worker, send it `prompt`, and return its session id. Refused
    /// in a folder the user has not trusted.
    fn start_worker(&self, start: WorkerStart) -> Pending<'_, String>;
    /// Send a running worker a message from orchestrator `from`, steering
    /// the worker if it is mid-turn.
    fn send(&self, session_id: String, text: String, from: MessageSender) -> Pending<'_, ()>;
    /// Answer an open question in a running worker.
    fn answer(&self, session_id: &str, request_id: &str, answers: Answers, from: &str) -> Result<(), String>;
    /// Where worker `session_id`'s work is in git. Blocks on git.
    fn work_place(&self, session_id: &str) -> Result<WorkPlace, String>;
    /// Whether the user has `session_id` open in a focused window now. An
    /// orchestrator does not answer a question the user is looking at.
    fn user_is_viewing(&self, session_id: &str) -> bool;
    /// Record `event` in a running worker's transcript, for provenance.
    fn notice(&self, session_id: &str, event: SessionEvent);
    /// End a worker if it runs and put it on hold for orchestrator `by`,
    /// recording `reason` and what the hold cut off on its record.
    fn hold_worker(&self, session_id: String, by: String, reason: HoldReason) -> Pending<'_, ()>;
    /// End the CLI of a worker the user paused, leaving it paused and on
    /// nobody's hold, so only the user's Restart sets it going again. A
    /// worker that is not running is left as it is.
    fn end_paused_worker(&self, session_id: String) -> Pending<'_, ()>;
    /// Take a worker off orchestrator `by`'s hold, and resume it if it can
    /// resume. Refused, changing nothing, unless `by` still holds it for
    /// `reason`. A failed resume leaves it held, so it can be tried again.
    /// What the hold cut off stays on the record. Sends nothing:
    /// [`super::tools::Toolbox::release_held`] tells it to carry on.
    fn release_worker(&self, session_id: String, by: String, reason: Option<HoldReason>) -> Pending<'_, ()>;
    /// An orchestrator is about to merge session `session_id`'s branch. A
    /// press of Merge by the user that still waits for it ends first.
    fn merge_starts(&self, _session_id: String) -> Pending<'_, ()> {
        Box::pin(async { Ok(()) })
    }
    /// End a worker if it runs and archive it.
    fn archive_worker(&self, session_id: String) -> Pending<'_, ()>;
    /// After an archived worker's branch is merged, remove the worktree
    /// Automatic made for it, and its branch, as archiving by hand does
    /// under the user's setting. Only for an author: a review runs in its
    /// author's worktree. Returns what went wrong, if anything did. Blocks on
    /// git, so never call it under a lock.
    fn remove_merged_worktree(&self, session_id: String) -> Pending<'_, Option<WorktreeProblem>>;
    /// What `agent` on `plan` (`None`: the Default plan) last reported
    /// about its weekly use, kept across restarts.
    fn plan_use(&self, agent: AgentKind, plan: Option<&str>) -> super::policy::PlanUse;
    /// Start a run with the orchestrator tools and send its first message.
    fn start_run(&self, start: RunStart) -> Pending<'_, ()>;
    /// Send a message to a live run, with what the engine records beside it.
    fn send_to_run(&self, run_id: String, text: String, details: EngineMessage) -> Pending<'_, ()>;
    /// End a run and wait for it to stop.
    fn stop_run(&self, run_id: String) -> Pending<'_, ()>;
}
