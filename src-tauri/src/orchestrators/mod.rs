//! Orchestrators: agent sessions that work on other sessions.
//!
//! See automatic-meta/general/plans/orchestrators/plan.md for the design.
//! An orchestrator is a durable record ([`record`]) with a ledger
//! ([`ledger`]) and a policy ([`policy`]). Short model sessions called runs
//! act for it ([`runs`]), through tools ([`tools`]) served on a local MCP
//! endpoint ([`endpoint`]) with a per-run token. Tools and runs reach
//! sessions through [`control::SessionControl`], which the app implements.
//!
//! Nothing here imports Tauri (plan decision D2), so the module can move
//! into a long-running CLI service with session supervision later. The
//! app's Tauri layer adds commands and UI only.
//!
//! Shown only when agents and orchestrators are both on (see
//! `Settings::orchestrators_active`). The endpoint and router start only
//! then, and stop acting when either setting turns off.

pub mod checks;
pub mod control;
pub mod endpoint;
pub mod engine;
pub mod ledger;
pub mod policy;
pub mod record;
pub mod repo;
pub mod requests;
pub mod runs;
pub mod tools;
pub mod untrusted;
pub mod work;
pub mod work_list;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::agent_sessions::choice::ModelChoice;
use crate::agent_sessions::events::{OrchestratorAction, SessionEvent, TurnStop};
use crate::agent_sessions::extra_mcp::{self, ExtraServer, SecretHeader};
use crate::agent_sessions::hold::HoldReason;
use crate::agent_sessions::launch::{self, LaunchSpec};
use crate::agent_sessions::mode::PermissionMode;
use crate::agent_sessions::registry::EventSink;
use crate::agent_sessions::waiting::WaitLoss;
use crate::agent_sessions::AgentKind;

use control::{SessionControl, WorkerInfo};
use policy::PlanUse;
use endpoint::{Endpoint, Grants};
use ledger::{Decision, LedgerStore};
use record::{Orchestrator, OrchestratorStore};
use runs::{Input, Router, RouterConfig};
use engine::Engine;
use tools::{MessageSink, RoutedMessage, SessionMessageParams, SessionSender, StageSink, Toolbox};
use work::WorkStore;

/// The MCP server name runs see the orchestrator tools under.
pub const TOOLS_SERVER: &str = "automatic_orchestrator";

/// The launch for a run in `folder`, with the orchestrator tools on
/// `access`. Blocks.
///
/// A run starts in its orchestrator's own folder, never a project's: it
/// acts on sessions, not code, and needs no project's hooks or settings.
/// That folder is not in the trust store, so it is checked here instead: it
/// must be an orchestrator run folder Automatic made, and hold no agent
/// settings of any kind. The run starts in `mode`, the orchestrator's
/// [`record::Policy::run_mode`]. The orchestrator tools never ask; other
/// tools ask as `mode` says. Claude loads no settings from the run folder,
/// so a file the run writes there cannot widen it
/// ([`isolate_run_settings`]). Allow all is refused.
///
/// The run also gets the library MCP servers named in `mcp_servers`, as a
/// project sync would write them (OAuth servers become `mcp-proxy` stubs).
/// No secret goes on its command line. For Claude they go in a config file
/// only the user can read, in a private folder outside the run folder,
/// removed when run `run_id` ends; for Codex in variables its shell cannot
/// see. See [`extra_mcp`].
#[allow(clippy::too_many_arguments)]
pub fn run_launch_spec(
    kind: AgentKind,
    plan: Option<&str>,
    folder: &Path,
    choice: &ModelChoice,
    mode: PermissionMode,
    access: &control::RunAccess,
    mcp_servers: &[String],
    run_id: &str,
) -> Result<LaunchSpec, String> {
    // A record edited by hand could name an agent the form refuses.
    record::refuse_orchestrator_agent(kind)?;
    // A saved policy never holds Allow all; a record edited by hand could.
    if mode == PermissionMode::AllowAll {
        return Err("The orchestrator's mode is Allow all, which orchestrators never run in. Change it in its settings.".into());
    }
    let root = OrchestratorStore::default_location()?;
    let id = folder
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{} is not an orchestrator run folder", folder.display()))?;
    if root.run_folder(id).ok().as_deref() != Some(folder) {
        return Err(format!("{} is not an orchestrator run folder", folder.display()));
    }
    // Made only inside an orchestrator folder that exists, so a run never
    // brings back a deleted orchestrator.
    record::ensure_child_folder(folder)?;
    // Two runs can reach this at once. The folder the other one made is fine.
    match std::fs::create_dir(folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && folder.is_dir() => {}
        Err(e) => return Err(format!("Could not create {}: {}", folder.display(), e)),
    }
    let settings = crate::agent_sessions::trust::scan_repo_settings(folder);
    if !settings.is_empty() {
        return Err(format!(
            "The orchestrator's run folder {} holds agent settings, so no run starts there. Remove them and try again.",
            folder.display()
        ));
    }
    let mut servers = vec![tools_server(access)];
    servers.extend(library_servers(mcp_servers)?);
    let (program, plan) = crate::agent_sessions::setup::ready_program(kind, plan)?;
    let private = root.private_file(id, run_id)?;
    let mut spec = isolate_run_settings(kind, launch::launch_spec(kind, program, folder, None, choice, mode, run_instructions())?)?
        .with_plan(kind, plan.as_ref());
    if let Some(plan) = &plan {
        // The Default plan's user rules and hooks apply to a run on a plan too.
        spec.args.extend(crate::sync::plan_homes::prepare_plan_launch(kind, plan)?);
    }
    spec.with_extra_servers(kind, &servers, |text| {
        record::write_private(&private, text)?;
        Ok(private.clone())
    })
}

/// The instructions a run's agent gets: only the fixed session text.
/// Nobody opens a run in the session window, so the window's facts and
/// behaviour block do not apply to it.
pub fn run_instructions() -> String {
    crate::agent_sessions::instructions::SESSION_INSTRUCTIONS.to_string()
}

/// `spec` with Claude told to load no settings from the run folder: only
/// the user's settings (`--setting-sources user`) and only the MCP servers
/// Automatic passes (`--strict-mcp-config`). Claude then also skips the
/// run folder's `CLAUDE.md`.
///
/// Why: [`run_launch_spec`] refuses agent settings in the run folder only
/// at launch, and Claude can load some settings, such as hooks and allow
/// rules, while a session runs. A run in Auto or Accept edits can write
/// files without asking, by its file tools or its shell, under any letter
/// case the file system folds. Ignoring the folder makes every such write
/// harmless, where path rules would have to catch each route. Codex needs
/// nothing here: it reads its config only at start, and the next launch
/// refuses a run folder that holds one.
fn isolate_run_settings(kind: AgentKind, mut spec: LaunchSpec) -> Result<LaunchSpec, String> {
    if kind != AgentKind::Claude {
        return Ok(spec);
    }
    let at = spec
        .args
        .iter()
        .position(|a| a == "--setting-sources")
        .ok_or("The Claude launch has no --setting-sources to narrow")?;
    let value = spec.args.get_mut(at + 1).ok_or("The Claude launch's --setting-sources has no value")?;
    *value = "user".into();
    spec.args.push("--strict-mcp-config".into());
    Ok(spec)
}

/// Remove run `run_id`'s private MCP config, if it has one.
pub fn remove_private_file(records: &OrchestratorStore, id: &str, run_id: &str) {
    let Ok(path) = records.private_file(id, run_id) else { return };
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("[automatic] could not remove {}: {}", path.display(), e),
    }
}

/// A plan's weekly use as an agent last reported it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeeklyUse {
    /// 0 to 100.
    pub percent: f64,
    /// When the weekly window resets, in Unix seconds, if the agent said.
    #[serde(default)]
    pub resets_at: Option<i64>,
}

impl WeeklyUse {
    /// The use as of `now` (Unix seconds). Once the window has reset, the
    /// old figure no longer holds and nothing is used yet: 0%, until a
    /// fresh report arrives.
    pub fn at(&self, now: i64) -> f64 {
        match self.resets_at {
            Some(reset) if reset <= now => 0.0,
            _ => self.percent,
        }
    }
}

/// What an agent last reported about its plan's weekly use.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KnownUse {
    /// It reported usage, with no weekly limit in it.
    NoWeeklyLimit,
    /// It reported a weekly limit.
    Weekly(WeeklyUse),
}

impl KnownUse {
    /// What a usage report with `limits` adds to what was `known`, or
    /// `None` when it adds nothing. "No weekly limit" is recorded only from
    /// a report of the plan's main limits that has no weekly window; a
    /// snapshot of only a model's or a side limit says nothing about the
    /// plan. A weekly figure is never hidden by a later report without one.
    pub fn merged(known: Option<KnownUse>, limits: &[crate::agent_sessions::usage::UsageLimit]) -> Option<KnownUse> {
        if let Some(weekly) = weekly_percent(limits) {
            return Some(KnownUse::Weekly(weekly));
        }
        let main: Vec<_> = limits.iter().filter(|l| is_main_limit(l)).collect();
        match known {
            Some(KnownUse::Weekly(_)) => None,
            _ if main.is_empty() => None,
            _ => Some(KnownUse::NoWeeklyLimit),
        }
    }

    /// The plan use the policy checks, as of `now` (Unix seconds).
    pub fn at(&self, now: i64) -> PlanUse {
        match self {
            KnownUse::NoWeeklyLimit => PlanUse::NoWeeklyLimit,
            KnownUse::Weekly(weekly) => PlanUse::Used(weekly.at(now)),
        }
    }
}

/// Whether `limit` is one of the plan's main limits, not one model's
/// (Claude names the model) or a side limit (Codex labels those with the
/// limit's name and a `·`).
fn is_main_limit(limit: &crate::agent_sessions::usage::UsageLimit) -> bool {
    limit.model.is_none() && !limit.label.contains(" · ")
}

