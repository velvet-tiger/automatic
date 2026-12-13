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
pub mod runs;
pub mod tools;
pub mod untrusted;
pub mod work;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::agent_sessions::choice::ModelChoice;
use crate::agent_sessions::events::{OrchestratorAction, SessionEvent, TurnStop};
use crate::agent_sessions::extra_mcp::{self, ExtraServer, SecretHeader};
use crate::agent_sessions::launch::{self, LaunchSpec};
use crate::agent_sessions::mode::PermissionMode;
use crate::agent_sessions::registry::EventSink;
use crate::agent_sessions::AgentKind;

use control::SessionControl;
use policy::PlanUse;
use endpoint::{Endpoint, Grants};
use ledger::{Decision, LedgerStore};
use record::{Orchestrator, OrchestratorStore};
use runs::{Input, Router, RouterConfig};
use engine::Engine;
use tools::{MessageSink, StageSink, Toolbox};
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
/// settings of any kind. The run asks before any tool other than the
/// orchestrator tools.
///
/// The run also gets the library MCP servers named in `mcp_servers`, as a
/// project sync would write them (OAuth servers become `mcp-proxy` stubs).
/// No secret goes on its command line. For Claude they go in a config file
/// only the user can read, in a private folder outside the run folder,
/// removed when run `run_id` ends; for Codex in variables its shell cannot
/// see. See [`extra_mcp`].
pub fn run_launch_spec(
    kind: AgentKind,
    folder: &Path,
    choice: &ModelChoice,
    access: &control::RunAccess,
    mcp_servers: &[String],
    run_id: &str,
) -> Result<LaunchSpec, String> {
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
    let program = crate::agent_sessions::setup::ready_program(kind)?;
    let private = root.private_file(id, run_id)?;
    launch::launch_spec(kind, program, folder, None, choice, PermissionMode::Ask)?.with_extra_servers(kind, &servers, |text| {
        record::write_private(&private, text)?;
        Ok(private.clone())
    })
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

/// The file the last known weekly use is kept in, so the limit holds after
/// a restart: `<automatic dir>/orchestrators/usage.json`.
fn usage_file() -> Result<PathBuf, String> {
    Ok(crate::core::get_automatic_dir()?.join("orchestrators").join("usage.json"))
}

/// The plan use kept in `path`. A missing file is none. Blocks.
pub fn load_usage(path: &Path) -> Result<HashMap<AgentKind, KnownUse>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("The plan use file {} is damaged: {}", path.display(), e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
    }
}

/// Keep `usage`, copy number `generation`, in `path`. Blocks. One save at
/// a time, and a copy older than the last one written is dropped, so a
/// late save never puts back an older figure.
pub fn save_usage(path: &Path, usage: &HashMap<AgentKind, KnownUse>, generation: u64) -> Result<(), String> {
    static LAST_WRITTEN: Mutex<u64> = Mutex::new(0);
    save_usage_after(path, usage, generation, &LAST_WRITTEN)
}

