//! Commands for the user's queues, the three queue tools' answers, and the
//! walk that gives sessions their turns.
//!
//! The rules are in [`crate::agent_sessions::queues`]. [`Desk`] applies them
//! to the saved file and to what the sessions do now. Everything that may
//! free a slot, or make a session ready for one, ends in [`Desk::pass`]: it
//! closes the runs that are over, drops the requests that no longer stand,
//! gives the turns that are due and saves. Passes take turns on the store's
//! lock, so one slot is never given twice. The messages go out after that,
//! with no lock held.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::agent_sessions::{announce_sessions_changed, blocking, send_automatic_text};
use super::orchestrators::{expand_scope, scope_label, scope_project};
use crate::agent_sessions::activity::SessionActivity;
use crate::agent_sessions::events::{PromptOrigin, SessionEvent, SubagentStatus};
use crate::agent_sessions::instructions::QueueFact;
use crate::agent_sessions::queues::{
    agent_line, deleted_text, finished_text, list_text, must_wait_text, named, next_turns, not_covered_text, release, start_now_text,
    turn_message, FinishTurnParams, ListedDetails, ListedRequest, Queue, QueueCall, QueueSettings, QueueStore, QueuesEdit, QueuesFile,
    RequestTurnParams, RunCheck, RunTrack, SessionBlock, TurnRequest, Turns, WaitReason, COMMANDS_CHARS, NOTE_CHARS, TITLE_CHARS,
};
use crate::agent_sessions::registry::{OpenWork, SessionRegistry};
use crate::agent_sessions::transcript::TranscriptStore;
use crate::agent_sessions::AgentKind;
use crate::orchestrators::control::ScopeProject;
use crate::orchestrators::record::Scope;

/// The event that tells the windows a queue changed. It has no payload.
const QUEUES_CHANGED: &str = "queues-changed";

/// How long after the end of a turn its run counts as over. A retry of a
/// failed turn is announced after the end, and a message sent during a turn
/// can end it and start the next.
const GRACE: Duration = Duration::from_secs(5);

/// How long a session whose agent ended by itself keeps its place.
const COMES_BACK: Duration = Duration::from_secs(5);

/// How long a session is passed over after a turn message to it failed.
const AFTER_FAILED_MESSAGE: Duration = Duration::from_secs(60);

/// How often one session may call `list_queues` and `request_turn` in an
/// hour. `finish_turn` is not limited, since it frees a slot for others.
const CALLS_PER_HOUR: usize = 60;
const HOUR: Duration = Duration::from_secs(60 * 60);

const AT_ONCE: Duration = Duration::ZERO;

// ── What the desk reads ──────────────────────────────────────────────────

/// A saved session that is not archived, as a queue sees it.
#[derive(Debug, Clone)]
struct Holder {
    title: Option<String>,
    /// Its project's key and name.
    project: String,
    project_name: String,
    agent: AgentKind,
    paused: bool,
    on_hold: bool,
    /// What its agent has open. `None` when it is not running.
    work: Option<OpenWork>,
}

/// The sessions, projects and settings. Apart from [`Desk`], so tests can
/// put in their own. Every method blocks.
trait QueueHost: Send + Sync + 'static {
    /// Whether the user has agent sessions turned on.
    fn enabled(&self) -> Result<bool, String>;
    /// Session `id`, or `None` when it was deleted or archived.
    fn session(&self, id: &str) -> Result<Option<Holder>, String>;
    /// The registered projects `scope` covers.
    fn covered(&self, scope: &Scope) -> Result<Vec<ScopeProject>, String>;
}

/// The app's own sessions.
struct AppHost {
    app: AppHandle,
}

impl QueueHost for AppHost {
    fn enabled(&self) -> Result<bool, String> {
        Ok(crate::core::read_settings()?.agent_sessions_enabled)
    }

    fn session(&self, id: &str) -> Result<Option<Holder>, String> {
        let sessions = self.app.state::<SessionRegistry>();
        // Every session ends then, and none of them has left its queue.
        if sessions.is_shutting_down() {
            return Err("Automatic is quitting".into());
        }
        let Some(record) = TranscriptStore::default_location()?.find_record(id)?.filter(|r| !r.archived) else {
            return Ok(None);
        };
        let project = scope_project(&record.project)?;
        let (key, name) = project.map_or_else(|| (record.project.clone(), record.project.clone()), |p| (p.key, p.name));
        Ok(Some(Holder {
            title: record.title,
            project: key,
            project_name: name,
            agent: record.agent,
            paused: record.paused,
            on_hold: record.on_hold,
            work: sessions.open_work(id),
        }))
    }

    fn covered(&self, scope: &Scope) -> Result<Vec<ScopeProject>, String> {
        expand_scope(scope)
    }
}

/// Why the session cannot take a turn now. A subagent that runs on after
/// its turn is no reason. Pure.
fn block_of(holder: &Holder) -> Option<SessionBlock> {
    if holder.on_hold {
        return Some(SessionBlock::OnHold);
    }
    if holder.paused {
        return Some(SessionBlock::Paused);
    }
    let Some(work) = &holder.work else { return Some(SessionBlock::Stopped) };
    match work.state {
        SessionActivity::Question => Some(SessionBlock::Question),
        SessionActivity::NeedsApproval => Some(SessionBlock::Approval),
        _ if work.turn_active => Some(SessionBlock::Busy),
        _ if work.retry_pending => Some(SessionBlock::Retrying),
        _ => None,
    }
}