/// The highest weekly plan use in `limits`, or `None` when the agent
/// reported no weekly limit.
pub fn weekly_percent(limits: &[crate::agent_sessions::usage::UsageLimit]) -> Option<WeeklyUse> {
    const WEEK_MINUTES: u64 = 7 * 24 * 60;
    limits
        .iter()
        .filter(|l| l.window_minutes == Some(WEEK_MINUTES))
        .map(|l| WeeklyUse { percent: l.percent, resets_at: l.resets_at })
        .fold(None, |max: Option<WeeklyUse>, u| match max {
            Some(m) if m.percent >= u.percent => Some(m),
            _ => Some(u),
        })
}

/// Whose weekly use a figure is: an agent on one plan. Each plan is its own
/// account with its own limits. Written as the agent id for the Default
/// plan, as files saved before plans existed have it, and as
/// `<agent>:<plan id>` for another plan.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsageKey {
    pub agent: AgentKind,
    /// `None`: the Default plan.
    pub plan: Option<String>,
}

impl UsageKey {
    pub fn new(agent: AgentKind, plan: Option<&str>) -> Self {
        Self { agent, plan: plan.map(str::to_string) }
    }
}

impl serde::Serialize for UsageKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.plan {
            None => serializer.serialize_str(self.agent.id()),
            Some(plan) => serializer.serialize_str(&format!("{}:{}", self.agent.id(), plan)),
        }
    }
}

impl<'de> serde::Deserialize<'de> for UsageKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let (agent, plan) = match text.split_once(':') {
            Some((agent, plan)) if crate::core::is_plan_id(plan) => (agent, Some(plan.to_string())),
            Some(_) => return Err(serde::de::Error::custom(format!("'{}' is not an agent and plan", text))),
            None => (text.as_str(), None),
        };
        Ok(Self { agent: AgentKind::parse(agent).map_err(serde::de::Error::custom)?, plan })
    }
}

/// The file the last known weekly use is kept in, so the limit holds after
/// a restart: `<automatic dir>/orchestrators/usage.json`.
fn usage_file() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("orchestrators").join("usage.json"))
}

/// The plan use kept in `path`. A missing file is none. Blocks.
pub fn load_usage(path: &Path) -> Result<HashMap<UsageKey, KnownUse>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("The plan use file {} is damaged: {}", path.display(), e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
    }
}

/// Keep `usage`, copy number `generation`, in `path`. Blocks. One save at
/// a time, and a copy older than the last one written is dropped, so a
/// late save never puts back an older figure.
pub fn save_usage(path: &Path, usage: &HashMap<UsageKey, KnownUse>, generation: u64) -> Result<(), String> {
    static LAST_WRITTEN: Mutex<u64> = Mutex::new(0);
    save_usage_after(path, usage, generation, &LAST_WRITTEN)
}

/// [`save_usage`], with the last written copy's number in `last_written`.
fn save_usage_after(path: &Path, usage: &HashMap<UsageKey, KnownUse>, generation: u64, last_written: &Mutex<u64>) -> Result<(), String> {
    let mut last = last_written.lock().unwrap();
    if generation <= *last {
        return Ok(());
    }
    let folder = path.parent().ok_or_else(|| format!("{} has no folder", path.display()))?;
    std::fs::create_dir_all(folder).map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
    let text = serde_json::to_string_pretty(usage).map_err(|e| format!("Could not encode the plan use: {}", e))?;
    record::write_atomic(path, &text)?;
    *last = generation;
    Ok(())
}

/// The orchestrator tools on `access`, allowed without asking.
fn tools_server(access: &control::RunAccess) -> ExtraServer {
    ExtraServer::Http {
        name: TOOLS_SERVER.into(),
        url: access.url.clone(),
        sse: false,
        headers: vec![SecretHeader { name: "Authorization".into(), prefix: "Bearer ".into(), value: access.token.clone() }],
        auto_approve: true,
    }
}

/// The library servers `names`, with their real `env` and header values. No
/// agent config file gets them. A Codex run gets them in its environment. A
/// Claude run is the one exception to "no value in a file": its CLI reads them
/// from a `--mcp-config` file (`extra_mcp`), which only this user can read, in
/// a folder only this user can open. It is removed when the run ends, and
/// leftovers are cleared at startup.
///
/// Refuses a name that is not in the library, or that sync would leave out
/// (blocked, or kept for one project), so a run never starts without a server
/// it was given.
fn library_servers(names: &[String]) -> Result<Vec<ExtraServer>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let configs = crate::sync::load_mcp_server_configs(names)?;
    let built = crate::sync::build_servers_with_values(names, &configs)?;
    names
        .iter()
        .map(|name| {
            let config = built.get(name).ok_or_else(|| {
                format!("The MCP server '{}' is not in the library, or cannot be used outside its project. For an integration's account, attach the integration to the project instead", name)
            })?;
            extra_mcp::from_library_config(name, config)
        })
        .collect()
}

/// Hears that an orchestrator's state changed, by orchestrator id, so the
/// GUI can read it again.
pub type ChangeSink = Arc<dyn Fn(&str) + Send + Sync>;

/// The started orchestrator service: stores, the endpoint and the router.
pub struct Running {
    pub records: OrchestratorStore,
    pub ledgers: LedgerStore,
    pub control: Arc<dyn SessionControl>,
    endpoint: Endpoint,
    inputs: mpsc::UnboundedSender<Input>,
    on_change: ChangeSink,
    engine: Arc<Engine>,
    toolbox: Arc<Toolbox>,
    /// The beta setting as the router last read it. While it is off, no
    /// event reaches the router and no engine step runs.
    enabled: Arc<AtomicBool>,
}

impl Running {
    /// Run an engine step for worker `session_id` off the async runtime,
    /// then send its messages and stage moves. A turn that ended runs the
    /// turn-end steps; anything else works the stage out again.
    fn engine_step(self: &Arc<Self>, session_id: String, ended: Option<TurnStop>) {
        let running = Arc::clone(self);
        tokio::spawn(async move {
            let engine = Arc::clone(&running.engine);
            let id = session_id.clone();
            let step = tokio::task::spawn_blocking(move || match ended {
                Some(stop) => engine.after_turn(&id, stop),
                None => {
                    let mut outcome = engine::Outcome::default();
                    engine.refresh(&id, &mut outcome).map(|()| outcome)
                }
            });
            match step.await {
                Ok(Ok(outcome)) => {
                    // A held message waits in Needs you, which is all
                    // this step does with the result.
                    running.toolbox.deliver(outcome).await;
                }
                Ok(Err(e)) => eprintln!("[automatic] could not move the work of session {} on: {}", session_id, e),
                Err(e) => eprintln!("[automatic] the work step for session {} stopped: {}", session_id, e),
            }
        });
    }

    /// Catch up after the service starts, or after the app resumed its
    /// sessions: every open question of a running worker reaches the
    /// router, and the stage of every worker an orchestrator started is
    /// worked out again. Events that happened while the service was down
    /// are not kept anywhere else.
    pub fn catch_up(self: &Arc<Self>) {
        let running = Arc::clone(self);
        tokio::spawn(async move {
            let control = Arc::clone(&running.control);
            let found = tokio::task::spawn_blocking(move || -> Result<(Vec<Input>, Vec<String>), String> {
                let workers = control.workers()?;
                let mut inputs = Vec::new();
                for worker in workers.iter().filter(|w| w.running && w.reviews.is_none()) {
                    for (request_id, questions) in tools::open_questions(&control.transcript(&worker.id)?) {
                        let summary = questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" / ");
                        inputs.push(Input::Worker {
                            session_id: worker.id.clone(),
                            project: worker.project.clone(),
                            started_by: worker.orchestrator_id.clone(),
                            signal: runs::WorkerSignal::QuestionAsked { request_id, summary },
                            at: chrono::Utc::now().to_rfc3339(),
                        });
                    }
                }
                let staged = workers.iter().filter(|w| w.orchestrator_id.is_some() && !w.archived).map(|w| w.id.clone()).collect();
                Ok((inputs, staged))
            })
            .await;
            match found {
                Ok(Ok((inputs, staged))) => {
                    for input in inputs {
                        running.send(input);
                    }
                    for id in staged {
                        running.engine_step(id, None);
                    }
                }
                Ok(Err(e)) => eprintln!("[automatic] orchestrators could not catch up: {}", e),
                Err(e) => eprintln!("[automatic] orchestrators could not catch up: {}", e),
            }
        });
    }

    /// Do what the user approved in orchestrator `id`'s Needs you item
    /// `key`.
    pub async fn approve(&self, id: &str, key: &str) -> Result<String, String> {
        let result = self.toolbox.approve(id, key).await;
        self.changed(id);
        result
    }

    /// Orchestrator `id`'s Work list, from live worker state joined with
    /// its ledger. See [`work_list::work_rows`]. Blocks.
    pub fn work_list(&self, id: &str) -> Result<Vec<work_list::WorkRow>, String> {
        self.toolbox.work_list(id)
    }

    /// The stage the session list shows for each of `workers` that has
    /// one. See [`tools::Toolbox::session_stages`]. Blocks.
    pub fn session_stages(&self, workers: &[WorkerInfo]) -> HashMap<String, work_list::WorkStatus> {
        self.toolbox.session_stages(workers)
    }

    /// The orchestrators session `sender` may message. See
    /// [`tools::Toolbox::orchestrators_for_session`]. Blocks.
    pub fn orchestrators_for_session(&self, sender: &SessionSender) -> Result<String, String> {
        self.toolbox.orchestrators_for_session(sender)
    }

    /// Send session `sender`'s message to an orchestrator. See
    /// [`tools::Toolbox::message_from_session`]. Blocks.
    pub fn message_from_session(&self, sender: &SessionSender, params: &SessionMessageParams) -> Result<tools::SentMessage, String> {
        self.toolbox.message_from_session(sender, params)
    }

    /// The orchestrator session `sender` says it waits for. See
    /// [`tools::Toolbox::awaited_by_session`]. Blocks.
    pub fn awaited_by_session(&self, sender: &SessionSender, orchestrator_id: &str) -> Result<tools::Awaited, String> {
        self.toolbox.awaited_by_session(sender, orchestrator_id)
    }

    /// Why the reply session `sender` waits for from orchestrator `id` can
    /// no longer come, or `None` when it still can. Blocks.
    pub fn wait_loss(&self, sender: &SessionSender, id: &str) -> Option<WaitLoss> {
        if !self.enabled.load(Ordering::SeqCst) {
            return Some(WaitLoss::Off);
        }
        self.toolbox.wait_loss(sender, id)
    }

    /// Act as if the router read that orchestrators are on or off.
    #[cfg(test)]
    pub(crate) fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }

    /// Pass one input to the router. A router that has stopped is logged:
    /// it only stops when the app does.
    pub fn send(&self, input: Input) {
        if self.inputs.send(input).is_err() {
            eprintln!("[automatic] the orchestrator router has stopped");
        }
    }

    pub fn endpoint_url(&self) -> String {
        self.endpoint.url()
    }

    fn changed(&self, id: &str) {
        (self.on_change)(id);
    }

    /// Orchestrator `id`'s pause lock, which pause, resume and the release
    /// at start take exclusively. Without it a resume could read no holds
    /// while a pause was still placing them. See [`tools::PauseLocks`].
    fn pause_lock(&self, id: &str) -> Arc<tokio::sync::RwLock<()>> {
        self.toolbox.pause_lock(id)
    }

    /// Release the workers that each unpaused orchestrator's pause still
    /// holds. A resume that did not finish, such as one a crash cut short,
    /// leaves them held with nothing else to release them. Runs once, when
    /// the service starts.
    pub fn release_leftover_pause_holds(self: &Arc<Self>) {
        let running = Arc::clone(self);
        tokio::spawn(async move {
            let records = running.records.clone();
            let orchestrators = match off_runtime(move || records.list()).await.and_then(|r| r) {
                Ok(list) => list,
                Err(e) => {
                    eprintln!("[automatic] could not list orchestrators to release their pause holds: {}", e);
                    return;
                }
            };
            for orchestrator in orchestrators.into_iter().filter(|o| !o.paused) {
                if let Err(e) = release_leftover(&running, &orchestrator.id).await {
                    eprintln!("[automatic] could not release the pause holds of orchestrator {}: {}", orchestrator.id, e);
                }
            }
        });
    }
}

