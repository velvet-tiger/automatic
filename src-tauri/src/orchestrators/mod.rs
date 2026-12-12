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
//! Shown only when the beta `agent_sessions_enabled` setting is on. The
//! endpoint and router start only then.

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
use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc;

use crate::agent_sessions::choice::ModelChoice;
use crate::agent_sessions::events::{OrchestratorAction, SessionEvent};
use crate::agent_sessions::extra_mcp::{self, ExtraServer, SecretHeader};
use crate::agent_sessions::launch::{self, LaunchSpec};
use crate::agent_sessions::mode::PermissionMode;
use crate::agent_sessions::registry::EventSink;
use crate::agent_sessions::AgentKind;

use control::SessionControl;
use endpoint::{Endpoint, Grants};
use ledger::{Decision, LedgerStore};
use record::{Orchestrator, OrchestratorStore};
use runs::{Input, Router, RouterConfig};
use engine::Engine;
use tools::{StageSink, Toolbox};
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
/// project sync would write them (OAuth servers become `mcp-proxy` stubs),
/// with every secret in the run's environment, never on its command line
/// and never in a file.
pub fn run_launch_spec(
    kind: AgentKind,
    folder: &Path,
    choice: &ModelChoice,
    access: &control::RunAccess,
    mcp_servers: &[String],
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
    std::fs::create_dir_all(folder).map_err(|e| format!("Could not create {}: {}", folder.display(), e))?;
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
    launch::launch_spec(kind, program, folder, None, choice, PermissionMode::Ask)?.with_extra_servers(kind, &servers)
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
}

impl Running {
    /// Run the engine's turn-end steps for worker `session_id` off the
    /// async runtime, then send its messages and stage moves.
    fn after_turn(self: &Arc<Self>, session_id: String) {
        let running = Arc::clone(self);
        tokio::spawn(async move {
            let engine = Arc::clone(&running.engine);
            let id = session_id.clone();
            match tokio::task::spawn_blocking(move || engine.after_turn(&id)).await {
                Ok(Ok(outcome)) => tools::deliver(running.control.as_ref(), &running.ledgers, outcome, &running.stage_sink).await,
                Ok(Err(e)) => eprintln!("[automatic] could not move the work of session {} on: {}", session_id, e),
                Err(e) => eprintln!("[automatic] the work step for session {} stopped: {}", session_id, e),
            }
        });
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
}

/// The orchestrator service in the app. Held in app state from the start;
/// [`Hub::start`] brings it up when the beta is on.
#[derive(Default)]
pub struct Hub {
    starting: tokio::sync::Mutex<()>,
    running: Mutex<Option<Arc<Running>>>,
    /// Each live session's event sink, so an orchestrator can record a
    /// provenance notice in a worker's transcript.
    sinks: Mutex<HashMap<String, EventSink>>,
    /// The session the user has open, as the GUI last reported it.
    focused: Mutex<Option<String>>,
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
        let ledgers = LedgerStore::new(records.clone());
        let grants = Arc::new(Grants::default());
        let (inputs, receiver) = mpsc::unbounded_channel();
        let stage_inputs = inputs.clone();
        let stage_sink: StageSink = Arc::new(move |moved| {
            if stage_inputs.send(Input::Stage(moved)).is_err() {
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
        ));
        let engine = toolbox.engine();
        let endpoint = Endpoint::start(toolbox, Arc::clone(&grants)).await?;
        let router = Router::new(
            Arc::clone(&control),
            records.clone(),
            ledgers.clone(),
            grants,
            endpoint.url(),
            RouterConfig::default(),
            Arc::clone(&on_change),
            Arc::new(chrono::Utc::now),
        );
        tokio::spawn(router.run(receiver));
        let running = Arc::new(Running { records, ledgers, control, endpoint, inputs, on_change, engine, stage_sink });
        *self.running.lock().unwrap() = Some(Arc::clone(&running));
        Ok(running)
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
    /// to orchestrators. Never blocks: it runs on the session's own task.
    pub fn observe(&self, origin: &SessionOrigin, event: &SessionEvent) {
        if matches!(event, SessionEvent::Exited { .. }) {
            self.sinks.lock().unwrap().remove(&origin.session_id);
        }
        let Some(running) = self.running() else { return };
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
        // A turn of a worker an orchestrator started may move its work on.
        let turn_ended = matches!(event, SessionEvent::TurnEnded { .. });
        if turn_ended && origin.run_of.is_none() && origin.started_by.is_some() {
            running.after_turn(origin.session_id.clone());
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
    let orchestrator = Orchestrator { paused: true, ..running.records.load(id)? };
    running.records.save(&orchestrator)?;
    running.send(Input::Stop { orchestrator_id: id.to_string() });
    let mut held = Vec::new();
    let workers = running.control.workers()?;
    for worker in workers.into_iter().filter(|w| w.running && w.orchestrator_id.as_deref() == Some(id)) {
        // Recorded first: once held, the session has no live transcript.
        running.control.notice(&worker.id, acted(&orchestrator.name, OrchestratorAction::Held));
        match running.control.hold_worker(worker.id.clone()).await {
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
    let orchestrator = Orchestrator { paused: false, ..running.records.load(id)? };
    running.records.save(&orchestrator)?;
    let held = running.ledgers.read(id)?.held_by_pause;
    let mut kept = Vec::new();
    for session in held {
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

/// Delete orchestrator `id`: end its run, then remove its record and
/// ledger. Its workers stay, as ordinary sessions.
pub fn delete(running: &Running, id: &str) -> Result<(), String> {
    running.send(Input::Stop { orchestrator_id: id.to_string() });
    running.records.delete(id)?;
    running.changed(id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrators::record::Preset;
    use crate::orchestrators::tools::tests::{fixture_with, my_worker, FakeControl, ORCH};

    #[tokio::test]
    async fn pause_ends_the_run_and_holds_its_workers_and_resume_reverses_it() {
        let control = FakeControl::with_projects(&["p"]);
        control.workers.lock().unwrap().push(my_worker("mine", "p"));
        control.workers.lock().unwrap().push(tools::tests::worker("users", "p"));
        let f = fixture_with(control, Preset::Dispatcher);
        let engine = f.toolbox.engine();
        let endpoint = Endpoint::start(Arc::new(f.toolbox), Arc::new(Grants::default())).await.unwrap();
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
    }
}