/// What one pass read, before it decides anything.
struct Seen {
    enabled: bool,
    sessions: HashMap<String, Result<Option<Holder>, String>>,
    /// The keys of the projects each queue with a waiting request covers, by
    /// queue id. `None`: all projects.
    covered: HashMap<String, Result<Option<HashSet<String>>, String>>,
}

impl Seen {
    fn holder(&self, session: &str) -> Option<&Holder> {
        self.sessions.get(session)?.as_ref().ok()?.as_ref()
    }

    /// The session was deleted or archived.
    fn is_gone(&self, session: &str) -> bool {
        matches!(self.sessions.get(session), Some(Ok(None)))
    }

    fn unreadable(&self, session: &str) -> bool {
        matches!(self.sessions.get(session), Some(Err(_)))
    }
}

// ── What the desk remembers ──────────────────────────────────────────────

/// Whether turns are given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Gate {
    /// Agent sessions were off when the app started.
    #[default]
    Closed,
    /// The app is resuming the sessions of its last run.
    Resuming,
    Open,
}

/// A session whose agent ended.
#[derive(Debug, Clone, Copy)]
struct Ended {
    /// Automatic stopped it, so it will not come back by itself.
    requested: bool,
    /// When its waiting request goes, unless it runs again by then.
    due: Instant,
}

/// What is known only while the app runs.
#[derive(Debug, Clone, Default)]
struct Live {
    gate: Gate,
    /// By session, for each run.
    tracks: HashMap<String, RunTrack>,
    last_grant: u64,
    ended: HashMap<String, Ended>,
    /// The sessions a turn message failed for, and until when each is
    /// passed over.
    undelivered: HashMap<String, Instant>,
    /// The messages to sessions whose turn will not come, until each
    /// session can take one.
    gone: HashMap<String, String>,
    /// The sessions the desk follows. `None` before the first pass.
    holders: Option<HashSet<String>>,
    /// Why each waiting request waits, as the last pass found.
    shown: HashMap<String, WaitReason>,
    calls: HashMap<String, Vec<Instant>>,
}

/// Something a session did that can matter to a queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Signal {
    /// Its agent took a message about a queue.
    Taken,
    TurnStarted,
    TurnEnded,
    /// A subagent, a background task or a wait for a retry ended.
    WorkEnded,
    Exited { requested: bool },
    /// It may have become ready for a turn, or stopped being so.
    Other,
}

/// What `event` means for a queue. `None` for most events. Pure.
pub(super) fn signal_of(event: &SessionEvent) -> Option<Signal> {
    match event {
        SessionEvent::UserPrompt { origin: Some(PromptOrigin::Queue), .. } => Some(Signal::Taken),
        SessionEvent::TurnStarted => Some(Signal::TurnStarted),
        SessionEvent::TurnEnded { .. } => Some(Signal::TurnEnded),
        SessionEvent::SubagentUpdated { status, .. } if *status != SubagentStatus::Running => Some(Signal::WorkEnded),
        SessionEvent::BackgroundTasksChanged { .. } | SessionEvent::RetryCancelled => Some(Signal::WorkEnded),
        SessionEvent::Exited { requested, .. } => Some(Signal::Exited { requested: *requested }),
        SessionEvent::UserPrompt { .. }
        | SessionEvent::QuestionAsked { .. }
        | SessionEvent::PermissionRequested { .. }
        | SessionEvent::PermissionResolved { .. }
        | SessionEvent::RetryScheduled { .. }
        | SessionEvent::Started { .. }
        | SessionEvent::Resumed
        | SessionEvent::ResumedAfterRestart { .. } => Some(Signal::Other),
        _ => None,
    }
}

/// A turn message to send.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TurnToSend {
    session_id: String,
    grant: u64,
    text: String,
    origin: PromptOrigin,
}

/// What a pass leaves to do once the store is free again.
#[derive(Debug, Default)]
struct Pass {
    turns: Vec<TurnToSend>,
    /// Messages to sessions whose turn will not come, by session.
    notices: Vec<(String, String)>,
    saved: bool,
    /// The reasons the requests wait for changed.
    changed: bool,
    /// When to look again although nothing may have happened.
    again: Option<Duration>,
}

/// What a pass decided.
struct Decided {
    turns: Turns,
    told: HashMap<String, String>,
    open: bool,
    saved: bool,
}

/// Take out of `file` the runs that are over and the waiting requests that
/// no longer stand. Returns what to tell the sessions whose project a queue
/// stopped covering. A session that could not be read keeps what it has.
/// Pure.
fn drop_over(file: &mut QueuesFile, was: &Live, seen: &Seen, now: Instant) -> HashMap<String, String> {
    let mut told = HashMap::new();
    let QueuesFile { queues, requests, .. } = file;
    requests.retain(|request| {
        if request.runs() {
            return !run_is_over(request, was, seen, now);
        }
        let id = &request.session_id;
        let Some(queue) = queues.iter().find(|q| q.id == request.queue_id) else { return false };
        if seen.is_gone(id) {
            return false;
        }
        let Some(holder) = seen.holder(id) else { return true };
        if was.ended.get(id).is_some_and(|ended| ended.requested || (ended.due <= now && holder.work.is_none())) {
            return false;
        }
        let covered = match seen.covered.get(&queue.id) {
            Some(Ok(Some(keys))) => keys.contains(&holder.project),
            _ => true,
        };
        if !covered {
            told.insert(id.clone(), not_covered_text(&queue.settings.name));
        }
        covered
    });
    told
}