/// Passes messages for orchestrators on to the router behind `inputs`. An
/// error means the router has stopped, so the message will never arrive.
fn message_sink(inputs: mpsc::UnboundedSender<Input>) -> MessageSink {
    Arc::new(move |message| {
        let input = match message {
            RoutedMessage::Peer(m) => Input::Orchestrator { from: m.from, from_name: m.from_name, to: m.to, text: m.text, at: m.at },
            RoutedMessage::Session(m) => Input::Session { session_id: m.session_id, title: m.title, to: m.to, text: m.text, at: m.at },
        };
        inputs.send(input).map_err(|_| "the orchestrator service has stopped".to_string())
    })
}

/// Where a session came from, as the event forwarder needs it.
#[derive(Debug, Clone)]
pub struct SessionOrigin {
    pub session_id: String,
    /// The record's project identifier.
    pub project: String,
    /// The orchestrator whose run this is, for a run.
    pub run_of: Option<String>,
    /// The orchestrator that started this worker, if one did.
    pub started_by: Option<String>,
    /// The agent the session runs, for its plan use.
    pub agent: AgentKind,
    /// The plan of `agent` it runs on, for its plan use. `None`: the Default plan.
    pub plan: Option<String>,
}

/// The orchestrator service in the app. Held in app state from the start;
/// [`Hub::start`] brings it up when orchestrators are on.
#[derive(Default)]
pub struct Hub {
    starting: tokio::sync::Mutex<()>,
    running: Mutex<Option<Arc<Running>>>,
    /// Each live session's event sink, so an orchestrator can record a
    /// provenance notice in a worker's transcript.
    sinks: Mutex<HashMap<String, EventSink>>,
    /// The session the user has open, as the GUI last reported it.
    focused: Mutex<Option<String>>,
    /// What each agent on each plan last reported about its weekly use,
    /// kept on disk too.
    weekly_use: Mutex<HashMap<UsageKey, KnownUse>>,
    /// Numbers each copy of `weekly_use` handed to a save.
    usage_generation: std::sync::atomic::AtomicU64,
}

impl Hub {
    /// The service, once started.
    pub fn running(&self) -> Option<Arc<Running>> {
        self.running.lock().unwrap().clone()
    }

    /// Start the endpoint and the router, once. Later calls return the
    /// running service. Must run inside a tokio runtime.
    pub async fn start(&self, control: Arc<dyn SessionControl>, on_change: ChangeSink) -> Result<Arc<Running>, String> {
        let _held = self.starting.lock().await;
        if let Some(running) = self.running() {
            return Ok(running);
        }
        let records = OrchestratorStore::default_location()?;
        // A crash can leave a run's private config behind.
        records.clear_private_files();
        // The plan use from before a restart holds until a session reports
        // a newer one.
        match usage_file().and_then(|path| load_usage(&path)) {
            Ok(saved) => {
                let mut known = self.weekly_use.lock().unwrap();
                for (agent, used) in saved {
                    known.entry(agent).or_insert(used);
                }
            }
            Err(e) => eprintln!("[automatic] could not read the plan use: {}", e),
        }
        let ledgers = LedgerStore::new(records.clone());
        let grants = Arc::new(Grants::default());
        let (inputs, receiver) = mpsc::unbounded_channel();
        let stage_inputs = inputs.clone();
        let stage_sink: StageSink = Arc::new(move |moved| {
            if stage_inputs.send(Input::Stage(moved)).is_err() {
                eprintln!("[automatic] the orchestrator router has stopped");
            }
        });
        let end_inputs = inputs.clone();
        let end_run_sink: tools::EndRunSink = Arc::new(move |grant: endpoint::Grant| {
            let input = Input::EndRun { orchestrator_id: grant.orchestrator_id, run_id: grant.run_id };
            if end_inputs.send(input).is_err() {
                eprintln!("[automatic] the orchestrator router has stopped");
            }
        });
        let slot_inputs = inputs.clone();
        let slot_wait_sink: tools::SlotWaitSink = Arc::new(move |orchestrator_id: String| {
            if slot_inputs.send(Input::SlotWait { orchestrator_id }).is_err() {
                eprintln!("[automatic] the orchestrator router has stopped");
            }
        });
        let toolbox = Arc::new(Toolbox::new(
            Arc::clone(&control),
            records.clone(),
            ledgers.clone(),
            WorkStore::default_location()?,
            Arc::new(chrono::Utc::now),
            Arc::clone(&on_change),
            Arc::clone(&stage_sink),
            message_sink(inputs.clone()),
            end_run_sink,
            slot_wait_sink,
        ));
        let engine = toolbox.engine();
        let endpoint = Endpoint::start(Arc::clone(&toolbox), Arc::clone(&grants)).await?;
        let enabled = Arc::new(AtomicBool::new(true));
        let router = Router::new(
            Arc::clone(&control),
            records.clone(),
            ledgers.clone(),
            grants,
            endpoint.url(),
            RouterConfig::default(),
            Arc::clone(&on_change),
            Arc::new(chrono::Utc::now),
        )
        .with_switch(Arc::clone(&enabled), beta_setting_reader())
        .with_engine(Arc::clone(&engine))
        .with_requests(toolbox.requests());
        tokio::spawn(router.run(receiver));
        let running = Arc::new(Running {
            records,
            ledgers,
            control,
            endpoint,
            inputs,
            on_change,
            engine,
            toolbox,
            enabled,
        });
        *self.running.lock().unwrap() = Some(Arc::clone(&running));
        running.catch_up();
        running.release_leftover_pause_holds();
        Ok(running)
    }

    /// The use `agent` on `plan` (`None`: the Default plan) last reported,
    /// as the policy checks it.
    pub fn weekly_use(&self, agent: AgentKind, plan: Option<&str>) -> PlanUse {
        let now = chrono::Utc::now().timestamp();
        self.weekly_use.lock().unwrap().get(&UsageKey::new(agent, plan)).map_or(PlanUse::Unknown, |u| u.at(now))
    }

    /// Remember the session the user has open, or none.
    pub fn set_focused(&self, session_id: Option<String>) {
        *self.focused.lock().unwrap() = session_id;
    }

    /// Whether the GUI last reported `session_id` as the open session.
    pub fn is_focused(&self, session_id: &str) -> bool {
        self.focused.lock().unwrap().as_deref() == Some(session_id)
    }

    /// Keep `sink` for session `id` while it runs.
    pub fn register_sink(&self, id: &str, sink: EventSink) {
        self.sinks.lock().unwrap().insert(id.to_string(), sink);
    }

    /// Record `event` in live session `id`'s transcript. A session that is
    /// not running has no sink, and the notice is dropped: there is no turn
    /// for it to explain.
    pub fn notice(&self, id: &str, event: SessionEvent) {
        let sink = self.sinks.lock().unwrap().get(id).cloned();
        match sink {
            Some(sink) => sink(id, event),
            None => eprintln!("[automatic] no live session {} for an orchestrator notice", id),
        }
    }

    /// Record `event` in session `id`'s transcript when it is live. Returns
    /// the event when it is not, for the caller to save another way.
    pub fn record_if_live(&self, id: &str, event: SessionEvent) -> Option<SessionEvent> {
        let sink = self.sinks.lock().unwrap().get(id).cloned();
        match sink {
            Some(sink) => {
                sink(id, event);
                None
            }
            None => Some(event),
        }
    }

    /// Work out the stage of worker `session_id` again, after the user
    /// held, released or archived it, so the ledger does not keep the stage
    /// it had before. Does nothing while the service is down or off. A
    /// session no orchestrator started is left alone by the engine.
    pub fn refresh_work(&self, session_id: &str) {
        let Some(running) = self.running() else { return };
        if running.enabled.load(Ordering::SeqCst) {
            running.engine_step(session_id.to_string(), None);
        }
    }

