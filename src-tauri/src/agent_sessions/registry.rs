//! The live agent sessions and the processes behind them.
//!
//! [`prepare_launch`] finds and checks the CLI; it blocks, so callers run it
//! off the async runtime. [`SessionRegistry::start`] spawns the process and
//! a task that runs [`run_session`] over its stdio until the session ends.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{mpsc, oneshot, watch};

use super::activity::{Activity, Attention, OpenRequests, SessionActivity};
use super::attachments;
use super::choice::ModelChoice;
use super::mode::PermissionMode;
use super::next_step::NextStepState;
use super::claude::ClaudeProtocol;
use super::codex::CodexProtocol;
use super::cursor::CursorProtocol;
use super::events::SessionEvent;
use super::instructions::{self, SessionFacts};
use super::launch::{self, LaunchSpec};
use super::session::{run_session, AgentProtocol, SessionCommand, SessionEnd};
use super::setup;
use super::transcript::{Recorder, SavedEvent, TranscriptStore};
use super::trust::TrustStore;
use super::AgentKind;

/// How long a CLI gets to exit after its input closes before its process
/// group is signalled.
const EXIT_GRACE: Duration = Duration::from_secs(3);
/// Commands queued for one session before `send` reports it as busy.
const COMMAND_QUEUE: usize = 32;
/// How long to wait for the rest of stderr after the CLI exits.
const STDERR_DRAIN: Duration = Duration::from_secs(1);
/// Stderr lines kept for the "process ended" message.
const STDERR_TAIL: usize = 20;

/// The launch for a session of `kind` on `plan` (`None`: the Default plan)
/// in `project_dir`, with the model and effort in `choice` and the
/// permission `mode`. The agent's instructions are rendered from `facts`.
/// Refuses a plan that was removed. Blocks.
///
/// Refuses a folder the user has not trusted in `trust`: the CLI would
/// apply that folder's own hooks, MCP servers and permissions at once.
#[allow(clippy::too_many_arguments)]
pub fn prepare_launch(
    kind: AgentKind,
    plan: Option<&str>,
    project_dir: &Path,
    trust: &TrustStore,
    resume: Option<&str>,
    choice: &ModelChoice,
    mode: PermissionMode,
    facts: &SessionFacts,
) -> Result<LaunchSpec, String> {
    if !project_dir.is_dir() {
        return Err(format!("The project folder '{}' does not exist", project_dir.display()));
    }
    if !trust.is_trusted_for(project_dir, kind)? {
        if trust.is_trusted(project_dir)? {
            return Err(format!(
                "The folder '{}' holds Cursor settings that Automatic did not show when you trusted it. To review and trust them, start a new Cursor session in this project from New session.",
                project_dir.display()
            ));
        }
        return Err(format!(
            "Trust the folder '{}' before starting a session there",
            project_dir.display()
        ));
    }
    let (program, plan) = setup::ready_program(kind, plan)?;
    let mut spec = launch::launch_spec(kind, program, project_dir, resume, choice, mode, instructions::session_instructions(facts))?
        .with_plan(kind, plan.as_ref());
    if let Some(plan) = &plan {
        // The Default plan's user rules and hooks apply on every plan.
        spec.args.extend(crate::sync::plan_homes::prepare_plan_launch(kind, plan)?);
    }
    Ok(spec)
}

/// Receives every event of every session, tagged with the session id.
pub type EventSink = Arc<dyn Fn(&str, SessionEvent) + Send + Sync>;

/// Hears when a session starts to wait for the user, tagged with the
/// session id. Called after the event went to the [`EventSink`].
pub type AttentionSink = Arc<dyn Fn(&str, Attention) + Send + Sync>;

struct SessionHandle {
    /// The CLI the session runs, so an update of that CLI can wait for it.
    kind: AgentKind,
    commands: mpsc::Sender<SessionCommand>,
    pid: Option<u32>,
    activity: Activity,
    /// Turns true once the session task has finished, after `Exited`.
    ended: watch::Receiver<bool>,
}

/// What one running session is doing, and since when (RFC 3339).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveActivity {
    pub state: SessionActivity,
    pub since: String,
    /// Open background tasks that are not subagents, such as shells.
    pub background_tasks: usize,
    /// How many of them the agent may be waiting for, as opposed to servers
    /// it left running. See [`Activity::awaited_background_tasks`].
    pub awaited_background_tasks: usize,
    /// What each open background task is.
    pub background_task_descriptions: Vec<String>,
    /// Whether a failed turn waits to be retried.
    pub retry_pending: bool,
    /// Whether a turn is in progress, as opposed to only a subagent running on.
    pub turn_active: bool,
    /// The ids of the subagents running now, sorted.
    pub running_subagents: Vec<String>,
}

/// What one running session's agent has open, for deciding whether it can
/// take a turn in a queue and whether its run there is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWork {
    /// What the agent is doing, without the session requests that wait for
    /// the user. See [`Activity::agent_state`].
    pub state: SessionActivity,
    pub turn_active: bool,
    /// Whether a failed turn waits to be retried.
    pub retry_pending: bool,
    /// The ids of the open background tasks, however old, and of the
    /// running subagents.
    pub tasks: BTreeSet<String>,
    pub subagents: BTreeSet<String>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Sends one numbered event to the GUI: session id, sequence, event.
pub type Emit = Arc<dyn Fn(&str, u64, SessionEvent) + Send + Sync>;

/// A sink that saves each event with `recorder`, then sends it on with
/// its sequence number. A failed save is told to the user once, as an
/// error event, and the session goes on. Events are sent in the order of
/// their numbers: the page drops one that comes after a higher number.
pub fn recording_sink(recorder: Arc<Recorder>, emit: Emit) -> EventSink {
    let in_order = Mutex::new(());
    Arc::new(move |session_id: &str, event: SessionEvent| {
        let _in_order = in_order.lock().unwrap();
        let recorded = recorder.record(&event);
        emit(session_id, recorded.seq, event);
        if let Some(message) = recorded.save_error {
            let error = SessionEvent::Error { message };
            let seq = recorder.record(&error).seq;
            emit(session_id, seq, error);
        }
    })
}