fn run_is_over(run: &TurnRequest, was: &Live, seen: &Seen, now: Instant) -> bool {
    let id = &run.session_id;
    let check = match (was.tracks.get(id), seen.holder(id).map(|h| h.work.as_ref())) {
        (None, _) => RunCheck::Restarted,
        (Some(_), _) if was.ended.contains_key(id) || seen.is_gone(id) => RunCheck::SessionOver,
        (Some(_), None) => return false,
        (Some(_), Some(None)) => RunCheck::SessionOver,
        (Some(track), Some(Some(work))) => RunCheck::Look { track, work, now },
    };
    release(check).is_some()
}

/// Why each waiting session cannot take a turn now. `asker` is in a turn,
/// in which its own tool call tells it to start, so being busy does not
/// hold it back. Pure.
fn blocks(file: &QueuesFile, was: &Live, seen: &Seen, asker: Option<&str>, now: Instant) -> HashMap<String, SessionBlock> {
    let block = |request: &TurnRequest| {
        let id = request.session_id.as_str();
        let Some(holder) = seen.holder(id) else { return Some(SessionBlock::Unreadable) };
        if matches!(seen.covered.get(&request.queue_id), Some(Err(_))) {
            return Some(SessionBlock::Unreadable);
        }
        if asker == Some(id) {
            return holder.paused.then_some(SessionBlock::Paused);
        }
        let failed = was.undelivered.get(id).is_some_and(|until| *until > now);
        block_of(holder).or(failed.then_some(SessionBlock::Undelivered))
    };
    file.waiting().filter_map(|request| Some((request.session_id.clone(), block(request)?))).collect()
}

// ── What the windows show ────────────────────────────────────────────────

/// Every queue, for the Queues area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuesOverview {
    heavy_limit: u32,
    queues: Vec<QueueView>,
}

/// One queue with its requests, the waiting ones in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueView {
    id: String,
    settings: QueueSettings,
    paused: bool,
    scope_label: String,
    running: Vec<RequestView>,
    waiting: Vec<RequestView>,
}

/// One session's request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestView {
    session_id: String,
    session_title: String,
    project: String,
    project_name: String,
    title: String,
    commands: String,
    /// When its turn started, or when it asked while it waits. RFC 3339.
    since: String,
    /// Why it still waits. `None` while it runs.
    reason: Option<String>,
    /// The session itself holds it back, so the user may have to act.
    blocked: bool,
}

// ── The desk ─────────────────────────────────────────────────────────────

/// The queues of this computer. Its methods block.
///
/// Locks: the store's first, then `live`. `live` is never held while the
/// host reads, because the sessions' own tasks take it in [`Desk::note`].
struct Desk<H> {
    store: QueueStore,
    host: H,
    live: Mutex<Live>,
}

impl<H: QueueHost> Desk<H> {
    fn new(store: QueueStore, host: H) -> Self {
        Self { store, host, live: Mutex::default() }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        // Each change of it is complete by itself, so a panic elsewhere
        // leaves it usable.
        self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn see<'a>(&self, file: &'a QueuesFile, others: impl Iterator<Item = &'a String>) -> Seen {
        let enabled = self.host.enabled().unwrap_or_else(|e| {
            eprintln!("[automatic] the queues give no turns, because the settings cannot be read: {}", e);
            false
        });
        let ids: HashSet<&String> = file.requests.iter().map(|r| &r.session_id).chain(others).collect();
        let sessions = ids.into_iter().map(|id| (id.clone(), self.host.session(id))).collect();
        let waited_in: HashSet<&str> = file.waiting().map(|r| r.queue_id.as_str()).collect();
        let covered = file
            .queues
            .iter()
            .filter(|q| waited_in.contains(q.id.as_str()))
            .map(|q| (q.id.clone(), self.keys_covered(q)))
            .collect();
        Seen { enabled, sessions, covered }
    }

    /// The keys of the projects `queue` covers. `None`: all projects.
    fn keys_covered(&self, queue: &Queue) -> Result<Option<HashSet<String>>, String> {
        let Some(scope) = &queue.settings.scope else { return Ok(None) };
        let covered = self.host.covered(scope).inspect_err(|e| {
            eprintln!("[automatic] could not read the projects of queue {}: {}", queue.id, e);
        })?;
        Ok(Some(covered.into_iter().map(|p| p.key).collect()))
    }