    /// Pass `event` from a session to the router, when it means something
    /// to orchestrators, and run the engine's step for a worker an
    /// orchestrator started. Never blocks: it runs on the session's own
    /// task.
    pub fn observe(&self, origin: &SessionOrigin, event: &SessionEvent) {
        if matches!(event, SessionEvent::Exited { .. }) {
            self.sinks.lock().unwrap().remove(&origin.session_id);
        }
        if let SessionEvent::UsageUpdated { limits: Some(limits), .. } = event {
            let changed = {
                let mut known = self.weekly_use.lock().unwrap();
                let key = UsageKey::new(origin.agent, origin.plan.as_deref());
                KnownUse::merged(known.get(&key).copied(), limits).map(|merged| {
                    known.insert(key, merged);
                    // Numbered under the same lock, so the newest copy is
                    // the one that ends up on disk.
                    let generation = self.usage_generation.fetch_add(1, Ordering::SeqCst) + 1;
                    (known.clone(), generation)
                })
            };
            // Written off the session's task.
            if let (Some((all, generation)), Ok(runtime)) = (changed, tokio::runtime::Handle::try_current()) {
                runtime.spawn_blocking(move || {
                    if let Err(e) = usage_file().and_then(|path| save_usage(&path, &all, generation)) {
                        eprintln!("[automatic] could not keep the plan use: {}", e);
                    }
                });
            }
        }
        let Some(running) = self.running() else { return };
        if !running.enabled.load(Ordering::SeqCst) {
            return;
        }
        let input = match &origin.run_of {
            Some(_) => runs::run_signal(event).map(|signal| Input::Run { run_id: origin.session_id.clone(), signal }),
            None => runs::worker_signal(event).map(|signal| Input::Worker {
                session_id: origin.session_id.clone(),
                project: origin.project.clone(),
                started_by: origin.started_by.clone(),
                signal,
                at: chrono::Utc::now().to_rfc3339(),
            }),
        };
        // The engine alone works out the stage of a worker an orchestrator
        // started, on every event that can change it.
        if origin.run_of.is_none() && origin.started_by.is_some() {
            if let SessionEvent::TurnEnded { stop, .. } = event {
                running.engine_step(origin.session_id.clone(), Some(*stop));
            } else if runs::worker_signal(event).is_some() {
                running.engine_step(origin.session_id.clone(), None);
            }
        }
        if let Some(input) = input {
            running.send(input);
        }
    }
}

/// Pause orchestrator `id`: save it paused, end its run, and hold every
/// worker it started that is running. A worker the user paused is not held:
/// it stays paused, so only the user restarts it, and its CLI is ended only
/// if it still has work. Each hold is recorded on the worker's record as a pause hold, with what it cut off, so [`resume`]
/// can release it and tell it to carry on. A worker that cannot be held is
/// logged and the rest go on. Holding stops early if the orchestrator is
/// no longer paused, so no worker is left held with nothing to release it.
pub async fn pause(running: &Running, id: &str) -> Result<Orchestrator, String> {
    // Taken when the user acted, not when the holds finished, so the log
    // keeps the order the user acted in.
    let at = chrono::Utc::now().to_rfc3339();
    let lock = running.pause_lock(id);
    let exclusive = lock.write().await;
    let (records, owner, stamp) = (running.records.clone(), id.to_string(), at.clone());
    let orchestrator = off_runtime(move || records.update(&owner, |o| o.pause_at(&stamp))).await??;
    running.send(Input::Stop { orchestrator_id: id.to_string() });
    running.toolbox.requests().drop_for(id);
    let mut held = Vec::new();
    let mut ended = Vec::new();
    let mut cut_short: Option<String> = None;
    let control = Arc::clone(&running.control);
    let workers = off_runtime(move || control.workers()).await??;
    for worker in workers.into_iter().filter(|w| w.running && w.orchestrator_id.as_deref() == Some(id)) {
        // Read again before each hold. An unreadable record stops the
        // holding too, so the decision below still records what was held.
        let (records, owner) = (running.records.clone(), id.to_string());
        match off_runtime(move || records.load(&owner)).await.and_then(|r| r) {
            Ok(now) if now.paused => {}
            Ok(_) => {
                cut_short = Some("it was resumed".to_string());
                break;
            }
            Err(e) => {
                eprintln!("[automatic] could not read orchestrator {} while pausing: {}", id, e);
                cut_short = Some(format!("its record could not be read: {}", e));
                break;
            }
        }
        if worker.paused {
            if end_if_user_paused(running, &worker.id, false).await {
                ended.push(worker.id);
            }
            continue;
        }
        // Recorded first: once held, the session has no live transcript.
        running.control.notice(&worker.id, acted(&orchestrator.name, OrchestratorAction::HeldByPause));
        match running.control.hold_worker(worker.id.clone(), id.to_string(), HoldReason::Pause).await {
            Ok(()) => held.push(worker.id),
            Err(e) => {
                eprintln!("[automatic] could not hold worker {} while pausing: {}", worker.id, e);
                // The user may have paused it since the list was read,
                // which refuses the hold after its CLI was ended.
                if end_if_user_paused(running, &worker.id, true).await {
                    ended.push(worker.id);
                }
            }
        }
    }
    let user_paused = match ended.len() {
        0 => String::new(),
        n => format!("; ended {} worker(s) the user paused", n),
    };
    let outcome = match cut_short {
        Some(why) => format!("paused; held {} worker(s){}, then stopped because {}", held.len(), user_paused, why.replace(|c: char| c.is_control(), " ")),
        None => format!("paused; held {} worker(s){}", held.len(), user_paused),
    };
    let logged = log_off(running, id, &at, "pause", "The user paused the orchestrator", &outcome, |_| {}).await;
    running.changed(id);
    drop(exclusive);
    held.extend(ended);
    refresh_stages(running, &held).await;
    logged.map(|()| orchestrator)
}

/// End worker `id` if the user paused it and it still has work, read again
/// now. Returns whether it was ended. `hold_refused` says a hold was tried
/// first: it ends the CLI before it is refused, so a worker that no longer
/// runs then counts as ended. A failure is logged, so a pause goes
/// on to the other workers.
async fn end_if_user_paused(running: &Running, id: &str, hold_refused: bool) -> bool {
    let control = Arc::clone(&running.control);
    let result = match off_runtime(move || control.workers()).await.and_then(|r| r) {
        Ok(workers) if workers.iter().any(|w| w.id == id && w.running && w.paused && w.holds_slot()) => {
            running.control.end_paused_worker(id.to_string()).await.map(|()| true)
        }
        Ok(workers) => Ok(hold_refused && workers.iter().any(|w| w.id == id && w.paused && !w.running)),
        Err(e) => Err(e),
    };
    result.unwrap_or_else(|e| {
        eprintln!("[automatic] could not end the paused worker {} while pausing: {}", id, e);
        false
    })
}

/// Work out the stages of `ids` again, after a pause, resume or release.
/// Called once the pause lock is dropped: it reads git, and neither a
/// pause nor anything waiting for the lock may wait on that.
async fn refresh_stages(running: &Running, ids: &[String]) {
    for id in ids {
        running.toolbox.refresh_stage(id).await;
    }
}

/// Resume orchestrator `id`: save it unpaused and release every worker its
/// pause holds, telling each to carry on with what the hold cut off. A
/// worker that cannot be released stays held as a pause hold, so the next
/// resume, or the next app start, tries it again.
pub async fn resume(running: &Running, id: &str) -> Result<Orchestrator, String> {
    let at = chrono::Utc::now().to_rfc3339();
    let lock = running.pause_lock(id);
    let exclusive = lock.write().await;
    let (records, owner) = (running.records.clone(), id.to_string());
    let orchestrator = off_runtime(move || records.update(&owner, Orchestrator::unpause)).await??;
    let released = release_pause_holds(running, &orchestrator).await?;
    let outcome = if released.failed == 0 {
        "resumed".to_string()
    } else {
        format!("resumed; {} worker(s) could not be released", released.failed)
    };
    let kept = released.kept_listed;
    let logged = log_off(running, id, &at, "resume", "The user resumed the orchestrator", &outcome, move |l| l.held_by_pause = kept).await;
    running.changed(id);
    drop(exclusive);
    refresh_stages(running, &released.ids).await;
    logged.map(|()| orchestrator)
}

/// What [`release_pause_holds`] did.
struct Released {
    /// The workers released, whose stages need working out again.
    ids: Vec<String>,
    released: usize,
    failed: usize,
    /// Workers named only by the ledger's old `held_by_pause` list that
    /// could not be released, so the list keeps them for the next try.
    kept_listed: Vec<String>,
}

/// Release every worker `orchestrator`'s pause holds. Call it under the
/// orchestrator's pause lock, once it is saved unpaused.
async fn release_pause_holds(running: &Running, orchestrator: &Orchestrator) -> Result<Released, String> {
    let (ledgers, control, owner) = (running.ledgers.clone(), Arc::clone(&running.control), orchestrator.id.clone());
    let (listed, workers) =
        off_runtime(move || -> Result<_, String> { Ok((ledgers.read(&owner)?.held_by_pause, control.workers()?)) }).await??;
    let mut done = Released { ids: Vec::new(), released: 0, failed: 0, kept_listed: Vec::new() };
    for worker in workers.iter().filter(|w| held_by_pause(w, &orchestrator.id, &listed)) {
        match running.toolbox.release_held(orchestrator, worker, OrchestratorAction::ResumedAfterPause).await {
            Ok(()) => {
                done.released += 1;
                done.ids.push(worker.id.clone());
            }
            Err(e) => {
                eprintln!("[automatic] could not release worker {} while resuming: {}", worker.id, e);
                done.failed += 1;
                if worker.hold_reason.is_none() {
                    done.kept_listed.push(worker.id.clone());
                }
            }
        }
    }
    Ok(done)
}

/// Whether `worker` is held by orchestrator `id`'s pause. Its record says
/// so; a hold placed before records kept a reason counts when the ledger's
/// old `held_by_pause` list (`listed`) names it. A worker the user has held
/// since, or another orchestrator holds, is not.
fn held_by_pause(worker: &WorkerInfo, id: &str, listed: &[String]) -> bool {
    if !worker.on_hold || worker.held_by.as_deref() != Some(id) {
        return false;
    }
    match worker.hold_reason {
        Some(HoldReason::Pause) => true,
        Some(HoldReason::Orchestrator | HoldReason::User) => false,
        None => listed.contains(&worker.id),
    }
}