/// The live sessions, by Automatic's session id. Held in Tauri state. A
/// clone shares the same live sessions, for work that runs on another
/// thread.
#[derive(Default, Clone)]
pub struct SessionRegistry {
    sessions: Arc<Mutex<HashMap<String, SessionHandle>>>,
    /// Set by [`SessionRegistry::terminate_all`]. Once it is set, a
    /// session that ends records no `exited` event, so its record stays
    /// live and the app resumes it on its next start.
    shutting_down: Arc<AtomicBool>,
    /// What records each running session. The session's sink owns the
    /// recorder, so an entry is dead once the session has ended.
    recorders: Arc<Mutex<HashMap<String, Weak<Recorder>>>>,
    /// How many starts of each saved session are being prepared.
    starting: Arc<Mutex<HashMap<String, usize>>>,
}

/// Marks a saved session as starting until it is dropped.
pub struct StartingMark {
    starting: Arc<Mutex<HashMap<String, usize>>>,
    session_id: String,
}

impl Drop for StartingMark {
    fn drop(&mut self) {
        let mut starting = self.starting.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = starting.get_mut(&self.session_id) {
            *count -= 1;
            if *count == 0 {
                starting.remove(&self.session_id);
            }
        }
    }
}

impl SessionRegistry {
    /// Mark saved session `session_id` as starting, from before its record is
    /// read until the returned mark is dropped, so nothing deletes it before
    /// it counts as running.
    pub fn mark_starting(&self, session_id: &str) -> StartingMark {
        let mut starting = self.starting.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *starting.entry(session_id.to_string()).or_default() += 1;
        StartingMark { starting: Arc::clone(&self.starting), session_id: session_id.to_string() }
    }

    /// [`SessionRegistry::mark_starting`], or `None` when a start of the
    /// session is already being prepared.
    pub fn try_mark_starting(&self, session_id: &str) -> Option<StartingMark> {
        let mut starting = self.starting.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if starting.contains_key(session_id) {
            return None;
        }
        starting.insert(session_id.to_string(), 1);
        Some(StartingMark { starting: Arc::clone(&self.starting), session_id: session_id.to_string() })
    }

    /// Whether a start of session `session_id` is being prepared, or a stop
    /// that is part of one, or of a hold.
    pub fn is_starting(&self, session_id: &str) -> bool {
        self.starting.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains_key(session_id)
    }

    /// Whether session `session_id` is running or being started. Starting is
    /// read first: a session leaves it only once it runs or failed to.
    pub fn is_in_use(&self, session_id: &str) -> bool {
        self.is_starting(session_id) || self.is_running(session_id)
    }

    /// What records session `session_id`, or `None` when it is not running.
    fn recorder(&self, session_id: &str) -> Option<Arc<Recorder>> {
        self.recorders.lock().unwrap().get(session_id).and_then(Weak::upgrade)
    }

    /// Session `session_id`'s saved events, in order. A running session is
    /// read through its recorder, which keeps the numbers of its later
    /// events above the ones read here. Blocks.
    pub fn read_events(&self, store: &TranscriptStore, session_id: &str) -> Result<Vec<SavedEvent>, String> {
        match self.recorder(session_id) {
            Some(recorder) => recorder.read_events(),
            None => store.read_events(session_id),
        }
    }

    /// [`SessionRegistry::start`] for a session whose `sink` saves its events
    /// with `recorder`. The transcript is then read through that recorder.
    pub fn start_recorded(
        &self,
        kind: AgentKind,
        spec: &LaunchSpec,
        session_id: &str,
        recorder: &Arc<Recorder>,
        sink: EventSink,
        on_attention: AttentionSink,
    ) -> Result<(), String> {
        self.start_with(kind, spec, session_id, Some(recorder), sink, on_attention)
    }

    /// Start the CLI described by `spec` as session `session_id`. Must run
    /// inside a tokio runtime. Refuses an id that is already running.
    /// `sink` gets every event. `on_attention` hears when the session starts
    /// to wait for the user.
    pub fn start(
        &self,
        kind: AgentKind,
        spec: &LaunchSpec,
        session_id: &str,
        sink: EventSink,
        on_attention: AttentionSink,
    ) -> Result<(), String> {
        self.start_with(kind, spec, session_id, None, sink, on_attention)
    }