    /// Bring `edit` up to date with what the sessions do now, and save it:
    /// runs that are over free their slots, requests that no longer stand
    /// go, and turns that are due start. `asker` is the session whose tool
    /// call this answers. `told` are messages to sessions whose turn will
    /// not come. When the save fails, nothing has changed.
    fn pass(&self, edit: &mut QueuesEdit<'_>, asker: Option<&str>, told: HashMap<String, String>, now: Instant) -> Result<Pass, String> {
        let was = self.live().clone();
        let seen = self.see(&edit.file, was.gone.keys().chain(told.keys()));
        let mut told = told;
        told.extend(drop_over(&mut edit.file, &was, &seen, now));
        let closed = match (seen.enabled, was.gate) {
            (false, _) => Some(WaitReason::SessionsOff),
            (true, Gate::Open) => None,
            (true, _) => Some(WaitReason::Starting),
        };
        let turns = match closed {
            Some(reason) => {
                let reasons = edit.file.waiting().map(|r| (r.session_id.clone(), reason)).collect();
                Turns { granted: Vec::new(), reasons }
            }
            None => next_turns(&edit.file, &blocks(&edit.file, &was, &seen, asker, now)),
        };
        let started_at = chrono::Utc::now().to_rfc3339();
        for request in edit.file.requests.iter_mut().filter(|r| turns.granted.contains(&r.session_id)) {
            request.started_at = Some(started_at.clone());
        }
        let saved = edit.save()?;
        let decided = Decided { turns, told, open: closed.is_none(), saved };
        Ok(self.remember(&edit.file, &seen, &was, decided, asker, now))
    }

    /// Take over what a pass decided, now that it is saved.
    fn remember(&self, file: &QueuesFile, seen: &Seen, was: &Live, decided: Decided, asker: Option<&str>, now: Instant) -> Pass {
        let Decided { turns, told, open, saved } = decided;
        let mut live = self.live();
        let mut pass = Pass { saved, changed: live.shown != turns.reasons, ..Pass::default() };
        live.tracks.retain(|id, _| file.request(id).is_some_and(TurnRequest::runs));
        for id in &turns.granted {
            live.last_grant += 1;
            let grant = live.last_grant;
            let asked = asker == Some(id.as_str());
            let (Some(request), Some(holder)) = (file.request(id), seen.holder(id)) else { continue };
            let work = holder.work.as_ref();
            live.tracks.insert(
                id.clone(),
                RunTrack {
                    grant,
                    taken: asked,
                    over_from: None,
                    tasks: work.map(|w| w.tasks.clone()).unwrap_or_default(),
                    // With no turn of its own open, it was one of its
                    // subagents that asked, and that one does the run.
                    subagents: work.filter(|w| !asked || w.turn_active).map(|w| w.subagents.clone()).unwrap_or_default(),
                },
            );
            if let (false, Some(queue)) = (asked, file.queue(&request.queue_id)) {
                let (text, origin) = turn_message(&queue.settings.name, request, holder.agent);
                pass.turns.push(TurnToSend { session_id: id.clone(), grant, text, origin });
            }
        }
        live.undelivered.retain(|_, until| *until > now);
        live.ended.retain(|id, ended| ended.due > now || !was.ended.contains_key(id) || seen.unreadable(id));
        live.gone.extend(told);
        for (id, text) in std::mem::take(&mut live.gone) {
            if file.request(&id).is_some() || seen.is_gone(&id) {
                continue;
            }
            if open && seen.holder(&id).is_some_and(|holder| block_of(holder).is_none()) {
                pass.notices.push((id, text));
            } else {
                live.gone.insert(id, text);
            }
        }
        live.holders = Some(file.requests.iter().map(|r| r.session_id.clone()).chain(live.gone.keys().cloned()).collect());
        live.shown = turns.reasons;
        pass
    }

    /// A pass with no change of its own.
    fn look(&self, now: Instant) -> Result<Pass, String> {
        self.pass(&mut self.store.edit()?, None, HashMap::new(), now)
    }

    /// Change the file with `change`, then run a pass. `change` returns its
    /// answer and the messages to sessions whose turn will not come.
    fn change<T>(
        &self,
        now: Instant,
        change: impl FnOnce(&mut QueuesFile) -> Result<(T, HashMap<String, String>), String>,
    ) -> Result<(T, Pass), String> {
        let mut edit = self.store.edit()?;
        let (answer, told) = change(&mut edit.file)?;
        Ok((answer, self.pass(&mut edit, None, told, now)?))
    }

    /// Follow what session `session` did. Returns after how long each to run
    /// a pass. Quick, because it runs on the session's own task.
    fn note(&self, session: &str, signal: Signal, now: Instant) -> Vec<Duration> {
        let mut live = self.live();
        if !live.holders.as_ref().is_some_and(|followed| followed.contains(session)) {
            return Vec::new();
        }
        match signal {
            Signal::Exited { requested } => {
                live.gone.remove(session);
                live.undelivered.remove(session);
                let due = if requested { now } else { now + COMES_BACK };
                live.ended.insert(session.to_string(), Ended { requested, due });
                return if requested { vec![AT_ONCE] } else { vec![AT_ONCE, COMES_BACK] };
            }
            // It works again, so a message can reach it.
            Signal::TurnEnded => {
                live.undelivered.remove(session);
            }
            _ => {}
        }
        let Some(track) = live.tracks.get_mut(session) else { return vec![AT_ONCE] };
        match signal {
            Signal::Taken => {
                track.taken = true;
                track.over_from = None;
                Vec::new()
            }
            Signal::TurnStarted => {
                track.over_from = None;
                Vec::new()
            }
            Signal::TurnEnded if track.taken => {
                track.over_from = Some(now + GRACE);
                vec![GRACE]
            }
            // The agent may start a turn on what ended.
            Signal::WorkEnded if track.over_from.is_some() => {
                track.over_from = Some(now + GRACE);
                vec![GRACE]
            }
            _ => Vec::new(),
        }
    }