/// [`save_usage`], with the last written copy's number in `last_written`.
fn save_usage_after(path: &Path, usage: &HashMap<AgentKind, KnownUse>, generation: u64, last_written: &Mutex<u64>) -> Result<(), String> {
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

/// The library servers `names`, as sync builds them. Refuses a name that
/// is not in the library, or that sync would leave out (blocked, or kept
/// for one project), so a run never starts without a server it was given.
fn library_servers(names: &[String]) -> Result<Vec<ExtraServer>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let configs = crate::sync::load_mcp_server_configs(names)?;
    let built = crate::sync::build_global_selected_servers(names, &configs)?;
    names
        .iter()
        .map(|name| {
            let config = built.get(name).ok_or_else(|| {
                format!("The MCP server '{}' is not in the library, or cannot be used outside its project", name)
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
    stage_sink: StageSink,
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
                    let on_change = Arc::clone(&running.on_change);
                    tools::deliver(running.control.as_ref(), &running.records, &running.ledgers, outcome, &running.stage_sink, on_change.as_ref())
                        .await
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

    fn log(&self, id: &str, tool: &str, reason: &str, outcome: &str, also: impl FnOnce(&mut ledger::Ledger)) -> Result<(), String> {
        self.ledgers.update(id, |l| {
            also(l);
            l.record_decision(Decision {
                at: chrono::Utc::now().to_rfc3339(),
                tool: tool.to_string(),
                target: None,
                reason: reason.to_string(),
                outcome: outcome.to_string(),
            });
            Ok(())
        })
    }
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
    /// What each agent last reported about its weekly plan use, kept on
    /// disk too.
    weekly_use: Mutex<HashMap<AgentKind, KnownUse>>,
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
        let message_inputs = inputs.clone();
        let message_sink: MessageSink = Arc::new(move |m: tools::PeerMessage| {
            let input = Input::Orchestrator { from: m.from, from_name: m.from_name, to: m.to, text: m.text, at: m.at };
            if message_inputs.send(input).is_err() {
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
            message_sink,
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
        .with_switch(Arc::clone(&enabled), Arc::new(read_beta_setting));
        tokio::spawn(router.run(receiver));
        let running = Arc::new(Running { records, ledgers, control, endpoint, inputs, on_change, engine, stage_sink, toolbox, enabled });
        *self.running.lock().unwrap() = Some(Arc::clone(&running));
        running.catch_up();
        Ok(running)
    }

    /// The plan use `agent` last reported, as the policy checks it.
    pub fn weekly_use(&self, agent: AgentKind) -> PlanUse {
        let now = chrono::Utc::now().timestamp();
        self.weekly_use.lock().unwrap().get(&agent).map_or(PlanUse::Unknown, |u| u.at(now))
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
                KnownUse::merged(known.get(&origin.agent).copied(), limits).map(|merged| {
                    known.insert(origin.agent, merged);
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
/// worker it started that is running. The held workers are kept in the
/// ledger, so [`resume`] can release them. A worker that cannot be held is
/// logged and the rest go on.
pub async fn pause(running: &Running, id: &str) -> Result<Orchestrator, String> {
    let orchestrator = running.records.update(id, |o| o.paused = true)?;
    running.send(Input::Stop { orchestrator_id: id.to_string() });
    let mut held = Vec::new();
    let workers = running.control.workers()?;
    for worker in workers.into_iter().filter(|w| w.running && w.orchestrator_id.as_deref() == Some(id)) {
        // Recorded first: once held, the session has no live transcript.
        running.control.notice(&worker.id, acted(&orchestrator.name, OrchestratorAction::Held));
        match running.control.hold_worker(worker.id.clone(), id.to_string()).await {
            Ok(()) => held.push(worker.id),
            Err(e) => eprintln!("[automatic] could not hold worker {} while pausing: {}", worker.id, e),
        }
    }
    let outcome = format!("paused; held {} worker(s)", held.len());
    running.log(id, "pause", "The user paused the orchestrator", &outcome, |l| {
        for session in held {
            if !l.held_by_pause.contains(&session) {
                l.held_by_pause.push(session);
            }
        }
    })?;
    running.changed(id);
    Ok(orchestrator)
}

/// Resume orchestrator `id`: save it unpaused and release the workers that
/// [`pause`] held. A worker that cannot be released stays listed for the
/// next resume.
pub async fn resume(running: &Running, id: &str) -> Result<Orchestrator, String> {
    let orchestrator = running.records.update(id, |o| o.paused = false)?;
    let held = running.ledgers.read(id)?.held_by_pause;
    let workers = running.control.workers()?;
    let mut kept = Vec::new();
    for session in held {
        // A worker the user has held since, or took off hold, is theirs.
        let still_ours = workers.iter().any(|w| w.id == session && w.on_hold && w.held_by.as_deref() == Some(id));
        if !still_ours {
            continue;
        }
        match running.control.release_worker(session.clone()).await {
            Ok(()) => running.control.notice(&session, acted(&orchestrator.name, OrchestratorAction::Resumed)),
            Err(e) => {
                eprintln!("[automatic] could not release worker {} while resuming: {}", session, e);
                kept.push(session);
            }
        }
    }
    let outcome = if kept.is_empty() { "resumed".to_string() } else { format!("resumed; {} worker(s) could not be released", kept.len()) };
    running.log(id, "resume", "The user resumed the orchestrator", &outcome, |l| l.held_by_pause = kept)?;
    running.changed(id);
    Ok(orchestrator)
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

#[cfg(test)]
mod tests {
    use super::*;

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
        save_usage_after(&path, &HashMap::from([(AgentKind::Claude, used), (AgentKind::Codex, KnownUse::NoWeeklyLimit)]), 1, &last).unwrap();
        let loaded = load_usage(&path).unwrap();
        assert_eq!(loaded[&AgentKind::Claude].at(1_000), PlanUse::Used(40.0));
        assert_eq!(loaded[&AgentKind::Claude].at(2_000), PlanUse::Used(0.0), "after the reset nothing is used yet");
        assert_eq!(loaded[&AgentKind::Codex].at(1_000), PlanUse::NoWeeklyLimit, "a plan with no weekly limit is kept as such");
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
                    save_usage_after(&path, &HashMap::from([(AgentKind::Claude, used)]), n, &last).unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let kept = load_usage(&path).unwrap()[&AgentKind::Claude].at(0);
        assert_eq!(kept, PlanUse::Used(f64::from(*last.lock().unwrap() as u32)), "the file holds the last copy written");
    }

    #[test]
    fn an_older_usage_copy_never_overwrites_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let last = Mutex::new(0);
        let at = |p: f64| HashMap::from([(AgentKind::Claude, KnownUse::Weekly(WeeklyUse { percent: p, resets_at: None }))]);
        save_usage_after(&path, &at(20.0), 2, &last).unwrap();
        save_usage_after(&path, &at(10.0), 1, &last).unwrap();
        assert_eq!(load_usage(&path).unwrap()[&AgentKind::Claude].at(0), PlanUse::Used(20.0));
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
    use crate::orchestrators::tools::tests::{fixture_with, my_worker, FakeControl, ORCH};

    #[tokio::test]
    async fn pause_ends_the_run_and_holds_its_workers_and_resume_reverses_it() {
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(my_worker("mine", "p"));
        control.workers.lock().unwrap().push(tools::tests::worker("users", "p"));
        let f = fixture_with(control, Preset::Dispatcher);
        let engine = f.toolbox.engine();
        let toolbox = Arc::new(f.toolbox);
        let endpoint = Endpoint::start(Arc::clone(&toolbox), Arc::new(Grants::default())).await.unwrap();
        let (inputs, mut heard) = mpsc::unbounded_channel();
        let running = Running {
            records: f.records.clone(),
            ledgers: f.ledgers.clone(),
            control: f.control.clone(),
            endpoint,
            inputs,
            on_change: Arc::new(|_: &str| {}),
            engine,
            stage_sink: Arc::new(|_| {}),
            toolbox,
            enabled: Arc::new(AtomicBool::new(true)),
        };

        assert!(pause(&running, ORCH).await.unwrap().paused);
        assert!(matches!(heard.try_recv(), Ok(Input::Stop { orchestrator_id }) if orchestrator_id == ORCH));
        assert_eq!(*f.control.held.lock().unwrap(), vec!["mine".to_string()], "the user's session is left alone");
        assert_eq!(f.ledgers.read(ORCH).unwrap().held_by_pause, vec!["mine".to_string()]);
        assert!(send_user_message(&running, ORCH, "hi").unwrap_err().contains("Resume"));
        let held_notice = f.control.notices.lock().unwrap()[0].clone();
        assert!(matches!(held_notice.1, SessionEvent::OrchestratorActed { action: OrchestratorAction::Held, .. }));

        assert!(!resume(&running, ORCH).await.unwrap().paused);
        assert_eq!(*f.control.released.lock().unwrap(), vec!["mine".to_string()]);
        assert!(f.ledgers.read(ORCH).unwrap().held_by_pause.is_empty());
        let resumed = f.control.notices.lock().unwrap().last().cloned().unwrap();
        assert!(matches!(resumed.1, SessionEvent::OrchestratorActed { action: OrchestratorAction::Resumed, .. }));

        // A worker the user holds after a pause stays held on resume.
        pause(&running, ORCH).await.unwrap();
        f.control.workers.lock().unwrap().iter_mut().find(|w| w.id == "mine").unwrap().held_by = None;
        resume(&running, ORCH).await.unwrap();
        assert_eq!(f.control.released.lock().unwrap().len(), 1, "the user's hold is left alone");
    }
}