    fn start_with(
        &self,
        kind: AgentKind,
        spec: &LaunchSpec,
        session_id: &str,
        recorder: Option<&Arc<Recorder>>,
        sink: EventSink,
        on_attention: AttentionSink,
    ) -> Result<(), String> {
        // Held from the check to the insert, so two starts of one id
        // cannot both spawn a CLI.
        let mut live = self.sessions.lock().unwrap();
        if live.contains_key(session_id) {
            return Err("This session is already running".into());
        }
        // Checked again under the lock that removing a plan also holds, so
        // a plan removed since the launch was prepared never runs.
        if let Some(plan) = &spec.plan {
            setup::confirm_plan(kind, plan)?;
        }
        let protocol: Box<dyn AgentProtocol> = match kind {
            AgentKind::Claude => {
                // Claude may read this session's attachments without asking.
                let attachments_dir = attachments::session_dir(&attachments::default_root()?, session_id)?;
                Box::new(
                    ClaudeProtocol::with_mode(spec.mode)
                        .with_choice(spec.choice.clone())
                        .with_attachments_dir(attachments_dir),
                )
            }
            AgentKind::Codex => Box::new(CodexProtocol::from_spec(spec)),
            AgentKind::Cursor => Box::new(CursorProtocol::from_spec(spec)),
        };

        // Claude reads its instructions from a private file, kept until the
        // session ends: `None` when nothing was written.
        let mut written_root = None;
        let spec = spec.clone().with_instructions_file(kind, |text| {
            let root = launch::instructions_root()?;
            let path = launch::write_instructions_file(&root, session_id, text)?;
            written_root = Some(root);
            Ok(path)
        })?;
        let remove_instructions = {
            let session_id = session_id.to_string();
            move || {
                if let Some(root) = &written_root {
                    launch::remove_instructions_file(root, &session_id);
                }
            }
        };
        let spawned = launch::spawn_cli(&spec).and_then(|mut child| {
            let stdin = child.stdin.take().ok_or("The agent's input was not piped")?;
            let stdout = child.stdout.take().ok_or("The agent's output was not piped")?;
            let stderr = child.stderr.take().ok_or("The agent's error output was not piped")?;
            Ok((child, stdin, stdout, stderr))
        });
        let (mut child, stdin, stdout, stderr) = match spawned {
            Ok(parts) => parts,
            Err(e) => {
                remove_instructions();
                return Err(e);
            }
        };
        let pid = child.id();
        let paused = spec.paused;

        if let Some(recorder) = recorder {
            // Before the session's first event, and after the check above,
            // so a start that lost a race never replaces the winner's.
            let mut recorders = self.recorders.lock().unwrap();
            recorders.retain(|_, recorder| recorder.strong_count() > 0);
            recorders.insert(session_id.to_string(), Arc::downgrade(recorder));
            drop(recorders);
            // The session can run without this, as it can when a save fails.
            if let Err(e) = recorder.catch_up() {
                eprintln!("[automatic] could not read agent session {} before it started: {}", session_id, e);
            }
        }

        let session_id = session_id.to_string();
        let (commands, receiver) = mpsc::channel(COMMAND_QUEUE);
        let (ended_tx, ended) = watch::channel(false);
        live.insert(
            session_id.clone(),
            SessionHandle {
                kind,
                commands,
                pid,
                activity: Activity::new(&now()).starting_paused(paused),
                ended,
            },
        );
        drop(live);

        let stderr_tail = Arc::new(Mutex::new(VecDeque::new()));
        let stderr_task = tokio::spawn(collect_stderr(stderr, Arc::clone(&stderr_tail), kind));

        let sessions = Arc::clone(&self.sessions);
        let shutting_down = Arc::clone(&self.shutting_down);
        let id = session_id.clone();
        tokio::spawn(async move {
            let emit_sink = Arc::clone(&sink);
            let emit_id = id.clone();
            let tracked = Arc::clone(&sessions);
            // The activity changes before the GUI hears of the event, so a
            // list read on that event already shows the new state.
            let emit = move |event: SessionEvent| {
                let attention = tracked
                    .lock()
                    .unwrap()
                    .get_mut(&emit_id)
                    .and_then(|handle| handle.activity.apply(&event, &now()));
                emit_sink(&emit_id, event);
                if let Some(attention) = attention {
                    on_attention(&emit_id, attention);
                }
            };
            let session = run_session(protocol, stdout, stdin, receiver, emit, paused);
            // The CLI can exit while a process it started still holds its
            // output open, so its exit ends the session too.
            let end = tokio::select! {
                end = session => end,
                _ = child.wait() => SessionEnd::OutputClosed,
            };
            // When the app is quitting it signalled the CLI. Record nothing
            // then, so the record stays live and the transcript does not
            // say the session ended.
            let quitting = || shutting_down.load(Ordering::SeqCst);
            if let SessionEnd::Failed(message) = &end {
                if !quitting() {
                    sink(&id, SessionEvent::Error { message: message.clone() });
                }
            }
            // The session has dropped the CLI's stdin, so a CLI waiting for
            // input sees end of file and exits by itself.
            let code = wait_or_terminate(&mut child, pid).await;
            remove_instructions();
            if quitting() {
                sessions.lock().unwrap().remove(&id);
                return;
            }
            // Let the last stderr lines arrive before reading the tail. A
            // leftover process can hold stderr open, hence the timeout.
            let _ = tokio::time::timeout(STDERR_DRAIN, stderr_task).await;
            // After a requested stop a non-zero exit is expected (Claude
            // exits 1 when its input closes mid-session), so only report
            // the CLI's last error line when it ended by itself.
            if end != SessionEnd::Stopped && code.is_some_and(|c| c != 0) {
                if let Some(line) = stderr_tail.lock().unwrap().back().cloned() {
                    sink(&id, SessionEvent::Error { message: line });
                }
            }
            sessions.lock().unwrap().remove(&id);
            let requested = end == SessionEnd::Stopped;
            sink(&id, SessionEvent::Exited { code, requested });
            // Nobody may be waiting, so a send with no receiver is fine.
            let _ = ended_tx.send(true);
        });

        Ok(())
    }

    /// Run `f` with the live sessions locked, passing it a check for
    /// whether a session id is running. A start writes its files and
    /// registers its id under this lock, so a check and an action in `f`
    /// cannot interleave with a start. Keep `f` short: starts wait for it.
    pub fn while_locked<R>(&self, f: impl FnOnce(&dyn Fn(&str) -> bool) -> R) -> R {
        let live = self.sessions.lock().unwrap();
        f(&|id: &str| live.contains_key(id))
    }

    pub fn is_running(&self, session_id: &str) -> bool {
        self.sessions.lock().unwrap().contains_key(session_id)
    }

    /// The ids of the running sessions.
    pub fn running(&self) -> Vec<String> {
        self.sessions.lock().unwrap().keys().cloned().collect()
    }