    fn gate(&self) -> Gate {
        self.live().gate
    }

    fn set_gate(&self, gate: Gate) {
        self.live().gate = gate;
    }

    // ── The tools ────────────────────────────────────────────────────────

    /// Answer `call` of session `asker`'s agent.
    fn answer(&self, asker: &str, call: &QueueCall, now: Instant) -> Result<(String, Pass), String> {
        match call {
            QueueCall::List => Ok((self.list(asker, now)?, Pass::default())),
            QueueCall::Request(params) => self.request(asker, params, now),
            QueueCall::Finish(params) => self.finish(asker, params, now),
        }
    }

    fn holder(&self, asker: &str) -> Result<Holder, String> {
        self.host.session(asker)?.ok_or_else(|| "This session is archived or was deleted, so it cannot use the queues.".to_string())
    }

    fn count_call(&self, asker: &str, now: Instant) -> Result<(), String> {
        let mut live = self.live();
        let calls = live.calls.entry(asker.to_string()).or_default();
        calls.retain(|at| now.duration_since(*at) < HOUR);
        if calls.len() >= CALLS_PER_HOUR {
            return Err(format!(
                "This session used the queues {} times in the last hour, which is the most allowed. Do not poll: a message arrives when your turn comes. Try again later.",
                CALLS_PER_HOUR
            ));
        }
        calls.push(now);
        Ok(())
    }