/// Release what orchestrator `id`'s pause still holds, if it is not
/// paused. See [`Running::release_leftover_pause_holds`]. Logs a decision
/// only when there was something to release.
async fn release_leftover(running: &Running, id: &str) -> Result<(), String> {
    let at = chrono::Utc::now().to_rfc3339();
    let lock = running.pause_lock(id);
    let exclusive = lock.write().await;
    let (records, ledgers, owner) = (running.records.clone(), running.ledgers.clone(), id.to_string());
    let (orchestrator, listed_before) =
        off_runtime(move || -> Result<_, String> { Ok((records.load(&owner)?, !ledgers.read(&owner)?.held_by_pause.is_empty())) }).await??;
    if orchestrator.paused {
        return Ok(());
    }
    let released = release_pause_holds(running, &orchestrator).await?;
    if released.released == 0 && released.failed == 0 && !listed_before {
        return Ok(());
    }
    let outcome = format!("released {} worker(s) its pause still held; {} could not be released", released.released, released.failed);
    let reason = "Automatic started and found workers held by a pause the user had ended";
    let kept = released.kept_listed;
    let logged = log_off(running, id, &at, "resume", reason, &outcome, move |l| l.held_by_pause = kept).await;
    running.changed(id);
    drop(exclusive);
    refresh_stages(running, &released.ids).await;
    logged
}

/// Run blocking work, such as reading records or writing the ledger, off
/// the async runtime, so a pause or resume never holds a runtime thread on
/// a file lock.
async fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| format!("The step stopped before it finished: {}", e))
}

/// Log a decision made at `at` (RFC 3339) in orchestrator `id`'s ledger,
/// and run `also` on the same ledger write, off the async runtime.
async fn log_off(
    running: &Running,
    id: &str,
    at: &str,
    tool: &str,
    reason: &str,
    outcome: &str,
    also: impl FnOnce(&mut ledger::Ledger) + Send + 'static,
) -> Result<(), String> {
    let ledgers = running.ledgers.clone();
    let (id, at, tool, reason, outcome) = (id.to_string(), at.to_string(), tool.to_string(), reason.to_string(), outcome.to_string());
    off_runtime(move || {
        ledgers.update(&id, |l| {
            also(l);
            l.record_decision(Decision { at, tool, target: None, reason, outcome });
            Ok(())
        })
    })
    .await?
}

fn acted(name: &str, action: OrchestratorAction) -> SessionEvent {
    SessionEvent::OrchestratorActed { orchestrator: name.to_string(), action, request_id: None }
}

/// Pass the user's message to orchestrator `id`. It wakes the orchestrator
/// at once: the live run gets it, or a new run starts with it.
pub fn send_user_message(running: &Running, id: &str, text: &str) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("The message is empty".into());
    }
    if running.records.load(id)?.paused {
        return Err("Resume the orchestrator before you send it a message".into());
    }
    running.send(Input::User {
        orchestrator_id: id.to_string(),
        text: text.to_string(),
        at: chrono::Utc::now().to_rfc3339(),
    });
    Ok(())
}

/// Start a run of orchestrator `id` now, as the user's Run button asks.
/// It wakes the orchestrator at once, as [`send_user_message`] does, with
/// an event that says the user asked for the run. Refused while paused.
pub fn run_now(running: &Running, id: &str) -> Result<(), String> {
    if running.records.load(id)?.paused {
        return Err("Resume the orchestrator before you run it".into());
    }
    running.send(Input::RunNow { orchestrator_id: id.to_string(), at: chrono::Utc::now().to_rfc3339() });
    Ok(())
}

/// Pass the user's pick of `option` for waiting item `key` to orchestrator
/// `id`, as a checked answer rather than as text the user typed. Refused
/// unless the item is in the ledger and `option` is one of its options.
/// The answered item leaves the ledger in the same write, so it drops out
/// of the user's Waiting on you list and cannot be answered twice. The
/// answer event names the item, so the orchestrator does not need it. It
/// wakes the orchestrator at once, as [`send_user_message`] does.
pub fn answer_item(running: &Running, id: &str, key: &str, option: &str) -> Result<(), String> {
    if running.records.load(id)?.paused {
        return Err("Resume the orchestrator before you answer it".into());
    }
    running.ledgers.update(id, |l| l.take_answer(key, option))?;
    running.send(Input::Answer {
        orchestrator_id: id.to_string(),
        key: key.to_string(),
        option: option.to_string(),
        at: chrono::Utc::now().to_rfc3339(),
    });
    running.changed(id);
    Ok(())
}

/// Tell the router to end orchestrator `id`'s run, revoke its tokens and
/// drop its waiting events. The first step of a delete: the caller then
/// waits for the run's session to stop before [`delete`].
pub fn stop(running: &Running, id: &str) {
    running.send(Input::Stop { orchestrator_id: id.to_string() });
}

/// Remove orchestrator `id`'s record, ledger and files, after [`stop`] and
/// once its runs have stopped. Its workers stay, as ordinary sessions. A
/// late write to the ledger is refused once the record is gone.
pub fn delete(running: &Running, id: &str) -> Result<(), String> {
    running.records.delete(id)?;
    running.changed(id);
    Ok(())
}

/// Read whether orchestrators are on, for the router. `None` when settings
/// cannot be read, so the router keeps its last value rather than guess.
fn read_beta_setting() -> Option<bool> {
    match crate::core::read_settings() {
        Ok(settings) => Some(settings.orchestrators_active()),
        Err(e) => {
            eprintln!("[automatic] could not read settings for orchestrators: {}", e);
            None
        }
    }
}