    /// What each running session is doing, by session id.
    pub fn activities(&self) -> HashMap<String, LiveActivity> {
        let now = now();
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .map(|(id, handle)| {
                let activity = LiveActivity {
                    state: handle.activity.state(),
                    since: handle.activity.since().to_string(),
                    background_tasks: handle.activity.background_tasks(),
                    awaited_background_tasks: handle.activity.awaited_background_tasks(&now),
                    background_task_descriptions: handle.activity.background_task_descriptions(),
                    retry_pending: handle.activity.retry_pending(),
                    turn_active: handle.activity.turn_active(),
                    running_subagents: handle.activity.running_subagents(),
                };
                (id.clone(), activity)
            })
            .collect()
    }

    /// What session `session_id`'s agent has open, or `None` when it is not
    /// running.
    pub fn open_work(&self, session_id: &str) -> Option<OpenWork> {
        self.sessions.lock().unwrap().get(session_id).map(|handle| OpenWork {
            state: handle.activity.agent_state(),
            turn_active: handle.activity.turn_active(),
            retry_pending: handle.activity.retry_pending(),
            tasks: handle.activity.background_task_ids(),
            subagents: handle.activity.running_subagents().into_iter().collect(),
        })
    }

    /// Whether session `session_id` runs with a background task open.
    pub fn has_background_tasks(&self, session_id: &str) -> bool {
        self.sessions.lock().unwrap().get(session_id).is_some_and(|h| h.activity.background_tasks() > 0)
    }

    /// Whether session `session_id` has work a pause can stop (see
    /// [`Activity::has_work`]). `None` when it is not running.
    pub fn has_work(&self, session_id: &str) -> Option<bool> {
        self.sessions.lock().unwrap().get(session_id).map(|h| h.activity.has_work())
    }

    /// Queue `command` for a session.
    pub fn send(&self, session_id: &str, command: SessionCommand) -> Result<(), String> {
        let sessions = self.sessions.lock().unwrap();
        let handle = sessions
            .get(session_id)
            .ok_or_else(|| format!("No running session '{}'", session_id))?;
        handle
            .commands
            .try_send(command)
            .map_err(|e| format!("The session could not take the command: {}", e))
    }

    /// Stop a session and wait until it has ended and its `Exited` event
    /// went out. A session that is not running counts as ended. Fails when
    /// it has not ended within `limit`.
    pub async fn stop_and_wait(&self, session_id: &str, limit: Duration) -> Result<(), String> {
        let mut ended = {
            let sessions = self.sessions.lock().unwrap();
            let Some(handle) = sessions.get(session_id) else {
                return Ok(());
            };
            match handle.commands.try_send(SessionCommand::Stop) {
                // A closed queue means the session already stopped reading
                // commands and is shutting down, for example after an
                // earlier stop. It stays listed until its CLI has exited,
                // so wait for that like any other stop.
                Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
                Err(e) => return Err(format!("The session could not take the command: {}", e)),
            }
            handle.ended.clone()
        };
        wait_for_end(&mut ended, limit).await
    }

    /// Give a running session a new title through its own recorder, so the
    /// record it holds and writes back keeps the title. Returns `Ok(true)`
    /// once the session recorded it. Returns `Ok(false)` when no session is
    /// running, after waiting for one that was ending to finish its last
    /// record write; the caller then saves the record itself.
    pub async fn rename(&self, session_id: &str, title: &str, limit: Duration) -> Result<bool, String> {
        let title = title.to_string();
        self.record_in_session(session_id, move |reply| SessionCommand::Rename { title, reply }, limit)
            .await
    }

    /// Store a detected work state through a running session's recorder, as
    /// [`SessionRegistry::rename`] does for the title. Same return values.
    pub async fn set_work_state(
        &self,
        session_id: &str,
        state: NextStepState,
        limit: Duration,
    ) -> Result<bool, String> {
        self.record_in_session(session_id, move |reply| SessionCommand::WorkState { state, reply }, limit)
            .await
    }

    /// Store the user's complete mark through a running session's recorder,
    /// as [`SessionRegistry::rename`] does for the title. Same return values.
    pub async fn set_complete(
        &self,
        session_id: &str,
        complete: Option<bool>,
        limit: Duration,
    ) -> Result<bool, String> {
        self.record_in_session(session_id, move |reply| SessionCommand::Complete { complete, reply }, limit)
            .await
    }

    /// Record `event`, which Automatic made, through a running session, so
    /// its activity and the user's notification follow from it. Same return
    /// values as [`SessionRegistry::rename`].
    pub async fn record_event(&self, session_id: &str, event: SessionEvent, limit: Duration) -> Result<bool, String> {
        self.record_in_session(session_id, move |reply| SessionCommand::Record { event, reply }, limit)
            .await
    }

    /// Tell a session that just resumed which requests its
    /// transcript still holds open, so it shows as waiting for the user.
    pub fn restore_session_requests(&self, session_id: &str, open: OpenRequests) {
        if let Some(handle) = self.sessions.lock().unwrap().get_mut(session_id) {
            handle.activity = handle.activity.clone().with_open_requests(open);
        }
    }

    /// Send a command that changes what a running session records, and wait
    /// until the session has recorded it. `command` builds the command from
    /// the reply channel. Returns `Ok(false)` when no session is running.
    async fn record_in_session(
        &self,
        session_id: &str,
        command: impl FnOnce(oneshot::Sender<()>) -> SessionCommand,
        limit: Duration,
    ) -> Result<bool, String> {
        let (reply, taken) = oneshot::channel();
        let mut ended = {
            let sessions = self.sessions.lock().unwrap();
            let Some(handle) = sessions.get(session_id) else {
                return Ok(false);
            };
            match handle.commands.try_send(command(reply)) {
                // A closed queue means the session is shutting down. Wait
                // for it to end, then the caller saves the record.
                Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
                Err(e) => return Err(format!("The session could not take the command: {}", e)),
            }
            handle.ended.clone()
        };
        match tokio::time::timeout(limit, taken).await {
            Ok(Ok(())) => Ok(true),
            // The reply was dropped: the session ended before it read the
            // command. Its last write used the old record, so wait for it.
            Ok(Err(_)) => wait_for_end(&mut ended, limit).await.map(|()| false),
            Err(_) => Err("The session did not take the change in time".into()),
        }
    }