    /// The queues that cover `project`, by its key.
    fn queues_for<'a>(&self, file: &'a QueuesFile, project: &str) -> Result<Vec<&'a Queue>, String> {
        let mut covering = Vec::new();
        for queue in &file.queues {
            if self.keys_covered(queue)?.is_none_or(|keys| keys.contains(project)) {
                covering.push(queue);
            }
        }
        Ok(covering)
    }

    fn list(&self, asker: &str, now: Instant) -> Result<String, String> {
        self.count_call(asker, now)?;
        let project = self.holder(asker)?.project;
        let file = self.store.read()?;
        let mut listed = Vec::new();
        for queue in self.queues_for(&file, &project)? {
            let in_queue = file.requests.iter().filter(|r| r.queue_id == queue.id);
            let (running, waiting): (Vec<_>, Vec<_>) = in_queue.partition(|r| r.runs());
            let rows = running.into_iter().chain(waiting).map(|r| self.listed(r, asker, &project)).collect::<Result<Vec<_>, String>>()?;
            listed.push((queue, rows));
        }
        Ok(list_text(&listed))
    }

    fn listed(&self, request: &TurnRequest, asker: &str, project: &str) -> Result<ListedRequest, String> {
        let holder = self.host.session(&request.session_id)?.filter(|h| h.project == project);
        let details = holder.map(|holder| ListedDetails {
            own: request.session_id == asker,
            session: title_of(Some(&holder)),
            title: request.title.clone(),
            commands: request.commands.clone(),
        });
        Ok(ListedRequest { runs: request.runs(), details })
    }

    fn request(&self, asker: &str, params: &RequestTurnParams, now: Instant) -> Result<(String, Pass), String> {
        let title = agent_line("title", &params.title, TITLE_CHARS)?.to_string();
        let commands = agent_line("commands", &params.commands, COMMANDS_CHARS)?.to_string();
        self.count_call(asker, now)?;
        let holder = self.holder(asker)?;
        let mut edit = self.store.edit()?;
        let queue = named(&self.queues_for(&edit.file, &holder.project)?, &params.queue)?.clone();
        {
            let mut live = self.live();
            let followed = live.tracks.contains_key(asker) && !live.ended.contains_key(asker);
            if followed && edit.file.request(asker).is_some_and(TurnRequest::runs) {
                return Err("You have a turn already. Call finish_turn when its run is over, then ask again.".into());
            }
            // It called a tool, so it runs, whatever was seen of it before.
            live.ended.remove(asker);
            live.gone.remove(asker);
        }
        place_request(&mut edit.file, asker, &queue.id, title, commands);
        let mut pass = self.pass(&mut edit, Some(asker), HashMap::new(), now)?;
        let asked = edit.file.request(asker).ok_or("Your request no longer stands. Call list_queues.")?;
        if asked.runs() {
            self.settle(asker, now);
            pass.again = Some(GRACE);
            return Ok((start_now_text(&queue.settings.name, holder.agent), pass));
        }
        let place = edit.file.place(asker).ok_or("Your request no longer stands. Call list_queues.")?;
        let reason = self.live().shown.get(asker).copied();
        // The session's turn may have ended while this ran, before the desk
        // followed it.
        pass.again = Some(GRACE);
        Ok((must_wait_text(&queue.settings.name, place, reason), pass))
    }

    /// Count the run of `asker` as over soon when its turn ended before the
    /// desk followed it, so that no event is missed.
    fn settle(&self, asker: &str, now: Instant) {
        let turn_active = |holder: &Holder| holder.work.as_ref().is_some_and(|w| w.turn_active);
        if matches!(self.host.session(asker), Ok(Some(holder)) if turn_active(&holder)) {
            return;
        }
        if let Some(track) = self.live().tracks.get_mut(asker) {
            track.over_from.get_or_insert(now + GRACE);
        }
    }

    fn finish(&self, asker: &str, params: &FinishTurnParams, now: Instant) -> Result<(String, Pass), String> {
        if let Some(note) = &params.note {
            agent_line("note", note, NOTE_CHARS)?;
        }
        self.change(now, |file| {
            let ran = file.request(asker).map(TurnRequest::runs);
            if release(RunCheck::Finished(params.result)).is_some() {
                file.requests.retain(|r| r.session_id != asker);
            }
            Ok((finished_text(ran).to_string(), HashMap::new()))
        })
    }

    // ── The windows ──────────────────────────────────────────────────────

    /// Every queue as the windows show it. The first read after the app
    /// started also closes the runs its last quit cut off.
    fn overview(&self, now: Instant) -> Result<(QueuesOverview, Pass), String> {
        let first = self.live().holders.is_none();
        let pass = if first { self.look(now)? } else { Pass::default() };
        let file = self.store.read()?;
        let shown = self.live().shown.clone();
        let queues = file.queues.iter().map(|q| self.view(&file, q, &shown)).collect::<Result<Vec<_>, String>>()?;
        Ok((QueuesOverview { heavy_limit: file.heavy_limit, queues }, pass))
    }

    fn view(&self, file: &QueuesFile, queue: &Queue, shown: &HashMap<String, WaitReason>) -> Result<QueueView, String> {
        let scope_label = match &queue.settings.scope {
            None => "All projects".to_string(),
            Some(scope) => {
                // The label then shows the keys, and the page still opens.
                let projects = self.host.covered(scope).unwrap_or_else(|e| {
                    eprintln!("[automatic] could not read the projects of queue {}: {}", queue.id, e);
                    Vec::new()
                });
                scope_label(scope, &projects)
            }
        };
        let (mut running, mut waiting) = (Vec::new(), Vec::new());
        for request in file.requests.iter().filter(|r| r.queue_id == queue.id) {
            let row = self.row(request, shown.get(&request.session_id).copied())?;
            if request.runs() { running.push(row) } else { waiting.push(row) }
        }
        Ok(QueueView { id: queue.id.clone(), settings: queue.settings.clone(), paused: queue.paused, scope_label, running, waiting })
    }

    fn row(&self, request: &TurnRequest, reason: Option<WaitReason>) -> Result<RequestView, String> {
        // One unreadable session must not hide every queue.
        let holder = self.host.session(&request.session_id).unwrap_or_else(|e| {
            eprintln!("[automatic] could not read session {} for the queues: {}", request.session_id, e);
            None
        });
        let reason = reason.filter(|_| !request.runs());
        Ok(RequestView {
            session_id: request.session_id.clone(),
            session_title: title_of(holder.as_ref()),
            project: holder.as_ref().map(|h| h.project.clone()).unwrap_or_default(),
            project_name: holder.map(|h| h.project_name).unwrap_or_default(),
            title: request.title.clone(),
            commands: request.commands.clone(),
            since: request.started_at.clone().unwrap_or_else(|| request.asked_at.clone()),
            blocked: reason.is_some_and(WaitReason::blocked),
            reason: reason.map(|r| r.to_string()),
        })
    }

    fn delete(&self, id: &str, now: Instant) -> Result<((), Pass), String> {
        self.change(now, |file| {
            let (queue, waited) = file.delete(id)?;
            Ok(((), waited.into_iter().map(|session| (session, deleted_text(&queue.settings.name))).collect()))
        })
    }

    fn remove_request(&self, session: &str, now: Instant) -> Result<((), Pass), String> {
        self.change(now, |file| {
            match file.request(session) {
                Some(request) if request.runs() => return Err("Its turn has started. Use Free slot instead.".into()),
                Some(_) => file.requests.retain(|r| r.session_id != session),
                // It left by itself since the window was drawn.
                None => {}
            }
            Ok(((), HashMap::new()))
        })
    }

    fn free_slot(&self, session: &str, now: Instant) -> Result<((), Pass), String> {
        self.change(now, |file| {
            match file.request(session) {
                Some(request) if !request.runs() => return Err("It has no slot yet. Use Remove instead.".into()),
                Some(_) if release(RunCheck::Freed).is_some() => file.requests.retain(|r| r.session_id != session),
                // It ended by itself since the window was drawn.
                _ => {}
            }
            Ok(((), HashMap::new()))
        })
    }

    // ── Turn messages ────────────────────────────────────────────────────

    /// Whether session `session` can take a message right now.
    fn is_free(&self, session: &str) -> bool {
        matches!(self.host.session(session), Ok(Some(holder)) if block_of(&holder).is_none())
    }

    /// Take back the turn `grant` of `session`, whose message did not reach
    /// its agent. The session keeps its place. After a `failed` message it
    /// is passed over for a while, so the same message is not sent again at
    /// once. Does nothing when the agent has the message, or the run ended.
    fn give_back(&self, session: &str, grant: u64, failed: bool, now: Instant) -> Result<Pass, String> {
        let mut edit = self.store.edit()?;
        {
            let mut live = self.live();
            if !live.tracks.get(session).is_some_and(|track| track.grant == grant && !track.taken) {
                return Ok(Pass::default());
            }
            if failed {
                live.undelivered.insert(session.to_string(), now + AFTER_FAILED_MESSAGE);
            }
        }
        for request in edit.file.requests.iter_mut().filter(|r| r.session_id == session) {
            request.started_at = None;
        }
        let pass = self.pass(&mut edit, None, HashMap::new(), now)?;
        Ok(Pass { again: failed.then_some(AFTER_FAILED_MESSAGE), ..pass })
    }
}