/// [`read_beta_setting`] for the router, which calls it off this thread.
fn beta_setting_reader() -> Arc<dyn Fn() -> Option<bool> + Send + Sync> {
    // A test's home belongs to its thread, so it moves along.
    #[cfg(test)]
    if let Some(home) = crate::core::test_home_override() {
        return Arc::new(move || crate::core::with_test_home(home.clone(), read_beta_setting));
    }
    Arc::new(read_beta_setting)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::activity::SessionActivity;

    #[test]
    fn a_cursor_run_is_refused_before_any_folder_is_touched() {
        let _home = crate::core::temp_test_home();
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("orch-1").join("run");
        let access = control::RunAccess { url: "http://127.0.0.1:4100/mcp".into(), token: "t".into() };
        let err = run_launch_spec(AgentKind::Cursor, None, &folder, &ModelChoice::default(), PermissionMode::AcceptEdits, &access, &[], "r1")
            .unwrap_err();
        assert!(err.contains("Cursor"), "{}", err);
        assert!(!root.path().join("orch-1").exists(), "nothing was made");
    }

    #[test]
    fn a_run_gets_the_real_values_of_its_servers() {
        let _home = crate::core::temp_test_home();
        let local = serde_json::json!({"command": "npx", "args": ["db"], "env": {"DB_KEY": "env-value", "REGION": ""}});
        let remote = serde_json::json!({"type": "http", "url": "https://run.example/mcp", "headers": {"X-Api-Key": "header-value"}});
        crate::core::save_mcp_server_config("run-local", &local.to_string()).unwrap();
        crate::core::save_mcp_server_config("run-remote", &remote.to_string()).unwrap();

        let servers = library_servers(&["run-local".into(), "run-remote".into()]).expect("servers");
        let ExtraServer::Stdio { command, env, .. } = &servers[0] else { panic!("not a local server") };
        assert_eq!(command, "npx");
        assert_eq!(env, &vec![("DB_KEY".to_string(), Some("env-value".to_string())), ("REGION".to_string(), None)]);
        let ExtraServer::Http { url, headers, .. } = &servers[1] else { panic!("not a remote server") };
        assert_eq!(url, "https://run.example/mcp");
        assert_eq!((headers[0].name.as_str(), headers[0].value.as_str()), ("X-Api-Key", "header-value"));
    }

    #[test]
    fn a_run_gets_only_the_fixed_instructions() {
        use crate::agent_sessions::instructions::SESSION_INSTRUCTIONS;
        assert_eq!(run_instructions(), SESSION_INSTRUCTIONS);
        assert!(!run_instructions().contains("## How the session window works"));
        assert!(!run_instructions().contains("## This session"));
    }

    #[test]
    fn a_claude_run_loads_no_settings_from_its_folder() {
        let args = |kind| {
            let spec = launch::launch_spec(kind, PathBuf::from("agent"), Path::new("/run"), None, &ModelChoice::default(), PermissionMode::Auto, String::new()).unwrap();
            isolate_run_settings(kind, spec).unwrap().args.join(" ")
        };
        let claude = args(AgentKind::Claude);
        assert!(claude.contains("--setting-sources user "), "{}", claude);
        assert!(!claude.contains("project"), "{}", claude);
        assert!(claude.ends_with("--strict-mcp-config"), "{}", claude);
        assert!(!args(AgentKind::Codex).contains("--strict-mcp-config"));
    }

    fn limit(label: &str, percent: f64, window: u64, model: Option<&str>) -> crate::agent_sessions::usage::UsageLimit {
        crate::agent_sessions::usage::UsageLimit {
            label: label.into(),
            percent,
            resets_at: Some(9),
            window_minutes: Some(window),
            severity: crate::agent_sessions::usage::UsageSeverity::Normal,
            model: model.map(str::to_string),
        }
    }

    #[test]
    fn plan_use_survives_a_restart_until_its_window_resets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orchestrators/usage.json");
        assert!(load_usage(&path).unwrap().is_empty());
        let used = KnownUse::Weekly(WeeklyUse { percent: 40.0, resets_at: Some(2_000) });
        let last = Mutex::new(0);
        save_usage_after(&path, &HashMap::from([(claude(), used), (UsageKey::new(AgentKind::Codex, None), KnownUse::NoWeeklyLimit)]), 1, &last).unwrap();
        let loaded = load_usage(&path).unwrap();
        assert_eq!(loaded[&claude()].at(1_000), PlanUse::Used(40.0));
        assert_eq!(loaded[&claude()].at(2_000), PlanUse::Used(0.0), "after the reset nothing is used yet");
        assert_eq!(loaded[&UsageKey::new(AgentKind::Codex, None)].at(1_000), PlanUse::NoWeeklyLimit, "a plan with no weekly limit is kept as such");
    }

    /// The Default plan of Claude Code, as a usage key.
    fn claude() -> UsageKey {
        UsageKey::new(AgentKind::Claude, None)
    }

    #[test]
    fn each_plan_keeps_its_own_use_and_old_files_still_load() {
        const WORK: &str = "0123456789abcdef0123456789abcdef";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        // A file from before plans existed: keyed by agent alone.
        std::fs::write(&path, r#"{"claude":{"kind":"weekly","percent":40.0,"resets_at":null}}"#).unwrap();
        assert_eq!(load_usage(&path).unwrap()[&claude()].at(0), PlanUse::Used(40.0));

        let work = UsageKey::new(AgentKind::Claude, Some(WORK));
        let at = |p: f64| KnownUse::Weekly(WeeklyUse { percent: p, resets_at: None });
        save_usage_after(&path, &HashMap::from([(claude(), at(40.0)), (work.clone(), at(90.0))]), 1, &Mutex::new(0)).unwrap();
        let raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(raw.get("claude").is_some() && raw.get(format!("claude:{}", WORK)).is_some(), "{}", raw);
        let loaded = load_usage(&path).unwrap();
        assert_eq!((loaded[&claude()].at(0), loaded[&work].at(0)), (PlanUse::Used(40.0), PlanUse::Used(90.0)));

        // A report from a Work session leaves the Default plan's figure alone.
        let hub = Hub::default();
        let origin = |plan: Option<&str>| SessionOrigin {
            session_id: "s".into(),
            project: "p".into(),
            run_of: None,
            started_by: None,
            agent: AgentKind::Claude,
            plan: plan.map(str::to_string),
        };
        let report = |p: f64| SessionEvent::UsageUpdated {
            plan: None,
            limits: Some(vec![crate::agent_sessions::usage::UsageLimit { resets_at: None, ..limit("Weekly", p, 10_080, None) }]),
            context: None,
        };
        hub.observe(&origin(None), &report(10.0));
        hub.observe(&origin(Some(WORK)), &report(80.0));
        assert_eq!(hub.weekly_use(AgentKind::Claude, None), PlanUse::Used(10.0));
        assert_eq!(hub.weekly_use(AgentKind::Claude, Some(WORK)), PlanUse::Used(80.0));
        assert_eq!(hub.weekly_use(AgentKind::Codex, None), PlanUse::Unknown);
    }

    #[test]
    fn only_a_main_plan_report_without_a_weekly_window_means_no_weekly_limit() {
        let five_hour = limit("5-hour", 10.0, 300, None);
        let side = limit("GPT-X · Weekly", 50.0, 300, None);
        let model = limit("Weekly · Fable", 5.0, 300, Some("Fable"));
        assert_eq!(KnownUse::merged(None, std::slice::from_ref(&side)), None, "a side limit says nothing about the plan");
        assert_eq!(KnownUse::merged(None, std::slice::from_ref(&model)), None, "nor does one model's");
        assert_eq!(KnownUse::merged(None, &[five_hour.clone(), side]), Some(KnownUse::NoWeeklyLimit));
        let weekly = WeeklyUse { percent: 30.0, resets_at: Some(9) };
        assert_eq!(KnownUse::merged(None, &[limit("Weekly", 30.0, 10_080, None)]), Some(KnownUse::Weekly(weekly)));
        assert_eq!(KnownUse::merged(Some(KnownUse::Weekly(weekly)), &[five_hour]), None, "a later partial report keeps the figure");
    }

    #[test]
    fn concurrent_usage_saves_leave_a_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let last = Arc::new(Mutex::new(0));
        let threads: Vec<_> = (1..=8u64)
            .map(|n| {
                let (path, last) = (path.clone(), Arc::clone(&last));
                std::thread::spawn(move || {
                    let used = KnownUse::Weekly(WeeklyUse { percent: n as f64, resets_at: None });
                    save_usage_after(&path, &HashMap::from([(claude(), used)]), n, &last).unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let kept = load_usage(&path).unwrap()[&claude()].at(0);
        assert_eq!(kept, PlanUse::Used(f64::from(*last.lock().unwrap() as u32)), "the file holds the last copy written");
    }

    #[test]
    fn an_older_usage_copy_never_overwrites_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let last = Mutex::new(0);
        let at = |p: f64| HashMap::from([(claude(), KnownUse::Weekly(WeeklyUse { percent: p, resets_at: None }))]);
        save_usage_after(&path, &at(20.0), 2, &last).unwrap();
        save_usage_after(&path, &at(10.0), 1, &last).unwrap();
        assert_eq!(load_usage(&path).unwrap()[&claude()].at(0), PlanUse::Used(20.0));
    }

    #[test]
    fn the_highest_weekly_limit_counts() {
        use crate::agent_sessions::usage::{UsageLimit, UsageSeverity};
        let limit = |percent: f64, window: u64| UsageLimit {
            label: "l".into(),
            percent,
            resets_at: Some(9),
            window_minutes: Some(window),
            severity: UsageSeverity::Normal,
            model: None,
        };
        let used = weekly_percent(&[limit(90.0, 300), limit(20.0, 10_080), limit(35.0, 10_080)]).unwrap();
        assert_eq!(used, WeeklyUse { percent: 35.0, resets_at: Some(9) });
        assert_eq!(weekly_percent(&[limit(90.0, 300)]), None);
    }
    use crate::orchestrators::record::Preset;
    use crate::orchestrators::endpoint::Grant;
    use crate::orchestrators::tools::tests::{fixture_with, my_worker, FakeControl, PlaceGate, ORCH};
    use crate::orchestrators::tools::StateChange;

    /// A started service over `control`, with the fixture's stores, and
    /// what the router heard.
    struct Started {
        running: Arc<Running>,
        control: Arc<FakeControl>,
        records: OrchestratorStore,
        ledgers: LedgerStore,
        heard: mpsc::UnboundedReceiver<Input>,
        _dir: tempfile::TempDir,
    }

    async fn started(control: FakeControl) -> Started {
        let f = fixture_with(control, Preset::Dispatcher);
        let engine = f.toolbox.engine();
        let toolbox = Arc::clone(&f.toolbox);
        let endpoint = Endpoint::start(Arc::clone(&toolbox), Arc::new(Grants::default())).await.unwrap();
        let (inputs, heard) = mpsc::unbounded_channel();
        let running = Arc::new(Running {
            records: f.records.clone(),
            ledgers: f.ledgers.clone(),
            control: f.control.clone(),
            endpoint,
            inputs,
            on_change: Arc::new(|_: &str| {}),
            engine,
            toolbox,
            enabled: Arc::new(AtomicBool::new(true)),
        });
        Started { running, control: f.control, records: f.records, ledgers: f.ledgers, heard, _dir: f._dir }
    }

    fn worker_of(control: &FakeControl, id: &str) -> WorkerInfo {
        control.workers.lock().unwrap().iter().find(|w| w.id == id).unwrap().clone()
    }

    #[test]
    fn a_message_reaches_the_router_and_a_stopped_router_is_an_error() {
        let (inputs, mut heard) = mpsc::unbounded_channel();
        let sink = message_sink(inputs);
        let message = || {
            RoutedMessage::Session(tools::SessionMessage {
                session_id: "s1".into(),
                title: None,
                to: ORCH.into(),
                text: "hi".into(),
                at: "t".into(),
            })
        };
        assert!(sink(message()).is_ok());
        assert!(matches!(heard.try_recv(), Ok(Input::Session { session_id, to, .. }) if session_id == "s1" && to == ORCH));
        drop(heard);
        assert!(sink(message()).unwrap_err().contains("stopped"));
    }

    #[tokio::test]
    async fn pause_ends_the_run_and_holds_its_workers_and_resume_reverses_it() {
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(my_worker("mine", "p"));
        control.workers.lock().unwrap().push(tools::tests::worker("users", "p"));
        let mut s = started(control).await;
        let running = &s.running;
        running.toolbox.requests().open(ORCH, "users", chrono::Utc::now());

        assert!(pause(running, ORCH).await.unwrap().paused);
        assert_eq!(running.toolbox.requests().of(ORCH, "users"), Some(requests::Request::Paused), "a session that asked it something is not answered");
        assert!(matches!(s.heard.try_recv(), Ok(Input::Stop { orchestrator_id }) if orchestrator_id == ORCH));
        assert_eq!(*s.control.held.lock().unwrap(), vec!["mine".to_string()], "the user's session is left alone");
        assert_eq!(worker_of(&s.control, "mine").hold_reason, Some(HoldReason::Pause), "the record says why");
        assert!(s.ledgers.read(ORCH).unwrap().held_by_pause.is_empty(), "the ledger list is no longer written");
        assert!(send_user_message(running, ORCH, "hi").unwrap_err().contains("Resume"));
        let held_notice = s.control.notices.lock().unwrap()[0].clone();
        assert!(matches!(held_notice.1, SessionEvent::OrchestratorActed { action: OrchestratorAction::HeldByPause, .. }));

        assert!(!resume(running, ORCH).await.unwrap().paused);
        assert_eq!(*s.control.released.lock().unwrap(), vec!["mine".to_string()]);
        let resumed = s.control.notices.lock().unwrap().last().cloned().unwrap();
        assert!(matches!(resumed.1, SessionEvent::OrchestratorActed { action: OrchestratorAction::ResumedAfterPause, .. }));
        assert!(s.control.sent.lock().unwrap().is_empty(), "an idle worker gets no prompt to carry on");

        // A worker the user holds after a pause stays held on resume.
        pause(running, ORCH).await.unwrap();
        {
            let mut workers = s.control.workers.lock().unwrap();
            let mine = workers.iter_mut().find(|w| w.id == "mine").unwrap();
            mine.held_by = None;
            mine.hold_reason = Some(HoldReason::User);
        }
        resume(running, ORCH).await.unwrap();
        assert_eq!(s.control.released.lock().unwrap().len(), 1, "the user's hold is left alone");
    }

    /// Wait, a bounded number of times, until `done` holds.
    async fn until(done: impl Fn() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("it never happened");
    }

    /// The pause lock of [`ORCH`] can be taken exclusively within two
    /// seconds: nothing holds it while git is slow.
    async fn pause_lock_is_free(s: &Started) {
        let lock = s.running.pause_lock(ORCH);
        let taken = tokio::time::timeout(std::time::Duration::from_secs(2), lock.write()).await;
        assert!(taken.is_ok(), "the pause lock waited on git");
    }

    #[tokio::test]
    async fn pause_and_resume_never_hold_the_pause_lock_while_stages_read_git() {
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(my_worker("w1", "p"));
        let gate = PlaceGate::default();
        *control.place_gate.lock().unwrap() = Some(gate.clone());
        let s = started(control).await;

        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        until(|| !s.control.held.lock().unwrap().is_empty()).await;
        // The stage refresh after the hold waits at the gate now.
        pause_lock_is_free(&s).await;
        gate.open();
        pausing.await.unwrap().unwrap();

        let gate = PlaceGate::default();
        *s.control.place_gate.lock().unwrap() = Some(gate.clone());
        let resuming = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { resume(&running, ORCH).await })
        };
        until(|| !s.control.released.lock().unwrap().is_empty()).await;
        pause_lock_is_free(&s).await;
        gate.open();
        assert!(!resuming.await.unwrap().unwrap().paused);
    }

    #[tokio::test]
    async fn hold_resume_and_archive_tools_free_the_pause_lock_before_stages_read_git() {
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(my_worker("w1", "p"));
        let s = started(control).await;
        let state = || crate::orchestrators::tools::StateParams { session_id: "w1".into(), reason: "r".into() };
        for change in [StateChange::Hold, StateChange::Resume, StateChange::Archive] {
            let gate = PlaceGate::default();
            *s.control.place_gate.lock().unwrap() = Some(gate.clone());
            let before = s.control.notices.lock().unwrap().len();
            let acting = {
                let running = Arc::clone(&s.running);
                tokio::spawn(async move { running.toolbox.set_state(&grant(), state(), change).await })
            };
            // Each change leaves a notice, or for an archive a record, before its stage is read.
            until(|| s.control.notices.lock().unwrap().len() > before || !s.control.archived.lock().unwrap().is_empty()).await;
            pause_lock_is_free(&s).await;
            gate.open();
            acting.await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn the_users_hold_or_archive_works_the_stage_out_again_through_the_hub() {
        const W: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(WorkerInfo { on_hold: true, running: false, activity: None, ..my_worker(W, "p") });
        control.places.lock().unwrap().insert(W.into(), crate::orchestrators::control::WorkPlace {
            worktree: "/w".into(),
            branch: Some("work".into()),
            main_checkout: "/m".into(),
            target: Some("main".into()),
            readiness: crate::orchestrators::work::Readiness::NotReady,
        });
        let s = started(control).await;
        let item = ledger::WorkItem {
            session_id: W.into(),
            project: "p".into(),
            external_ref: None,
            title: "Fix".into(),
            stage: ledger::Stage::Working,
            started_at: "t0".into(),
            updated_at: "t0".into(),
        };
        s.ledgers.update(ORCH, |l| Ok(l.upsert_work(item))).unwrap();
        let stage = || s.ledgers.read(ORCH).unwrap().work[0].stage;
        let hub = Hub::default();
        hub.refresh_work(W);
        assert_eq!(stage(), ledger::Stage::Working, "no service, nothing done");

        *hub.running.lock().unwrap() = Some(Arc::clone(&s.running));
        // As agent_session_set_on_hold does after the user's hold.
        hub.refresh_work(W);
        until(|| stage() == ledger::Stage::Waiting).await;
        // As agent_session_set_archived does after the user's archive.
        s.control.workers.lock().unwrap()[0].archived = true;
        hub.refresh_work(W);
        until(|| stage() == ledger::Stage::Ended).await;
    }

    #[tokio::test]
    async fn a_resume_while_a_pause_is_still_holding_leaves_nothing_held_for_the_pause() {
        let control = FakeControl::with_projects(&["p"]);
        for id in ["w1", "w2", "w3"] {
            control.workers.lock().unwrap().push(my_worker(id, "p"));
        }
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *control.hold_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let s = started(control).await;

        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        // Wait until the pause is placing its first hold.
        while s.control.notices.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        assert!(s.records.load(ORCH).unwrap().paused, "the pause saved first, so the GUI shows Resume");
        let resuming = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { resume(&running, ORCH).await })
        };
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(s.records.load(ORCH).unwrap().paused, "the resume waits for the pause to finish");
        gate.add_permits(3);
        pausing.await.unwrap().unwrap();
        assert!(!resuming.await.unwrap().unwrap().paused);

        assert_eq!(s.control.held.lock().unwrap().len(), 3);
        let still_held: Vec<_> = s.control.workers.lock().unwrap().iter().filter(|w| w.on_hold).map(|w| w.id.clone()).collect();
        assert!(still_held.is_empty(), "nothing stays held for the pause: {:?}", still_held);
        let decisions = s.ledgers.read(ORCH).unwrap().decisions;
        let tools: Vec<_> = decisions.iter().map(|d| d.tool.as_str()).collect();
        assert_eq!(tools, vec!["pause", "resume"]);
        assert!(decisions[0].at <= decisions[1].at, "each decision is stamped when its action started");
    }

    #[tokio::test]
    async fn a_pause_stops_holding_once_the_orchestrator_is_unpaused() {
        let control = FakeControl::with_projects(&["p"]);
        for id in ["w1", "w2"] {
            control.workers.lock().unwrap().push(my_worker(id, "p"));
        }
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *control.hold_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let s = started(control).await;
        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        while s.control.notices.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        // Unpaused by a path that does not take the pause lock.
        s.records.update(ORCH, |o| o.paused = false).unwrap();
        gate.add_permits(2);
        pausing.await.unwrap().unwrap();
        assert_eq!(s.control.held.lock().unwrap().len(), 1, "the second worker is not held");
        let outcome = s.ledgers.read(ORCH).unwrap().decisions[0].outcome.clone();
        assert!(outcome.contains("stopped because it was resumed"), "{}", outcome);
    }

    #[tokio::test]
    async fn workers_held_mid_turn_are_told_to_carry_on_after_a_resume() {
        use crate::agent_sessions::activity::SessionActivity;
        let control = FakeControl::with_projects(&["p"]);
        let mut working = my_worker("working", "p");
        working.activity = Some(SessionActivity::Question);
        control.workers.lock().unwrap().push(working);
        control.workers.lock().unwrap().push(my_worker("idle", "p"));
        let question = crate::agent_sessions::events::Question {
            id: "q".into(),
            header: String::new(),
            question: "Which branch?".into(),
            options: Vec::new(),
            multi_select: false,
            allow_other: true,
            secret: false,
        };
        let asked = SessionEvent::QuestionAsked { request_id: "r1".into(), questions: vec![question], answer_as_message: false, subagent_id: None };
        control.transcripts.lock().unwrap().insert("working".into(), vec![SessionEvent::TurnStarted, asked]);
        let s = started(control).await;

        pause(&s.running, ORCH).await.unwrap();
        let held_with = worker_of(&s.control, "working").held_with.unwrap();
        assert!(held_with.mid_turn);
        assert_eq!(held_with.open_requests, vec!["a question: Which branch?"]);
        resume(&s.running, ORCH).await.unwrap();

        let sent = s.control.sent.lock().unwrap().clone();
        assert_eq!(sent.len(), 1, "only the worker that was cut off gets a prompt: {:?}", sent);
        assert_eq!(sent[0].0, "working");
        assert!(sent[0].1.contains("- a question: Which branch?"), "{}", sent[0].1);
        assert!(sent[0].1.contains("Continue where you left off, and rerun anything that was cut off."));
        assert_eq!(*s.control.senders.lock().unwrap(), vec![tools::tests::triage()], "sent as the orchestrator, not the user");
    }

    #[tokio::test]
    async fn workers_listed_by_an_older_pause_are_released_once_and_the_list_is_cleared() {
        let control = FakeControl::with_projects(&["p"]);
        let old_hold = |id: &str| WorkerInfo {
            on_hold: true,
            running: false,
            activity: None,
            held_by: Some(ORCH.into()),
            ..my_worker(id, "p")
        };
        control.workers.lock().unwrap().push(old_hold("listed"));
        // Held by an older orch_hold: not in the list, so not the pause's.
        control.workers.lock().unwrap().push(old_hold("orch-held"));
        let s = started(control).await;
        s.records.update(ORCH, |o| o.paused = true).unwrap();
        s.ledgers.update(ORCH, |l| {
            l.held_by_pause = vec!["listed".into()];
            Ok(())
        })
        .unwrap();

        resume(&s.running, ORCH).await.unwrap();
        assert_eq!(*s.control.released.lock().unwrap(), vec!["listed".to_string()]);
        assert!(s.ledgers.read(ORCH).unwrap().held_by_pause.is_empty());
        assert!(worker_of(&s.control, "orch-held").on_hold);
        resume(&s.running, ORCH).await.unwrap();
        assert_eq!(s.control.released.lock().unwrap().len(), 1, "released once");
    }

    #[tokio::test]
    async fn at_start_an_unpaused_orchestrator_releases_what_its_pause_still_holds() {
        let control = FakeControl::with_projects(&["p"]);
        let paused_hold = WorkerInfo {
            on_hold: true,
            running: false,
            activity: None,
            held_by: Some(ORCH.into()),
            hold_reason: Some(HoldReason::Pause),
            ..my_worker("left", "p")
        };
        control.workers.lock().unwrap().push(paused_hold);
        let s = started(control).await;

        // Still paused: the hold stays for the user's resume.
        s.records.update(ORCH, |o| o.paused = true).unwrap();
        release_leftover(&s.running, ORCH).await.unwrap();
        assert!(s.control.released.lock().unwrap().is_empty());
        assert!(s.ledgers.read(ORCH).unwrap().decisions.is_empty());

        s.records.update(ORCH, |o| o.paused = false).unwrap();
        release_leftover(&s.running, ORCH).await.unwrap();
        assert_eq!(*s.control.released.lock().unwrap(), vec!["left".to_string()]);
        let decisions = s.ledgers.read(ORCH).unwrap().decisions;
        assert_eq!(decisions.len(), 1);
        assert!(decisions[0].outcome.starts_with("released 1 worker(s)"), "{}", decisions[0].outcome);

        // Nothing left: no decision is logged.
        release_leftover(&s.running, ORCH).await.unwrap();
        assert_eq!(s.ledgers.read(ORCH).unwrap().decisions.len(), 1);
    }

    fn grant() -> Grant {
        Grant { orchestrator_id: ORCH.into(), run_id: "run-1".into() }
    }

    /// Every notice in `id`'s transcript that is an error, in order.
    fn error_notices(control: &FakeControl, id: &str) -> Vec<String> {
        control
            .notices
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(sid, e)| match e {
                SessionEvent::Error { message } if sid == id => Some(message.clone()),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn after_a_resume_no_prompt_goes_to_a_worker_now_in_allow_all_or_to_a_review() {
        use crate::agent_sessions::activity::SessionActivity;
        use crate::agent_sessions::mode::PermissionMode;
        let control = FakeControl::with_projects(&["p"]);
        for id in ["switched", "review"] {
            let mut w = my_worker(id, "p");
            w.activity = Some(SessionActivity::Working);
            control.workers.lock().unwrap().push(w);
        }
        control.workers.lock().unwrap()[1].reviews = Some("switched".into());
        let s = started(control).await;
        pause(&s.running, ORCH).await.unwrap();
        // The user moves one worker to Allow all while the orchestrator is paused.
        s.control.workers.lock().unwrap()[0].permission_mode = PermissionMode::AllowAll;
        resume(&s.running, ORCH).await.unwrap();

        assert!(s.control.sent.lock().unwrap().is_empty(), "no orchestrator prompt into Allow all or a review");
        assert!(error_notices(&s.control, "switched")[0].contains("Allow all"));
        assert!(error_notices(&s.control, "review")[0].contains("it is a review"));
        assert!(worker_of(&s.control, "switched").held_with.is_some(), "kept for the user's next resume");
    }

    #[tokio::test]
    async fn pausing_the_orchestrator_ends_a_busy_worker_the_user_paused_and_holds_it_for_nobody() {
        let control = FakeControl::with_projects(&["p"]);
        let idle = WorkerInfo { paused: true, activity: Some(SessionActivity::Waiting), background_tasks: 0, ..my_worker("idle", "p") };
        let busy = WorkerInfo { paused: true, activity: Some(SessionActivity::Working), ..my_worker("busy", "p") };
        control.workers.lock().unwrap().extend([idle, busy, my_worker("other", "p")]);
        let s = started(control).await;
        pause(&s.running, ORCH).await.unwrap();
        assert_eq!(*s.control.ended.lock().unwrap(), vec!["busy".to_string()]);
        assert_eq!(*s.control.held.lock().unwrap(), vec!["other".to_string()]);
        assert!(worker_of(&s.control, "idle").running, "an idle one has nothing to stop");
        let outcome = s.running.ledgers.read(ORCH).unwrap().decisions.last().cloned().unwrap().outcome;
        assert_eq!(outcome, "paused; held 1 worker(s); ended 1 worker(s) the user paused");

        resume(&s.running, ORCH).await.unwrap();
        assert_eq!(*s.control.released.lock().unwrap(), vec!["other".to_string()]);
        let busy = worker_of(&s.control, "busy");
        assert!(busy.paused && !busy.running && !busy.on_hold, "only the user restarts it");
    }

    #[tokio::test]
    async fn a_worker_the_user_pauses_while_its_hold_runs_counts_as_ended() {
        const W: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(WorkerInfo { activity: Some(SessionActivity::Working), ..my_worker(W, "p") });
        control.places.lock().unwrap().insert(W.into(), crate::orchestrators::control::WorkPlace {
            worktree: "/w".into(),
            branch: Some("work".into()),
            main_checkout: "/m".into(),
            target: Some("main".into()),
            readiness: crate::orchestrators::work::Readiness::NotReady,
        });
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *control.hold_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let s = started(control).await;
        let item = ledger::WorkItem {
            session_id: W.into(),
            project: "p".into(),
            external_ref: None,
            title: "x".into(),
            stage: ledger::Stage::Working,
            started_at: "t".into(),
            updated_at: "t".into(),
        };
        s.ledgers.update(ORCH, |l| Ok(l.upsert_work(item))).unwrap();
        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        while s.control.notices.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        s.control.workers.lock().unwrap()[0].paused = true;
        gate.add_permits(1);
        pausing.await.unwrap().unwrap();
        let ledger = s.ledgers.read(ORCH).unwrap();
        assert_eq!(ledger.decisions.last().unwrap().outcome, "paused; held 0 worker(s); ended 1 worker(s) the user paused");
        assert_eq!(ledger.work[0].stage, ledger::Stage::Waiting, "its stage was worked out again");
    }

    #[tokio::test]
    async fn a_hold_the_user_places_while_a_pause_runs_stays_the_users() {
        let control = FakeControl::with_projects(&["p"]);
        for id in ["w1", "w2"] {
            control.workers.lock().unwrap().push(my_worker(id, "p"));
        }
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *control.hold_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let s = started(control).await;
        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        while s.control.notices.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        // The pause read its workers already. The user holds w2 now.
        {
            let mut workers = s.control.workers.lock().unwrap();
            let w2 = workers.iter_mut().find(|w| w.id == "w2").unwrap();
            w2.on_hold = true;
            w2.running = false;
            w2.hold_reason = Some(HoldReason::User);
        }
        gate.add_permits(2);
        pausing.await.unwrap().unwrap();
        let w2 = worker_of(&s.control, "w2");
        assert_eq!((w2.held_by, w2.hold_reason), (None, Some(HoldReason::User)), "the pause did not take it over");
        resume(&s.running, ORCH).await.unwrap();
        assert!(worker_of(&s.control, "w2").on_hold, "the resume leaves the user's hold");
        assert_eq!(*s.control.released.lock().unwrap(), vec!["w1".to_string()]);
    }

    #[tokio::test]
    async fn a_tool_in_flight_finishes_before_a_pause_and_none_acts_once_it_began() {
        let control = FakeControl::with_projects(&["p"]);
        for id in ["w1", "w2"] {
            control.workers.lock().unwrap().push(my_worker(id, "p"));
        }
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *control.hold_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let s = started(control).await;
        s.records.update(ORCH, |o| o.policy.send_message.allow = true).unwrap();

        // orch_hold is in flight, waiting inside its hold.
        let holding = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move {
                let params = tools::HoldParams { session_id: "w1".into(), reason: "r".into(), force: None };
                running.toolbox.hold(&grant(), params).await
            })
        };
        while s.control.notices.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(!s.records.load(ORCH).unwrap().paused, "the pause waits for the tool in flight");
        // An answer cannot wait off the runtime, so it is refused while the
        // pause waits for the lock.
        let answer = tools::AnswerParams { session_id: "w2".into(), request_id: "q".into(), answers: HashMap::new(), reason: "r".into() };
        assert!(s.running.toolbox.answer(&grant(), answer).unwrap_err().contains("being paused or resumed"));
        gate.add_permits(2);
        holding.await.unwrap().unwrap();
        pausing.await.unwrap().unwrap();
        assert_eq!(worker_of(&s.control, "w1").hold_reason, Some(HoldReason::Orchestrator), "the tool's hold came first");
        assert_eq!(worker_of(&s.control, "w2").hold_reason, Some(HoldReason::Pause));

        // A tool that starts after the pause began acts on nothing.
        let send = tools::SendParams { session_id: "w2".into(), text: "hi".into(), client_id: "c1".into(), reason: "r".into() };
        assert!(s.running.toolbox.send(&grant(), send).await.unwrap_err().contains("paused"));
    }

    #[tokio::test]
    async fn an_answer_is_refused_while_a_pause_holds_the_lock() {
        let s = started(FakeControl::with_projects(&["p"])).await;
        let lock = s.running.pause_lock(ORCH);
        let _pausing = lock.write().await;
        let answer = tools::AnswerParams { session_id: "w1".into(), request_id: "q".into(), answers: HashMap::new(), reason: "r".into() };
        let err = s.running.toolbox.answer(&grant(), answer).unwrap_err();
        assert!(err.contains("being paused or resumed"), "{}", err);
    }

    #[tokio::test]
    async fn a_pause_that_cannot_read_its_record_stops_holding_and_still_logs() {
        let control = FakeControl::with_projects(&["p"]);
        for id in ["w1", "w2"] {
            control.workers.lock().unwrap().push(my_worker(id, "p"));
        }
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *control.hold_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let changes = Arc::new(Mutex::new(0));
        let mut s = started(control).await;
        let heard = Arc::clone(&changes);
        Arc::get_mut(&mut s.running).unwrap().on_change = Arc::new(move |_: &str| *heard.lock().unwrap() += 1);
        let pausing = {
            let running = Arc::clone(&s.running);
            tokio::spawn(async move { pause(&running, ORCH).await })
        };
        while s.control.notices.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
        let file = s.records.folder(ORCH).unwrap().join("orchestrator.json");
        let saved = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, "not json").unwrap();
        gate.add_permits(2);
        pausing.await.unwrap().unwrap();
        std::fs::write(&file, saved).unwrap();
        assert_eq!(s.control.held.lock().unwrap().len(), 1, "holding stopped at the unreadable record");
        let decision = s.ledgers.read(ORCH).unwrap().decisions[0].clone();
        assert!(decision.outcome.contains("could not be read"), "{}", decision.outcome);
        assert_eq!(*changes.lock().unwrap(), 1, "the GUI hears the change");
    }
}