    /// The agents with a running session that is in a turn now: working,
    /// asking a question or waiting for an approval. A session that waits
    /// for the user's next message is not busy. Used to hold back a CLI
    /// update until its sessions are between turns.
    pub fn busy_kinds(&self) -> HashSet<AgentKind> {
        self.sessions
            .lock()
            .unwrap()
            .values()
            .filter(|handle| handle.activity.state() != SessionActivity::Waiting)
            .map(|handle| handle.kind)
            .collect()
    }

    /// The state of one running session, or `None` when it is not running.
    pub fn activity(&self, session_id: &str) -> Option<SessionActivity> {
        self.sessions.lock().unwrap().get(session_id).map(|h| h.activity.state())
    }

    /// What one running session's agent is doing, leaving out the session
    /// requests that wait for the user, or `None` when it is not running.
    /// Those requests are Automatic's, so the CLI can stop while they wait.
    pub fn agent_activity(&self, session_id: &str) -> Option<SessionActivity> {
        self.sessions.lock().unwrap().get(session_id).map(|h| h.activity.agent_state())
    }

    /// Whether the app is quitting, so that sessions end without having
    /// been stopped by anybody.
    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// Signal every session's process group. For app exit, where there is
    /// no time to close sessions one by one. The sessions stay live in
    /// their records, so the next start resumes them.
    pub fn terminate_all(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        for handle in self.sessions.lock().unwrap().values() {
            if let Some(pid) = handle.pid {
                launch::terminate_group(pid);
            }
        }
    }
}

/// Wait until a session's task has finished. A dropped `ended` sender
/// means the task is gone, which is also an end.
async fn wait_for_end(ended: &mut watch::Receiver<bool>, limit: Duration) -> Result<(), String> {
    match tokio::time::timeout(limit, ended.wait_for(|done| *done)).await {
        Ok(_) => Ok(()),
        Err(_) => Err("The agent did not stop in time".into()),
    }
}

impl AgentProtocol for Box<dyn AgentProtocol> {
    fn start(&mut self) -> super::session::Step {
        (**self).start()
    }
    fn prompt(
        &mut self,
        text: &str,
        attachments: &[super::attachments::Attachment],
    ) -> Result<super::session::Step, String> {
        (**self).prompt(text, attachments)
    }
    fn cancel(&mut self) -> super::session::Step {
        (**self).cancel()
    }
    fn respond_permission(&mut self, request_id: &str, option_id: &str) -> Result<super::session::Step, String> {
        (**self).respond_permission(request_id, option_id)
    }
    fn answer_question(
        &mut self,
        request_id: &str,
        answers: Option<super::events::Answers>,
    ) -> Result<super::session::Step, String> {
        (**self).answer_question(request_id, answers)
    }
    fn set_mode(&mut self, mode: PermissionMode) -> super::session::Step {
        (**self).set_mode(mode)
    }
    fn set_choice(&mut self, choice: ModelChoice) -> Result<super::session::Step, String> {
        (**self).set_choice(choice)
    }
    fn compact(&mut self) -> Result<super::session::Step, String> {
        (**self).compact()
    }
    fn on_message(&mut self, message: &serde_json::Value) -> super::session::Step {
        (**self).on_message(message)
    }
    fn take_fatal(&mut self) -> Option<String> {
        (**self).take_fatal()
    }
}

/// Wait for the CLI to exit, then signal its group so children such as MCP
/// servers end too. A CLI that does not exit in time is killed.
async fn wait_or_terminate(child: &mut tokio::process::Child, pid: Option<u32>) -> Option<i32> {
    let status = match tokio::time::timeout(EXIT_GRACE, child.wait()).await {
        Ok(status) => status.ok(),
        Err(_) => {
            if let Some(pid) = pid {
                launch::terminate_group(pid);
            }
            match tokio::time::timeout(EXIT_GRACE, child.wait()).await {
                Ok(status) => status.ok(),
                Err(_) => {
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            }
        }
    };
    // The CLI has exited; anything left in its group is an orphan.
    if let Some(pid) = pid {
        launch::terminate_group(pid);
    }
    status.and_then(|s| s.code())
}

/// Log the CLI's stderr and keep the last lines for error messages.
async fn collect_stderr(
    stderr: tokio::process::ChildStderr,
    tail: Arc<Mutex<VecDeque<String>>>,
    kind: AgentKind,
) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        eprintln!("[automatic] {} stderr: {}", kind.id(), line);
        let mut tail = tail.lock().unwrap();
        if tail.len() == STDERR_TAIL {
            tail.pop_front();
        }
        tail.push_back(line);
    }
}

#[cfg(test)]
mod tests {
    /// Session ids are UUIDs: the attachments folder is named after one.
    const S1: &str = "6f0c1e3a-2b4d-4c8e-9a7b-1d2e3f405162";
    use super::*;

    fn resumed_after_restart() -> SessionEvent {
        SessionEvent::ResumedAfterRestart { interrupted_turn: true }
    }

    #[test]
    fn only_one_exclusive_start_of_a_session_is_marked_at_a_time() {
        let registry = SessionRegistry::default();
        let first = registry.try_mark_starting("a");
        assert!(first.is_some() && registry.is_in_use("a"));
        assert!(registry.try_mark_starting("a").is_none());
        assert!(registry.try_mark_starting("b").is_some());
        drop(first);
        assert!(registry.try_mark_starting("a").is_some());
    }