fn title_of(holder: Option<&Holder>) -> String {
    let title = holder.and_then(|h| h.title.clone()).filter(|title| !title.trim().is_empty());
    title.unwrap_or_else(|| "New session".to_string())
}

/// Put `asker`'s request in queue `queue_id`. One that waits there already
/// changes and keeps its place. Any other goes to the end.
fn place_request(file: &mut QueuesFile, asker: &str, queue_id: &str, title: String, commands: String) {
    let waits_here = |r: &&mut TurnRequest| r.session_id == asker && r.queue_id == queue_id && !r.runs();
    if let Some(request) = file.requests.iter_mut().find(waits_here) {
        request.title = title;
        request.commands = commands;
        return;
    }
    file.requests.retain(|r| r.session_id != asker);
    file.requests.push(TurnRequest {
        session_id: asker.to_string(),
        queue_id: queue_id.to_string(),
        title,
        commands,
        asked_at: chrono::Utc::now().to_rfc3339(),
        started_at: None,
        load: None,
    });
}

// ── The app ──────────────────────────────────────────────────────────────

/// The app's queues. Held in Tauri state.
#[derive(Default)]
pub struct SessionQueues {
    /// Opened on first use, because finding Automatic's folder can fail.
    desk: OnceLock<Arc<Desk<AppHost>>>,
}

impl SessionQueues {
    fn desk(&self, app: &AppHandle) -> Result<Arc<Desk<AppHost>>, String> {
        if let Some(desk) = self.desk.get() {
            return Ok(Arc::clone(desk));
        }
        let opened = Arc::new(Desk::new(QueueStore::default_location()?, AppHost { app: app.clone() }));
        // Another caller may have opened it first. Every caller must share one.
        Ok(Arc::clone(self.desk.get_or_init(|| opened)))
    }
}

/// Run `work` on the desk off the async runtime, then act on its pass. Both
/// happen in one blocking step, so a caller that goes away, such as an
/// agent that drops its tool call, leaves no turn without its message.
async fn on_desk<T: Send + 'static>(
    app: &AppHandle,
    work: impl FnOnce(&Desk<AppHost>) -> Result<(T, Pass), String> + Send + 'static,
) -> Result<T, String> {
    let desk = app.state::<SessionQueues>().desk(app)?;
    let app = app.clone();
    blocking(move || {
        let (answer, pass) = work(&desk)?;
        act_on(&app, pass);
        Ok(answer)
    })
    .await
}

/// Tell the windows what `pass` changed, and send its messages.
fn act_on(app: &AppHandle, pass: Pass) {
    if pass.saved || pass.changed {
        if let Err(e) = app.emit(QUEUES_CHANGED, ()) {
            eprintln!("[automatic] could not tell the windows the queues changed: {}", e);
        }
    }
    if pass.saved {
        // The session list shows who waits, and at which place.
        announce_sessions_changed(app);
    }
    for turn in pass.turns {
        tauri::async_runtime::spawn(deliver(app.clone(), turn));
    }
    for (session, text) in pass.notices {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let sessions = app.state::<SessionRegistry>().inner().clone();
            if let Err(e) = send_automatic_text(&sessions, &session, &text, PromptOrigin::Queue).await {
                eprintln!("[automatic] could not tell agent session {} that its turn will not come: {}", session, e);
            }
        });
    }
    if let Some(after) = pass.again {
        walk_after(app, after);
    }
}

/// Send the message of `turn`. The slot goes back when the session began
/// other work since the pass, or when the message fails. One that is only
/// late keeps it, because it may still arrive.
async fn deliver(app: AppHandle, turn: TurnToSend) {
    let TurnToSend { session_id, grant, text, origin } = turn;
    let asked = session_id.clone();
    let free = on_desk(&app, move |desk| Ok((desk.is_free(&asked), Pass::default()))).await;
    let failed = match free {
        Ok(true) => {
            let sessions = app.state::<SessionRegistry>().inner().clone();
            match send_automatic_text(&sessions, &session_id, &text, origin).await {
                Ok(_) => return,
                Err(e) => {
                    eprintln!("[automatic] could not tell agent session {} that its turn came: {}", session_id, e);
                    true
                }
            }
        }
        Ok(false) => false,
        Err(e) => {
            eprintln!("[automatic] could not check agent session {} before its turn: {}", session_id, e);
            true
        }
    };
    let returned = on_desk(&app, move |desk| Ok(((), desk.give_back(&session_id, grant, failed, Instant::now())?))).await;
    if let Err(e) = returned {
        eprintln!("[automatic] could not give a turn back to its queue: {}", e);
    }
}

/// Run a pass after `delay`. A failure is logged, and the Queues area shows
/// the same error.
fn walk_after(app: &AppHandle, delay: Duration) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        walk(&app).await;
    });
}

async fn walk(app: &AppHandle) {
    if let Err(e) = on_desk(app, |desk| Ok(((), desk.look(Instant::now())?))).await {
        eprintln!("[automatic] could not go through the queues: {}", e);
    }
}

/// Follow what session `session_id` did, which [`signal_of`] found in an
/// event that is saved by now. For the sessions' own tasks.
pub(super) fn session_moved_on(app: &AppHandle, session_id: &str, signal: Signal) {
    let queues = app.state::<SessionQueues>();
    let Some(desk) = queues.desk.get() else { return };
    for delay in desk.note(session_id, signal, Instant::now()) {
        walk_after(app, delay);
    }
}

/// Go through the queues again, after a change to a session that no event
/// of its own tells, such as an archive.
pub(super) fn recheck(app: &AppHandle) {
    if app.state::<SessionQueues>().desk.get().is_some() {
        walk_after(app, AT_ONCE);
    }
}

/// Open the queues at app start, before any session resumes. Closes the
/// runs the last quit cut off. No turn starts until [`open_turn_queues`].
pub(crate) async fn prepare_turn_queues(app: &AppHandle) {
    set_gate(app, Gate::Resuming).await;
}

/// Start giving turns, once the sessions are back.
pub(crate) async fn open_turn_queues(app: &AppHandle) {
    set_gate(app, Gate::Open).await;
}

/// Start giving turns now that the user turned agent sessions on. While the
/// app still resumes its sessions, they start once that is done.
pub(crate) async fn turn_on_turn_queues(app: &AppHandle) {
    match app.state::<SessionQueues>().desk(app).map(|desk| desk.gate()) {
        Ok(Gate::Resuming) => {}
        Ok(_) => set_gate(app, Gate::Open).await,
        Err(e) => eprintln!("[automatic] could not open the queues: {}", e),
    }
}

async fn set_gate(app: &AppHandle, gate: Gate) {
    match app.state::<SessionQueues>().desk(app) {
        Ok(desk) => desk.set_gate(gate),
        Err(e) => return eprintln!("[automatic] could not open the queues: {}", e),
    }
    walk(app).await;
}

/// Answer a queue tool `call` of session `asker`'s agent.
pub(super) async fn answer(app: &AppHandle, asker: String, call: QueueCall) -> Result<String, String> {
    on_desk(app, move |desk| desk.answer(&asker, &call, Instant::now())).await
}

/// The queues a session of `project` can use, for its instructions. Blocks.
pub(super) fn queue_facts(project: &str) -> Result<Vec<QueueFact>, String> {
    let file = QueueStore::default_location()?.read()?;
    let key = scope_project(project)?.map_or_else(|| project.to_string(), |p| p.key);
    let mut facts = Vec::new();
    for Queue { settings, .. } in file.queues {
        let covers = match &settings.scope {
            None => true,
            Some(scope) => expand_scope(scope)?.iter().any(|p| p.key == key),
        };
        if covers {
            facts.push(QueueFact { name: settings.name, use_for: settings.use_for });
        }
    }
    Ok(facts)
}

/// Every queue, with what runs and waits in it.
#[tauri::command]
pub async fn queues_overview(app: AppHandle) -> Result<QueuesOverview, String> {
    on_desk(&app, |desk| desk.overview(Instant::now())).await
}

/// Make a queue. Returns its id.
#[tauri::command]
pub async fn queue_create(app: AppHandle, settings: QueueSettings) -> Result<String, String> {
    on_desk(&app, move |desk| {
        desk.change(Instant::now(), |file| {
            let id = uuid::Uuid::new_v4().to_string();
            file.create(id.clone(), settings)?;
            Ok((id, HashMap::new()))
        })
    })
    .await
}

/// Change a queue's settings. Its requests keep their places.
#[tauri::command]
pub async fn queue_update(app: AppHandle, queue_id: String, settings: QueueSettings) -> Result<(), String> {
    on_desk(&app, move |desk| {
        desk.change(Instant::now(), |file| Ok((file.update(&queue_id, settings)?, HashMap::new())))
    })
    .await
}

/// Pause a queue, so no new turn starts in it, or let it go on.
#[tauri::command]
pub async fn queue_set_paused(app: AppHandle, queue_id: String, paused: bool) -> Result<(), String> {
    on_desk(&app, move |desk| {
        desk.change(Instant::now(), |file| Ok((file.set_paused(&queue_id, paused)?, HashMap::new())))
    })
    .await
}

/// Delete a queue. The sessions that waited in it are told. A run goes on.
#[tauri::command]
pub async fn queue_delete(app: AppHandle, queue_id: String) -> Result<(), String> {
    on_desk(&app, move |desk| desk.delete(&queue_id, Instant::now())).await
}

/// Take a waiting session out of its queue.
#[tauri::command]
pub async fn queue_remove_request(app: AppHandle, session_id: String) -> Result<(), String> {
    on_desk(&app, move |desk| desk.remove_request(&session_id, Instant::now())).await
}

/// Free the slot of a session that has a turn. Its command is not stopped.
#[tauri::command]
pub async fn queue_free_slot(app: AppHandle, session_id: String) -> Result<(), String> {
    on_desk(&app, move |desk| desk.free_slot(&session_id, Instant::now())).await
}

/// Set how many heavy runs this computer takes at once.
#[tauri::command]
pub async fn queues_set_heavy_limit(app: AppHandle, limit: u32) -> Result<(), String> {
    on_desk(&app, move |desk| {
        desk.change(Instant::now(), |file| Ok((file.set_heavy_limit(limit)?, HashMap::new())))
    })
    .await
}

#[cfg(test)]
#[path = "queues_tests.rs"]
mod tests;