    #[test]
    fn a_session_is_in_use_until_its_last_start_is_done() {
        let registry = SessionRegistry::default();
        let first = registry.mark_starting("a");
        let second = registry.clone().mark_starting("a");
        assert!(registry.is_in_use("a") && !registry.is_in_use("b") && !registry.is_running("a"));
        drop(first);
        assert!(registry.is_in_use("a"));
        drop(second);
        assert!(!registry.is_in_use("a"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_chat_read_while_its_session_runs_gets_every_later_event() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().join("transcripts"));
        let record = crate::agent_sessions::transcript::SessionRecord::new(
            S1, AgentKind::Claude, "p", "/tmp", &ModelChoice::default(), PermissionMode::Ask, "2026-12-24T00:00:00Z",
        );
        store.save_record(&record).unwrap();
        let registry = SessionRegistry::default();
        // The first run, then a resume, whose recorder takes the place of the first.
        for _ in 0..2 {
            let recorder = Arc::new(Recorder::new(store.clone(), record.clone(), store.last_seq(S1).unwrap()));
            let emitted = Arc::new(Mutex::new(Vec::new()));
            let numbers = Arc::clone(&emitted);
            let sink = recording_sink(Arc::clone(&recorder), Arc::new(move |_: &str, seq, _| numbers.lock().unwrap().push(seq)));
            // Written between the numbering and the start.
            let before = store.last_seq(S1).unwrap() + 1;
            store.append_event(S1, &SavedEvent { seq: before, event: resumed_after_restart() }).unwrap();
            registry.start_recorded(AgentKind::Claude, &cat_spec(dir.path()), S1, &recorder, Arc::clone(&sink), quiet()).unwrap();
            sink(S1, SessionEvent::TurnStarted);
            assert!(emitted.lock().unwrap().iter().all(|seq| *seq > before));
            // A start that lost the race changes nothing.
            let loser = Arc::new(Recorder::new(store.clone(), record.clone(), 0));
            registry.start_recorded(AgentKind::Claude, &cat_spec(dir.path()), S1, &loser, Arc::clone(&sink), quiet()).unwrap_err();
            assert!(Arc::ptr_eq(&registry.recorder(S1).unwrap(), &recorder));
            // A second copy of the app writes to the same file.
            for _ in 0..3 {
                store.append_event(S1, &SavedEvent { seq: store.last_seq(S1).unwrap() + 1, event: resumed_after_restart() }).unwrap();
            }
            let shown = registry.read_events(&store, S1).unwrap().last().unwrap().seq;
            sink(S1, SessionEvent::TurnStarted);
            assert_eq!(emitted.lock().unwrap().last(), Some(&(shown + 1)));
            registry.stop_and_wait(S1, Duration::from_secs(20)).await.unwrap();
            drop((sink, recorder));
        }
        for _ in 0..200 {
            if registry.recorder(S1).is_none() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(registry.recorder(S1).is_none(), "an ended session is read from its file");
        assert_eq!(registry.read_events(&store, S1).unwrap(), store.read_events(S1).unwrap());
    }

    #[test]
    fn events_from_several_threads_are_sent_in_the_order_of_their_numbers() {
        let dir = tempfile::tempdir().unwrap();
        let store = TranscriptStore::at(dir.path().to_path_buf());
        let record = crate::agent_sessions::transcript::SessionRecord::new(
            S1, AgentKind::Claude, "p", "/tmp", &ModelChoice::default(), PermissionMode::Ask, "2026-12-24T00:00:00Z",
        );
        let emitted = Arc::new(Mutex::new(Vec::new()));
        let numbers = Arc::clone(&emitted);
        let emit: Emit = Arc::new(move |_: &str, seq, _| {
            // Time for another thread to get in between, if it could.
            std::thread::sleep(Duration::from_micros(200 * (seq % 3)));
            numbers.lock().unwrap().push(seq);
        });
        let sink = recording_sink(Arc::new(Recorder::new(store, record, 0)), emit);
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| (0..25).for_each(|_| sink(S1, SessionEvent::TurnStarted)));
            }
        });
        assert_eq!(*emitted.lock().unwrap(), (1..=100).collect::<Vec<u64>>());
    }

    #[test]
    fn an_untrusted_folder_is_refused_before_anything_runs() {
        let project = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let trust = TrustStore::at(data.path().join("trusted-folders.json"));
        let err = prepare_launch(AgentKind::Claude, None, project.path(), &trust, None, &ModelChoice::default(), PermissionMode::Ask, &SessionFacts::default()).unwrap_err();
        assert!(err.contains("Trust the folder"), "{}", err);
    }

    #[test]
    fn a_cursor_session_needs_trust_given_with_cursor_settings_shown() {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join(".git")).unwrap();
        std::fs::create_dir_all(project.path().join(".cursor")).unwrap();
        std::fs::write(project.path().join(".cursor/hooks.json"), r#"{"hooks":{}}"#).unwrap();
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("trusted-folders.json");
        let key = std::fs::canonicalize(project.path()).unwrap().to_string_lossy().into_owned();
        // A record from before Cursor's files were scanned.
        std::fs::write(&path, serde_json::json!({ "folders": { key: "2026-01-01T00:00:00Z" } }).to_string()).unwrap();
        let trust = TrustStore::at(path);
        let err = prepare_launch(AgentKind::Cursor, None, project.path(), &trust, None, &ModelChoice::default(), PermissionMode::AcceptEdits, &SessionFacts::default()).unwrap_err();
        assert!(err.contains("start a new Cursor session") && err.contains("from New session"), "{}", err);
    }

    #[tokio::test]
    async fn a_running_session_cannot_be_started_twice() {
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
            plan: None,
            instructions: String::new(),
            acp_mcp_servers: Default::default(),
            auto_allow_servers: Vec::new(),
            paused: false,
        };
        let sink: EventSink = Arc::new(|_: &str, _: SessionEvent| {});
        let registry = SessionRegistry::default();
        registry.start(AgentKind::Claude, &spec, S1, Arc::clone(&sink), quiet()).unwrap();

        let err = registry.start(AgentKind::Claude, &spec, S1, sink, quiet()).unwrap_err();
        assert!(err.contains("already running"), "{}", err);
        assert_eq!(registry.running(), vec![S1.to_string()]);
        registry.send(S1, SessionCommand::Stop).unwrap();
    }

    /// An attention sink for tests that do not check notifications.
    fn quiet() -> AttentionSink {
        Arc::new(|_: &str, _: Attention| {})
    }

    fn cat_spec(dir: &Path) -> LaunchSpec {
        LaunchSpec {
            program: "/bin/cat".into(),
            args: Vec::new(),
            cwd: dir.to_path_buf(),
            removed_env: &[],
            resume: None,
            choice: ModelChoice::default(),
            mode: PermissionMode::Ask,
            extra_env: Vec::new(),
            plan: None,
            instructions: String::new(),
            acp_mcp_servers: Default::default(),
            auto_allow_servers: Vec::new(),
            paused: false,
        }
    }

    /// Starts `cat` as session S1 and returns the events it sends.
    fn start_cat(registry: &SessionRegistry, dir: &Path) -> Arc<Mutex<Vec<SessionEvent>>> {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let sink: EventSink = Arc::new(move |_: &str, event: SessionEvent| seen.lock().unwrap().push(event));
        registry.start(AgentKind::Claude, &cat_spec(dir), S1, sink, quiet()).unwrap();
        events
    }

    #[tokio::test]
    async fn a_session_launched_paused_refuses_its_orchestrator() {
        use crate::agent_sessions::events::PromptOrigin;
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let spec = LaunchSpec { paused: true, ..cat_spec(dir.path()) };
        registry.start(AgentKind::Claude, &spec, S1, Arc::new(|_: &str, _: SessionEvent| {}), quiet()).unwrap();
        let (reply, answer) = tokio::sync::oneshot::channel();
        let origin = Some(PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() });
        registry.send(S1, SessionCommand::Prompt { text: "go on".into(), attachments: Vec::new(), reply: Some(reply), origin }).unwrap();
        assert!(answer.await.unwrap().unwrap_err().contains("paused"));
        registry.send(S1, SessionCommand::Stop).unwrap();
    }

    async fn wait_until_gone(registry: &SessionRegistry) {
        for _ in 0..200 {
            if !registry.is_running(S1) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the session did not end");
    }

    /// The session leaves the registry just before `Exited` goes out, so
    /// a test of the exit waits for the event itself.
    async fn wait_for_exit(events: &Mutex<Vec<SessionEvent>>) {
        for _ in 0..200 {
            if events.lock().unwrap().iter().any(|e| matches!(e, SessionEvent::Exited { .. })) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the session recorded no exit");
    }

    #[tokio::test]
    async fn a_running_session_records_a_rename_and_keeps_running() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let events = start_cat(&registry, dir.path());
        let taken = registry.rename(S1, "Fix the build", Duration::from_secs(5)).await.unwrap();
        assert!(taken);
        assert!(registry.is_running(S1));
        assert!(events
            .lock()
            .unwrap()
            .contains(&SessionEvent::Renamed { title: "Fix the build".into() }));
        registry.send(S1, SessionCommand::Stop).unwrap();
        wait_for_exit(&events).await;
    }

    #[tokio::test]
    async fn a_running_session_records_a_work_state_and_a_complete_mark_and_keeps_running() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let events = start_cat(&registry, dir.path());
        assert!(registry.set_work_state(S1, NextStepState::Merged, Duration::from_secs(5)).await.unwrap());
        assert!(registry.set_complete(S1, Some(true), Duration::from_secs(5)).await.unwrap());
        assert!(registry.is_running(S1));
        let recorded = events.lock().unwrap().clone();
        assert!(recorded.contains(&SessionEvent::WorkStateChanged { state: NextStepState::Merged }));
        assert!(recorded.contains(&SessionEvent::CompleteMarked { complete: Some(true) }));
        registry.send(S1, SessionCommand::Stop).unwrap();
        wait_for_exit(&events).await;
    }

    #[tokio::test]
    async fn recording_a_work_state_for_a_session_that_is_not_running_leaves_the_save_to_the_caller() {
        let registry = SessionRegistry::default();
        assert!(!registry.set_work_state(S1, NextStepState::Finished, Duration::from_secs(1)).await.unwrap());
        assert!(!registry.set_complete(S1, None, Duration::from_secs(1)).await.unwrap());
    }

    #[tokio::test]
    async fn renaming_a_session_that_is_not_running_leaves_the_save_to_the_caller() {
        let registry = SessionRegistry::default();
        assert!(!registry.rename(S1, "Fix the build", Duration::from_secs(1)).await.unwrap());
    }

    #[tokio::test]
    async fn a_stopped_session_records_its_exit() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let events = start_cat(&registry, dir.path());
        registry.send(S1, SessionCommand::Stop).unwrap();
        wait_for_exit(&events).await;
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, SessionEvent::Exited { requested: true, .. })));
    }

    #[tokio::test]
    async fn a_cli_that_ends_by_itself_records_an_exit_nobody_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let sink: EventSink = Arc::new(move |_: &str, event: SessionEvent| seen.lock().unwrap().push(event));
        // `true` exits at once, as a CLI that crashed or quit would.
        let spec = LaunchSpec { program: "/usr/bin/true".into(), ..cat_spec(dir.path()) };
        registry.start(AgentKind::Claude, &spec, S1, sink, quiet()).unwrap();
        wait_for_exit(&events).await;
        let events = events.lock().unwrap();
        assert!(
            events.iter().any(|e| matches!(e, SessionEvent::Exited { requested: false, .. })),
            "events: {:?}",
            *events
        );
    }

    #[tokio::test]
    async fn an_app_exit_records_no_exit_so_the_session_stays_live() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let events = start_cat(&registry, dir.path());
        registry.terminate_all();
        wait_until_gone(&registry).await;
        let events = events.lock().unwrap();
        assert!(
            !events.iter().any(|e| matches!(e, SessionEvent::Exited { .. } | SessionEvent::Error { .. })),
            "events: {:?}",
            *events
        );
    }

    #[tokio::test]
    async fn stop_and_wait_returns_once_the_exit_went_out() {
        let dir = tempfile::tempdir().unwrap();
        let registry = SessionRegistry::default();
        let events = start_cat(&registry, dir.path());
        registry.stop_and_wait(S1, Duration::from_secs(10)).await.unwrap();
        assert!(!registry.is_running(S1));
        assert!(matches!(events.lock().unwrap().last(), Some(SessionEvent::Exited { .. })));
        // Not running any more: nothing to wait for.
        registry.stop_and_wait(S1, Duration::from_secs(1)).await.unwrap();
    }

    /// A session that already took a stop no longer reads commands, but
    /// stays listed until its CLI exits. A second stop in that gap, such as
    /// a second Archive click, waits for the end instead of failing.
    #[tokio::test]
    async fn stop_and_wait_waits_for_a_session_that_is_already_stopping() {
        let registry = SessionRegistry::default();
        let (commands, receiver) = mpsc::channel(COMMAND_QUEUE);
        drop(receiver);
        let (ended_tx, ended) = watch::channel(false);
        registry.sessions.lock().unwrap().insert(
            S1.to_string(),
            SessionHandle { kind: AgentKind::Claude, commands, pid: None, activity: Activity::new(&now()), ended },
        );
        let sessions = Arc::clone(&registry.sessions);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            sessions.lock().unwrap().remove(S1);
            let _ = ended_tx.send(true);
        });
        registry.stop_and_wait(S1, Duration::from_secs(5)).await.unwrap();
        assert!(!registry.is_running(S1));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_launch_on_a_plan_removed_since_it_was_prepared_never_starts() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().unwrap();
        let work = setup::add_plan(AgentKind::Claude, "Work").unwrap();
        let spec = cat_spec(dir.path()).with_plan(AgentKind::Claude, Some(&work));
        setup::remove_plan(AgentKind::Claude, &work.id, true, |_| false).unwrap();
        let registry = SessionRegistry::default();
        let err = registry.start(AgentKind::Claude, &spec, S1, Arc::new(|_: &str, _: SessionEvent| {}), quiet()).unwrap_err();
        assert!(err.contains("was removed"), "{}", err);
        assert!(!registry.is_running(S1));
        assert!(!Path::new(&work.home).exists(), "the CLI never made the folder again");
    }

    #[cfg(unix)]
    #[test]
    fn prepare_launch_points_the_cli_at_the_plan_and_refuses_a_removed_one() {
        let _home = crate::core::temp_test_home();
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let trust = TrustStore::at(data.path().join("trusted-folders.json"));
        let fingerprint = trust.folder_trust(project.path()).unwrap().fingerprint;
        trust.trust(project.path(), &fingerprint).unwrap();
        for kind in AgentKind::ALL.into_iter().filter(|k| k.has_plans()) {
            let program = setup::test_cli::stub(bin.path(), kind);
            setup::save_cli_location(kind, Some(program.to_string_lossy().into_owned())).unwrap();
            let work = setup::add_plan(kind, "Work").unwrap();
            let name = setup::plan_env_name(kind).unwrap();
            let spec = prepare_launch(kind, Some(&work.id), project.path(), &trust, None, &ModelChoice::default(), PermissionMode::Ask, &SessionFacts::default()).unwrap();
            assert_eq!(spec.extra_env, vec![(name.to_string(), launch::EnvValue(work.home.clone()))]);
            assert_eq!(spec.plan.as_ref(), Some(&work));
            let default = prepare_launch(kind, None, project.path(), &trust, None, &ModelChoice::default(), PermissionMode::Ask, &SessionFacts::default()).unwrap();
            assert!(default.extra_env.is_empty() && default.plan.is_none());
            assert!(!default.args.iter().any(|a| a == "--settings"), "the Default plan gets no layer");
            match kind {
                AgentKind::Claude => {
                    let layer = Path::new(&work.home).join("automatic-default-settings.json").to_string_lossy().into_owned();
                    let has_layer = |args: &[String]| args.windows(2).any(|w| w[0] == "--settings" && w[1] == layer);
                    assert!(has_layer(&spec.args), "{:?}", spec.args);
                    let resume = "0b6e4b9e-2f4c-4a8e-9a57-3f1f2d1c7b10";
                    let resumed = prepare_launch(kind, Some(&work.id), project.path(), &trust, Some(resume), &ModelChoice::default(), PermissionMode::Ask, &SessionFacts::default()).unwrap();
                    assert!(has_layer(&resumed.args), "a resume gets the layer too: {:?}", resumed.args);
                }
                AgentKind::Cursor => unreachable!("Cursor has no plans"),
                AgentKind::Codex => {
                    // The default hooks reach the plan before the launch.
                    let default_home = crate::sync::plan_homes::codex_default_home().unwrap();
                    std::fs::create_dir_all(&default_home).unwrap();
                    std::fs::write(default_home.join("hooks.json"), "{\"default\":true}").unwrap();
                    prepare_launch(kind, Some(&work.id), project.path(), &trust, None, &ModelChoice::default(), PermissionMode::Ask, &SessionFacts::default()).unwrap();
                    assert_eq!(std::fs::read_to_string(Path::new(&work.home).join("hooks.json")).unwrap(), "{\"default\":true}");
                    assert!(!spec.args.iter().any(|a| a == "--settings"));
                }
            }
            setup::remove_plan(kind, &work.id, false, |_| false).unwrap();
            let err = prepare_launch(kind, Some(&work.id), project.path(), &trust, None, &ModelChoice::default(), PermissionMode::Ask, &SessionFacts::default()).unwrap_err();
            assert!(err.contains("was removed"), "{}", err);
        }
    }
}
