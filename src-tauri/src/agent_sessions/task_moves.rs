//! Changing the status of a session's task when the session starts, its pull
//! request opens or its work merges, and undoing that.
//!
//! - [`super::task_move_log`] is what the transcript keeps of each change.
//! - [`super::task_press`] reads git for the bar's Merge button.
//! - [`crate::core::tasks`] has the rules and the write itself.
//!
//! A missed change is much better than a wrong or repeated one, so every
//! doubt ends without a write. The order is: check the settings, take the
//! task's lock, look in the transcript, read the task, decide, save
//! "sending", read that back, write once, save the result.
//!
//! [`super::session_work`] and a next step of merged never change a status
//! by themselves. Only three things say that work merged: a merge Automatic
//! made and recorded, the same by the merge queue, and a press of the bar's
//! Merge button whose exact commits reached the main branch.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Mutex, MutexGuard};

use chrono::{DateTime, Utc};
use serde::Serialize;

use super::events::{GitStopReason, SessionEvent, SessionGitAction};
use super::session_work::session_work;
use super::task_links::{is_locked, note_failure, tasks_are_on};
use super::task_move_log::{find_move, is_dealt_with, moves, pending_press, press_is_current, same_issue, same_task, unproven_merge, MoveStep, MoveTask, PressedCommit, TaskMove};
use super::task_press::{are_merged, commits_to_merge, leftovers, ToMerge};
use super::transcript::{SessionRecord, TranscriptStore};
use crate::core::github::PullSummary;
use crate::core::run_blocking;
use crate::core::tasks::linear::LinearClient;
use crate::core::tasks::{
    change_status, check_event_move, check_picked, holds_back, read_status_updates, target_of, EventTarget, MoveReason,
    MoveTrigger, StatusChange, StatusLocks, StatusUpdateMode, StatusUpdates, Stopped, TaskError, TaskErrorKind, TaskLink, TaskStanding,
    TaskStatus, TaskTracker,
};

/// Saves a step of a change in a session's transcript and tells the windows.
/// A step that could not be saved is found missing by the read that follows.
pub trait MoveLog: Send + Sync {
    fn record(&self, session_id: &str, entry: TaskMove) -> impl Future<Output = ()> + Send;
}

/// What is kept between changes while the app runs. Nothing here is needed
/// for a change to go out only once: the transcript is.
#[derive(Debug, Default)]
pub struct TaskMoves {
    locks: StatusLocks,
    presses: Mutex<HashMap<String, KnownPress>>,
    /// The pull request events dealt with: the session, its task, and when
    /// the settings last changed. Lists come every minute or so, and this
    /// saves reading the transcript or the tracker for each.
    pulls: Mutex<HashSet<(String, String, Option<DateTime<Utc>>)>>,
    /// When each pull request, by repository and number, was last a draft.
    drafts: Mutex<HashMap<(String, u64), DateTime<Utc>>>,
}

/// What is known of a session's press, so that a check need not read the
/// whole transcript after every turn.
#[derive(Debug, Clone, Copy, Default)]
struct KnownPress {
    /// Goes up with each press.
    version: u64,
    /// The transcript had none that counts.
    none: bool,
}

impl TaskMoves {
    /// Whether an earlier check found that session `session_id` has no press
    /// to look at, and none came since.
    pub fn has_no_press(&self, session_id: &str) -> bool {
        lock(&self.presses).get(session_id).is_some_and(|known| known.none)
    }

    /// Session `session_id`'s transcript has a new press.
    pub fn press_saved(&self, session_id: &str) {
        let mut presses = lock(&self.presses);
        let known = presses.entry(session_id.to_string()).or_default();
        *known = KnownPress { version: known.version + 1, none: false };
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change is one call, so a panic left the value whole.
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// How long a message of the bar's Merge button, or an archive after a
/// merge, may wait for git.
const GIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// A change to make.
#[derive(Debug, Clone)]
struct Request {
    /// The entry it starts or goes on with.
    entry: TaskMove,
    tick: Option<MoveTask>,
    asked: Asked,
    /// What the session itself has left, when that was read before.
    own: Option<Option<MoveReason>>,
}

/// Where to get the work the session itself has left.
#[derive(Debug, Clone)]
enum OwnWork {
    /// It was read before.
    Known(Option<MoveReason>),
    /// Its files. Before a merge, its commits are what the button is about.
    Files,
    /// Its files and commits, compared with the branches that the commits
    /// of a press were to be merged into.
    All(Vec<PressedCommit>),
}

/// Who asked for a change, and what must still hold for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// Something happened that was not dealt with before.
    Event,
    /// The same, but the session only asks the user.
    EventOffer,
    /// A press whose commits are merged.
    Press,
    /// The user accepted an offer.
    Answer,
    /// The user pressed Try again.
    Retry,
}

impl Asked {
    fn by_user_now(self) -> bool {
        matches!(self, Self::Answer | Self::Retry)
    }
}

/// The settings a change rests on, read before the task is and once more
/// right before the write.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Allowed {
    account: String,
    updates: StatusUpdates,
}

/// What a tick box needs. The screens choose the words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveOffer {
    /// Whether to show a tick box.
    pub show: bool,
    pub mode: StatusUpdateMode,
    pub from: TaskStatus,
    /// The status the event moves the task to. Also given when no box is
    /// shown because the project always moves it.
    pub to: Option<TaskStatus>,
    /// Whether the box starts ticked.
    pub ticked: bool,
    /// Why there is no move, or why the box starts unticked.
    pub reason: Option<MoveReason>,
    /// What to send back with the button when the box is ticked.
    pub move_task: Option<MoveTask>,
}

/// A change as the screens show it: its last step, and what the user can do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownMove {
    #[serde(flatten)]
    pub entry: TaskMove,
    pub can_retry: bool,
    pub can_undo: bool,
    /// It waits for [`Moves::answer`].
    pub can_answer: bool,
    /// It is a press of Merge that still counts, so the change comes once
    /// the agent has merged. A press without this changes nothing any more.
    pub is_waiting: bool,
}

/// The change of one task's status by hand.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum PickedStatus {
    Changed { from: TaskStatus, to: TaskStatus },
    /// Nothing was changed, for `reason`. `now` is the status the task has.
    Unchanged { reason: MoveReason, now: TaskStatus },
    /// It was sent, and nothing says whether it arrived.
    Unconfirmed { from: TaskStatus, to: TaskStatus },
}

/// Changes task statuses with one client, saving each step in `log`.
pub struct Moves<'a, L> {
    pub state: &'a TaskMoves,
    pub client: &'a LinearClient,
    pub log: &'a L,
}

impl<L: MoveLog> Moves<'_, L> {
    // ── Events ───────────────────────────────────────────────────────────

    /// The user started session `session_id` for a task. Not for a resume, a
    /// run of an orchestrator, or a session an agent asked for.
    pub async fn session_started(&self, session_id: &str, tick: Option<MoveTask>) {
        let id = session_id.to_string();
        let Ok(Some(link)) = read(move || linked_task(&id)).await else { return };
        let entry = TaskMove::new(new_id(), MoveTrigger::Start, link, MoveStep::Sending);
        self.run_event(session_id, Request { entry, tick, asked: Asked::Event, own: None }).await;
    }

    /// [`Self::run`] for something that happened. A refusal is no news, unless
    /// the user ticked a box: then the session says why nothing changed.
    async fn run_event(&self, session_id: &str, request: Request) {
        let (entry, tick, asked) = (request.entry.clone(), request.tick.clone(), request.asked);
        let (Err(reason), Some(tick)) = (self.run(session_id, request).await, tick) else { return };
        let _turn = self.state.locks.hold(&entry.link.task_id).await;
        // The same event can have been dealt with before.
        if let Ok(None) = self.still_open(session_id, entry.clone(), asked).await {
            return;
        }
        self.log.record(session_id, TaskMove { tick: Some(tick), ..refused(&entry, reason) }).await;
    }

    /// All of session `session_id`'s work is merged, but no merge by
    /// Automatic is proven: an earlier run of the app, the agent or someone
    /// else made it, or the merge queue could not save that it did. So the box
    /// `tick` changes nothing by itself. Tells the user, who can try again.
    pub async fn merge_unproven(&self, session_id: &str, tick: MoveTask) {
        let id = session_id.to_string();
        let Ok(Some(link)) = read(move || linked_task(&id)).await else { return };
        let _turn = self.state.locks.hold(&link.task_id).await;
        let (id, about) = (session_id.to_string(), link.clone());
        let Ok(Some(merge_commit)) = read(move || Ok(unproven_merge(&events_of(&id)?, &about))).await else { return };
        let reason = self.allowed(session_id, &link).await.err().unwrap_or(MoveReason::Failed);
        let entry = TaskMove { merge_commit, tick: Some(tick), ..TaskMove::new(new_id(), MoveTrigger::Merge, link, MoveStep::Sending) };
        self.log.record(session_id, refused(&entry, reason)).await;
    }

    /// Automatic merged all of session `session_id`'s work with one of its
    /// own merges, which left `commit`.
    /// `own` is what [`Self::own_work_left`] found, when that was asked.
    pub async fn work_merged(&self, session_id: &str, tick: Option<MoveTask>, commit: String, own: Option<Option<MoveReason>>) {
        let id = session_id.to_string();
        let Ok(Some(link)) = read(move || linked_task(&id)).await else { return };
        let entry = TaskMove { merge_commit: Some(commit), ..TaskMove::new(new_id(), MoveTrigger::Merge, link, MoveStep::Sending) };
        self.run_event(session_id, Request { entry, tick, asked: Asked::Event, own }).await;
    }

    /// Why the work session `session_id` itself has left holds its merge
    /// back. Only for a session whose worktree is about to be removed: for
    /// any other, [`Self::work_merged`] reads it later, when it decides.
    /// Reads no git when no change can follow.
    pub async fn own_work_left(&self, session_id: &str, tick: Option<&MoveTask>) -> Option<MoveReason> {
        let id = session_id.to_string();
        let Ok(Some(link)) = read(move || linked_task(&id)).await else { return Some(MoveReason::WorkUnread) };
        match self.allowed(session_id, &link).await {
            Ok(allowed) if tick.is_some() || allowed.updates.mode == StatusUpdateMode::Always => {}
            // No change follows. Should that be different by then, this stops it.
            _ => return Some(MoveReason::WorkUnread),
        }
        let id = session_id.to_string();
        let found = tokio::time::timeout(GIT_LIMIT, read(move || own_work_left(&id, &OwnWork::All(Vec::new())))).await;
        or_unread(found.unwrap_or_else(|_| Err("git took too long".into())))
    }

    /// An orchestrator merges session `session_id`'s branch, so a press that
    /// waits for the agent to do it no longer counts.
    pub async fn others_merge(&self, session_id: &str) {
        let id = session_id.to_string();
        match read(move || Ok(pending_press(&events_of(&id)?))).await {
            Ok(Some(press)) => self.log.record(session_id, press.next(MoveStep::Withdrawn)).await,
            Ok(None) => {}
            Err(e) => eprintln!("[automatic] could not end a press of Merge in session {}: {}", session_id, e),
        }
    }

    /// The user pressed the bar's Merge button, which asks the agent to
    /// merge. `tick` is the box, when it was ticked. Returns the press when
    /// there is a change to make later. Nothing is saved yet: send it with
    /// the message, as [`super::session::SessionCommand::MergePress`]. When a
    /// ticked box can change nothing, the session says so.
    pub async fn merge_pressed(&self, session_id: &str, tick: Option<MoveTask>) -> Option<TaskMove> {
        let (id, asked) = (session_id.to_string(), tick.clone());
        // The message waits for this, so a slow disk may not hold it for long.
        let found = tokio::time::timeout(GIT_LIMIT, read(move || read_press(&id, asked))).await;
        let refused = match found.unwrap_or_else(|_| Err("git took too long".into())) {
            Ok(Ok(press)) => return press,
            Ok(Err(refused)) => refused,
            Err(e) => {
                eprintln!("[automatic] could not keep a press of Merge in session {}: {}", session_id, e);
                let id = session_id.to_string();
                let Ok(Some(link)) = read(move || linked_task(&id)).await else { return None };
                // Not one to try again: nothing is merged yet.
                TaskMove { tick, ..TaskMove::new(new_id(), MoveTrigger::Merge, link, MoveStep::Skipped) }.because(MoveReason::WorkUnread)
            }
        };
        if refused.tick.is_some() {
            self.log.record(session_id, refused).await;
        }
        None
    }

    /// Make the change of session `session_id`'s press, if its commits are
    /// merged now. Safe to call at any time and as often as wanted.
    pub async fn check_press(&self, session_id: &str) {
        if self.state.has_no_press(session_id) {
            return;
        }
        let known = lock(&self.state.presses).get(session_id).copied().unwrap_or_default();
        let id = session_id.to_string();
        match read(move || merged_press(&id)).await {
            Ok(PressState::None) => {}
            Ok(PressState::Waiting) => return,
            Ok(PressState::Merged(press)) => {
                let tick = press.tick.clone();
                self.run_event(session_id, Request { entry: *press, tick, asked: Asked::Press, own: None }).await;
            }
            Err(e) => {
                eprintln!("[automatic] could not check a press of Merge in session {}: {}", session_id, e);
                return;
            }
        }
        // What was found is done with, unless the user pressed again since.
        let mut presses = lock(&self.state.presses);
        let now = presses.entry(session_id.to_string()).or_default();
        if now.version == known.version {
            now.none = true;
        }
    }

    /// Check the presses that an earlier run of the app left.
    pub async fn check_all_presses(&self) {
        let sessions = read(|| {
            let recent = Utc::now() - super::task_move_log::PRESS_LIFETIME;
            let records = TranscriptStore::default_location()?.list_records()?;
            // A press goes out with a message, which sets `updated_at`.
            let may_have_one = |record: &SessionRecord| record.task_link.is_some() && parsed(&record.updated_at).is_none_or(|at| at >= recent);
            Ok(records.into_iter().filter(may_have_one).map(|record| record.id).collect::<Vec<_>>())
        });
        match sessions.await {
            Ok(sessions) => {
                for session in sessions {
                    self.check_press(&session).await;
                }
            }
            Err(e) => eprintln!("[automatic] could not look for presses of Merge: {}", e),
        }
    }

    /// Look for pull requests in `pulls`, a list just read from GitHub, that
    /// sessions opened. A draft counts once it is ready for review.
    pub async fn pulls_listed(&self, pulls: &[PullSummary]) {
        let now = Utc::now();
        let seen: HashMap<(String, u64), DateTime<Utc>> = {
            let mut drafts = lock(&self.state.drafts);
            for pull in pulls.iter().filter(|pull| pull.is_draft) {
                drafts.insert((pull.repo.clone(), pull.number), now);
            }
            drafts.clone()
        };
        let pulls = pulls.to_vec();
        let opened = match read(move || sessions_with_pull(&pulls, &seen)).await {
            Ok(opened) => opened,
            Err(e) => return eprintln!("[automatic] could not match pull requests with tasks: {}", e),
        };
        for OpenedPull { session_id, link, updates } in opened {
            let key = (session_id.clone(), link.task_id.clone(), updates.since);
            if lock(&self.state.pulls).contains(&key) {
                continue;
            }
            let asked = if updates.mode == StatusUpdateMode::Offer { Asked::EventOffer } else { Asked::Event };
            let entry = TaskMove::new(new_id(), MoveTrigger::PullRequest, link, MoveStep::Offered);
            // With the settings off, nothing was read, and they can change.
            if !matches!(self.run(&session_id, Request { entry, tick: None, asked, own: None }).await, Err(MoveReason::PluginOff | MoveReason::Never)) {
                lock(&self.state.pulls).insert(key);
            }
        }
    }

    // ── What the user does ───────────────────────────────────────────────

    /// The user answered the question of change `id`.
    pub async fn answer(&self, session_id: &str, id: &str, accept: bool) -> Result<(), MoveReason> {
        let offered = self.saved(session_id, id).await?;
        if offered.step != MoveStep::Offered {
            return Err(MoveReason::StatusChanged);
        }
        if !accept {
            let _turn = self.state.locks.hold(&offered.link.task_id).await;
            if self.saved(session_id, id).await?.step != MoveStep::Offered {
                return Err(MoveReason::StatusChanged);
            }
            self.log.record(session_id, offered.next(MoveStep::Declined)).await;
            return Ok(());
        }
        let tick = offered.to.as_ref().map(|to| MoveTask {
            task_id: offered.link.task_id.clone(),
            status_id: to.id.clone(),
            // The question said so.
            even_if_others_open: offered.reason.is_some(),
        });
        self.run(session_id, Request { entry: offered, tick, asked: Asked::Answer, own: None }).await
    }

    /// Try change `id` again, which failed or whose result is not known. The
    /// task is read first, so one that arrived after all is not sent twice.
    /// Asks instead when the user never saw the status, or when other work
    /// that they did not accept holds the task back.
    pub async fn retry(&self, session_id: &str, id: &str) -> Result<(), MoveReason> {
        let failed = self.saved(session_id, id).await?;
        // Without either, nobody chose or saw a status yet.
        let tick = failed.tick.clone().or_else(|| {
            failed.to.as_ref().map(|to| MoveTask { task_id: failed.link.task_id.clone(), status_id: to.id.clone(), even_if_others_open: false })
        });
        self.run(session_id, Request { entry: failed, tick, asked: Asked::Retry, own: None }).await
    }

    /// Give the task back the status it had before change `id`, if it still
    /// has the one Automatic set.
    pub async fn undo(&self, session_id: &str, id: &str) -> Result<(), MoveReason> {
        let done = self.saved(session_id, id).await?;
        let account = done.link.account.clone();
        let _turn = self.state.locks.hold(&done.link.task_id).await;
        let done = self.saved(session_id, id).await?;
        let (Some(from), Some(to), true) = (done.from.clone(), done.to.clone(), done.can_undo()) else {
            return Err(MoveReason::StatusChanged);
        };
        let (session, link) = (session_id.to_string(), done.link.clone());
        read_reason(move || check_account(&session, &link)).await?;
        let decide = |standing: &TaskStanding| Ok(check_picked(standing, &from.id, &to.id)?.status.clone());
        let change = change_status(self.client, &account, &done.link.task_id, decide, |_, _| async {
            self.save_sending(session_id, done.next(MoveStep::Undoing)).await
        });
        let last = match change.await {
            StatusChange::Done { .. } => done.next(MoveStep::Undone),
            // An undo that arrived although its answer was lost.
            StatusChange::Stopped { stopped: Stopped { reason: MoveReason::AlreadyThere, .. }, .. } => done.next(MoveStep::Undone),
            StatusChange::Stopped { stopped, .. } => done.next(MoveStep::UndoFailed).because(stopped.reason),
            StatusChange::Unread(error) | StatusChange::Failed { error, .. } => {
                note_failure(&account, error.kind);
                done.next(MoveStep::UndoFailed).because(error.kind.into())
            }
            StatusChange::Unconfirmed { .. } => done.next(MoveStep::UndoFailed).because(MoveReason::TimedOut),
        };
        let reason = last.reason;
        self.log.record(session_id, last).await;
        reason.map_or(Ok(()), Err)
    }

    /// Every change of session `session_id`'s tasks, oldest first. A press
    /// that waits for its merge is among them.
    pub async fn shown(&self, session_id: &str) -> Result<Vec<ShownMove>, String> {
        let id = session_id.to_string();
        let (found, waiting) = read(move || {
            let events = events_of(&id)?;
            // A press that cannot be checked waits for nothing that is known.
            let waiting = current_press(&id, &events).unwrap_or_default().map(|press| press.id);
            Ok((moves(&events), waiting))
        })
        .await?;
        Ok(found
            .into_iter()
            .map(|entry| {
                let runs = self.state.locks.is_held(&entry.link.task_id);
                ShownMove {
                    can_retry: entry.can_retry() && !(runs && entry.step == MoveStep::Sending),
                    can_undo: entry.can_undo() && !(runs && entry.step == MoveStep::Undoing),
                    can_answer: entry.step == MoveStep::Offered,
                    is_waiting: waiting.as_ref() == Some(&entry.id),
                    entry,
                }
            })
            .collect())
    }

    /// Set the status of a task by hand, in any direction, if it still has
    /// the status `shown` that the user saw. To undo it, call this again with
    /// the two statuses swapped.
    pub async fn pick(&self, ident: &str, task_id: &str, status_id: &str, shown: &str) -> Result<PickedStatus, TaskError> {
        if !tasks_are_on().map_err(TaskError::failed)? {
            return Err(TaskError::failed("The Tasks plugin is off. Turn it on to change a task."));
        }
        let account = crate::core::tasks::chosen_tracker(ident)?.account().to_string();
        let _turn = self.state.locks.hold(task_id).await;
        let decide = |standing: &TaskStanding| Ok(check_picked(standing, status_id, shown)?.status.clone());
        let still = || async {
            match crate::core::tasks::chosen_tracker(ident) {
                Ok(tracker) if tracker.account() == account => Ok(()),
                _ => Err(MoveReason::SettingsChanged),
            }
        };
        match change_status(self.client, &account, task_id, decide, |_, _| still()).await {
            StatusChange::Done { from, to } => Ok(PickedStatus::Changed { from, to }),
            StatusChange::Stopped { stopped, now } => Ok(PickedStatus::Unchanged { reason: stopped.reason, now }),
            StatusChange::Unconfirmed { from, to } => Ok(PickedStatus::Unconfirmed { from, to }),
            StatusChange::Unread(error) | StatusChange::Failed { error, .. } => {
                note_failure(&account, error.kind);
                Err(error)
            }
        }
    }

    /// What the tick box beside a button needs, for the task of `link` in the
    /// project `ident`. `session_id` is the session the button is about,
    /// `None` for one that is about to start. `Ok(None)` when nothing would
    /// change: the plugin or the setting is off, or nothing is chosen.
    pub async fn offer(&self, ident: &str, session_id: Option<&str>, link: &TaskLink, trigger: MoveTrigger) -> Result<Option<MoveOffer>, TaskError> {
        let Ok(allowed) = settings_for(ident, link) else { return Ok(None) };
        if *allowed.updates.target(trigger) == EventTarget::NoChange {
            return Ok(None);
        }
        // A screen can ask again and again without a click of the user.
        if is_locked(&allowed.account) {
            return Err(TaskError::new(
                TaskErrorKind::SecretStore,
                "Automatic could not get the tracker's API key from the system's secret store. Open Tasks to try again.",
            ));
        }
        let held = self.held_back(session_id, link, trigger, OwnWork::Files).await;
        let standing = self.client.task_standing(&allowed.account, &link.task_id).await.inspect_err(|e| note_failure(&allowed.account, e.kind))?;
        let found = target_of(trigger, allowed.updates.target(trigger), &standing.team).map(|target| target.status.clone());
        let (to, reason) = match found {
            Err(MoveReason::NoChange) => return Ok(None),
            Err(reason) => (None, Some(reason)),
            Ok(to) => (Some(to), None),
        };
        let blocked = match &to {
            Some(to) => standing.team.find(&to.id).and_then(|target| check_event_move(&standing, target).err()),
            None => reason,
        };
        let asks = allowed.updates.mode == StatusUpdateMode::Offer;
        let show = asks && blocked.is_none();
        let move_task = to.as_ref().filter(|_| show).map(|to| MoveTask {
            task_id: link.task_id.clone(),
            status_id: to.id.clone(),
            even_if_others_open: held.is_some(),
        });
        Ok(Some(MoveOffer {
            show,
            mode: allowed.updates.mode,
            ticked: show && held.is_none(),
            reason: blocked.or(held),
            from: standing.status,
            to,
            move_task,
        }))
    }

    // ── One change ───────────────────────────────────────────────────────

    /// Make one change, or find why not. `Err` says that the settings, the
    /// link or the entry do not allow it, and nothing was sent or saved.
    async fn run(&self, session_id: &str, request: Request) -> Result<(), MoveReason> {
        let Request { entry, tick, asked, own } = request;
        let (trigger, link) = (entry.trigger, entry.link.clone());
        let allowed = self.allowed(session_id, &link).await?;
        let target = allowed.updates.target(trigger).clone();
        if target == EventTarget::NoChange {
            return Err(MoveReason::NoChange);
        }
        if tick.as_ref().is_some_and(|tick| tick.task_id != link.task_id) {
            return Err(MoveReason::SettingsChanged);
        }
        let may_ask = matches!(asked, Asked::EventOffer | Asked::Retry);
        if allowed.updates.mode == StatusUpdateMode::Offer && tick.is_none() && !may_ask {
            return Ok(());
        }
        let _turn = self.state.locks.hold(&link.task_id).await;
        let Some(entry) = self.still_open(session_id, entry, asked).await? else { return Ok(()) };
        if !asked.by_user_now() && is_locked(&link.account) {
            self.log.record(session_id, entry.next(MoveStep::Failed).because(MoveReason::SecretStore)).await;
            return Ok(());
        }
        // A try before this one that may have arrived. If it did, that was
        // Automatic's change, and can be undone.
        let sent = (asked == Asked::Retry && matches!(entry.step, MoveStep::Sending | MoveStep::Unconfirmed))
            .then(|| entry.from.clone().zip(entry.to.clone()))
            .flatten();
        let arrived = |now: &TaskStatus| sent.as_ref().is_some_and(|(_, to)| to.id == now.id);
        let unread = if sent.is_some() { MoveStep::Unconfirmed } else { MoveStep::Failed };
        let own = own.map_or_else(|| OwnWork::All(entry.commits.clone()), OwnWork::Known);
        // Kept with every step, so a retry knows what the user agreed to.
        let entry = TaskMove { tick: tick.clone().filter(|_| asked != Asked::Retry || entry.tick.is_some()), ..entry };
        let accepted = tick.as_ref().is_some_and(|tick| tick.even_if_others_open);
        // Before the task is read, because git can take longer than a read
        // stays fresh.
        let held = if accepted { None } else { self.held_back(Some(session_id), &link, trigger, own).await };
        let never_asked = allowed.updates.mode == StatusUpdateMode::Offer && tick.is_none();
        let offers = asked == Asked::EventOffer || (asked == Asked::Retry && (never_asked || held.is_some()));
        let decide = |standing: &TaskStanding| match arrived(&standing.status) {
            true => Err(MoveReason::AlreadyThere.into()),
            false => decide(standing, trigger, &target, tick.as_ref(), held.filter(|_| !offers)),
        };
        let stopped_entry = |entry: &TaskMove, stopped: Stopped, now: &TaskStatus| match &sent {
            Some((from, to)) if arrived(now) => Some(TaskMove { from: Some(from.clone()), to: Some(to.clone()), ..entry.next(MoveStep::Done) }),
            _ => stopped_entry(entry, stopped, now),
        };
        if offers {
            // An answer to this question is a new consent.
            let entry = TaskMove { tick: None, ..entry };
            let asks = match self.client.task_standing(&link.account, &link.task_id).await {
                Err(error) => {
                    note_failure(&link.account, error.kind);
                    Some(entry.next(unread).because(error.kind.into()))
                }
                Ok(standing) => match decide(&standing) {
                    Ok(to) => Some(TaskMove { reason: held, ..entry.next(MoveStep::Offered).between(Some(&standing.status), Some(&to)) }),
                    Err(stopped) => stopped_entry(&entry, stopped, &standing.status),
                },
            };
            if let Some(asks) = asks {
                self.log.record(session_id, asks).await;
            }
            return Ok(());
        }
        let before_write = |from: TaskStatus, to: TaskStatus| {
            let (entry, allowed, link) = (&entry, &allowed, &link);
            async move {
                // The read took time, and the user can have changed any of it.
                if self.allowed(session_id, link).await.as_ref() != Ok(allowed) {
                    return Err(MoveReason::SettingsChanged);
                }
                self.save_sending(session_id, entry.next(MoveStep::Sending).between(Some(&from), Some(&to))).await
            }
        };
        let change = change_status(self.client, &link.account, &link.task_id, decide, before_write).await;
        let last = match change {
            StatusChange::Done { from, to } => Some(entry.next(MoveStep::Done).between(Some(&from), Some(&to))),
            StatusChange::Stopped { stopped, now } => stopped_entry(&entry, stopped, &now),
            StatusChange::Unread(error) => {
                note_failure(&link.account, error.kind);
                // Keeps the statuses of the try before this one.
                Some(entry.next(unread).because(error.kind.into()))
            }
            StatusChange::Failed { error, from, to } => {
                note_failure(&link.account, error.kind);
                Some(entry.next(MoveStep::Failed).because(error.kind.into()).between(Some(&from), Some(&to)))
            }
            StatusChange::Unconfirmed { from, to } => {
                Some(entry.next(MoveStep::Unconfirmed).because(MoveReason::TimedOut).between(Some(&from), Some(&to)))
            }
        };
        if let Some(last) = last {
            self.log.record(session_id, last).await;
        }
        Ok(())
    }

    /// The entry to go on with, now that the task's lock is held, or `None`
    /// when the change was dealt with meanwhile.
    async fn still_open(&self, session_id: &str, entry: TaskMove, asked: Asked) -> Result<Option<TaskMove>, MoveReason> {
        let id = session_id.to_string();
        read(move || {
            let events = events_of(&id)?;
            Ok(match asked {
                Asked::Event | Asked::EventOffer => {
                    let before = is_dealt_with(&events, entry.trigger, &entry.link, entry.merge_commit.as_deref());
                    Ok((!before).then_some(entry))
                }
                Asked::Press => Ok(pending_press(&events).filter(|press| press.id == entry.id)),
                Asked::Answer => match find_move(&events, &entry.id) {
                    Some(found) if found.step == MoveStep::Offered => Ok(Some(found)),
                    _ => Err(MoveReason::StatusChanged),
                },
                Asked::Retry => match find_move(&events, &entry.id) {
                    Some(found) if found.can_retry() => Ok(Some(found)),
                    _ => Err(MoveReason::StatusChanged),
                },
            })
        })
        .await
        .map_err(|e| unreadable(session_id, &e))?
    }

    /// Save `entry` and make sure it is in the transcript. Without that proof
    /// the change could go out again after a restart, so it is not sent.
    async fn save_sending(&self, session_id: &str, entry: TaskMove) -> Result<(), MoveReason> {
        self.log.record(session_id, entry.clone()).await;
        match self.saved(session_id, &entry.id).await {
            Ok(saved) if saved == entry => Ok(()),
            _ => Err(MoveReason::Failed),
        }
    }

    async fn saved(&self, session_id: &str, id: &str) -> Result<TaskMove, MoveReason> {
        let (session, wanted) = (session_id.to_string(), id.to_string());
        let found = read(move || Ok(find_move(&events_of(&session)?, &wanted))).await;
        found.map_err(|e| unreadable(session_id, &e))?.ok_or(MoveReason::StatusChanged)
    }

    async fn allowed(&self, session_id: &str, link: &TaskLink) -> Result<Allowed, MoveReason> {
        let (session, link) = (session_id.to_string(), link.clone());
        read_reason(move || {
            let record = load(&session)?;
            // A session has one task at a time, and this was about another.
            if !record.task_link.as_ref().is_some_and(|now| same_task(now, &link)) {
                return Err(MoveReason::SettingsChanged);
            }
            settings_for(&ident_of(&record)?, &link)
        })
        .await
    }

    /// Why other work says the task may not be there yet: a session other
    /// than `session_id` with the same task, or for a merge, what the session
    /// itself has left, from `own`.
    async fn held_back(&self, session_id: Option<&str>, link: &TaskLink, trigger: MoveTrigger, own: OwnWork) -> Option<MoveReason> {
        let (session, link) = (session_id.map(str::to_string), link.clone());
        let held = read(move || {
            let own = match (&session, trigger) {
                (Some(session), MoveTrigger::Merge) => own_work_left(session, &own)?,
                _ => None,
            };
            if own.is_some() {
                return Ok(own);
            }
            Ok(others_hold_back(session.as_deref(), &link)?.then_some(MoveReason::OtherSessionOpen))
        });
        or_unread(held.await)
    }
}

/// The last step of `entry`, which `reason` kept from being tried.
fn refused(entry: &TaskMove, reason: MoveReason) -> TaskMove {
    let step = if reason == MoveReason::Failed { MoveStep::Failed } else { MoveStep::Skipped };
    entry.next(step).because(reason)
}

/// `found`, or that it could not be read, which holds a change back too.
fn or_unread(found: Result<Option<MoveReason>, String>) -> Option<MoveReason> {
    found.unwrap_or_else(|e| {
        eprintln!("[automatic] could not read the other work of a task: {}", e);
        Some(MoveReason::WorkUnread)
    })
}

/// Why what session `session_id` itself has left holds its merge back. Blocks
/// on git, unless `own` is known.
fn own_work_left(session_id: &str, own: &OwnWork) -> Result<Option<MoveReason>, String> {
    let (pressed, with_commits) = match own {
        OwnWork::Known(reason) => return Ok(*reason),
        OwnWork::Files => (&[][..], false),
        OwnWork::All(pressed) => (pressed.as_slice(), true),
    };
    let record = TranscriptStore::default_location()?.load_record(session_id)?;
    let left = leftovers(&record, &project_of(&record)?, pressed)?;
    Ok((left.files || (with_commits && left.commits)).then_some(MoveReason::OwnWorkLeft))
}

/// The status an event moves the task of `standing` to. `held` is why other
/// work holds it back.
fn decide(
    standing: &TaskStanding,
    trigger: MoveTrigger,
    chosen: &EventTarget,
    tick: Option<&MoveTask>,
    held: Option<MoveReason>,
) -> Result<TaskStatus, Stopped> {
    let target = target_of(trigger, chosen, &standing.team)?;
    let to = target.status.clone();
    let stopped = |reason| Stopped { reason, to: Some(to.clone()) };
    // Another task has the id only if the answer is of another one.
    if tick.is_some_and(|tick| tick.status_id != to.id || tick.task_id != standing.task_id) {
        return Err(stopped(MoveReason::SettingsChanged));
    }
    check_event_move(standing, target).map_err(stopped)?;
    held.map_or(Ok(to.clone()), |reason| Err(stopped(reason)))
}

/// The entry for a change that was not sent, or `None` when nothing was
/// chosen for it, which is worth a line only after a ticked box.
fn stopped_entry(entry: &TaskMove, stopped: Stopped, now: &TaskStatus) -> Option<TaskMove> {
    let step = match stopped.reason {
        MoveReason::NoChange if entry.tick.is_none() => return None,
        MoveReason::AlreadyThere => MoveStep::AlreadyThere,
        // "Sending" could not be saved.
        MoveReason::Failed => MoveStep::Failed,
        _ => MoveStep::Skipped,
    };
    let stays = entry.next(step).between(Some(now), stopped.to.as_ref());
    Some(if step == MoveStep::AlreadyThere { stays } else { stays.because(stopped.reason) })
}

/// The commit that one of Automatic's own merges left, from the events it
/// recorded, when it merged anything. A merge of what was merged before
/// names no commit, and is no proof of new work.
pub fn merged_commit(events: &[SessionEvent]) -> Option<String> {
    events.iter().rev().find_map(|event| {
        let event = match event {
            SessionEvent::InRepository { event, .. } => event,
            other => other,
        };
        match event {
            SessionEvent::GitActed { action: SessionGitAction::Merge, commit, .. } => commit.clone(),
            _ => None,
        }
    })
}

/// Whether `events`, from a merge by Automatic, say that all of the work was
/// merged before. A merge that stopped for another reason says so itself.
pub fn was_merged_before(events: &[SessionEvent]) -> bool {
    let inner = |event: &'_ SessionEvent| match event {
        SessionEvent::InRepository { event, .. } => (**event).clone(),
        other => other.clone(),
    };
    !events.is_empty()
        && events.iter().map(inner).all(|event| {
            matches!(
                event,
                SessionEvent::GitActed { action: SessionGitAction::Merge, commit: None, .. }
                    | SessionEvent::GitStopped { action: SessionGitAction::Merge, reason: GitStopReason::NothingToDo, .. }
            )
        })
}

// ── Reads of this machine ────────────────────────────────────────────────

async fn read<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    run_blocking(work).await?
}

async fn read_reason<T: Send + 'static>(work: impl FnOnce() -> Result<T, MoveReason> + Send + 'static) -> Result<T, MoveReason> {
    run_blocking(work).await.map_err(|_| MoveReason::Failed)?
}

fn unreadable(session_id: &str, error: &str) -> MoveReason {
    eprintln!("[automatic] could not read the task changes of session {}: {}", session_id, error);
    MoveReason::Failed
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn parsed(time: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(time).ok().map(|time| time.to_utc())
}

fn load(session_id: &str) -> Result<SessionRecord, MoveReason> {
    TranscriptStore::default_location().and_then(|store| store.load_record(session_id)).map_err(|e| unreadable(session_id, &e))
}

fn events_of(session_id: &str) -> Result<Vec<SessionEvent>, String> {
    Ok(TranscriptStore::default_location()?.read_events(session_id)?.into_iter().map(|saved| saved.event).collect())
}

fn ident_of(record: &SessionRecord) -> Result<String, MoveReason> {
    crate::core::canonical_project_ident(&record.project).map_err(|_| MoveReason::SettingsChanged)
}

fn project_of(record: &SessionRecord) -> Result<crate::core::Project, String> {
    super::rail::read_project(&crate::core::canonical_project_ident(&record.project)?)
}

/// The task a change for session `session_id` is about. None for a run of an
/// orchestrator or a review, whose work is another session's.
fn linked_task(session_id: &str) -> Result<Option<TaskLink>, String> {
    let record = TranscriptStore::default_location()?.load_record(session_id)?;
    Ok(has_own_work(&record).then_some(record.task_link).flatten())
}

fn has_own_work(record: &SessionRecord) -> bool {
    record.orchestrator_run.is_none() && record.reviews.is_none()
}

/// The settings of the project `ident`, when they allow a change of the task
/// of `link`.
fn settings_for(ident: &str, link: &TaskLink) -> Result<Allowed, MoveReason> {
    let (tracker, updates) = tracker_of(ident, link)?;
    match updates.mode {
        StatusUpdateMode::Never => Err(MoveReason::Never),
        _ => Ok(Allowed { account: tracker.account().to_string(), updates }),
    }
}

fn tracker_of(ident: &str, link: &TaskLink) -> Result<(TaskTracker, StatusUpdates), MoveReason> {
    if !tasks_are_on().map_err(|_| MoveReason::Failed)? {
        return Err(MoveReason::PluginOff);
    }
    let found = read_status_updates(ident).map_err(|error| MoveReason::from(error.kind))?;
    found.filter(|(tracker, _)| link.uses(tracker)).ok_or(MoveReason::SettingsChanged)
}

/// Whether the project of session `session_id` still uses the account of
/// `link`. An undo needs no more: the user asks for it.
fn check_account(session_id: &str, link: &TaskLink) -> Result<(), MoveReason> {
    tracker_of(&ident_of(&load(session_id)?)?, link).map(|_| ())
}

/// Whether a session other than `session_id` with the task of `link` has work
/// that is not known to be merged. Uses the rule of "Out of step". Sessions
/// of every project count, since two projects can share a tracker's project.
fn others_hold_back(session_id: Option<&str>, link: &TaskLink) -> Result<bool, String> {
    let store = TranscriptStore::default_location()?;
    for record in store.list_records()? {
        let same = record.task_link.as_ref().is_some_and(|other| same_issue(other, link));
        if !same || Some(record.id.as_str()) == session_id {
            continue;
        }
        // A session can outlive its project. Nothing can merge its work then.
        // A project that is there and cannot be read fails the check.
        let Some(ident) = crate::core::resolve_project_ident(&record.project)? else { continue };
        let project = super::rail::read_project(&ident)?;
        let events = || Ok(store.read_events(&record.id)?.into_iter().map(|saved| saved.event).collect());
        if holds_back(session_work(&record, &project, events).state, record.archived) {
            return Ok(true);
        }
    }
    Ok(false)
}

// ── Presses ──────────────────────────────────────────────────────────────

/// What a check finds of a session's press.
enum PressState {
    /// There is none that counts.
    None,
    /// Its commits are not merged yet.
    Waiting,
    Merged(Box<TaskMove>),
}

/// The entry for a press in session `session_id` with the box `tick`, when
/// it has a change to make later. `Ok(Err(..))` is the entry that says why a
/// ticked box changes nothing. Blocks on git.
fn read_press(session_id: &str, tick: Option<MoveTask>) -> Result<Result<Option<TaskMove>, TaskMove>, String> {
    let Some(link) = linked_task(session_id)? else { return Ok(Ok(None)) };
    let record = TranscriptStore::default_location()?.load_record(session_id)?;
    let entry = TaskMove { tick: tick.clone(), ..TaskMove::new(new_id(), MoveTrigger::Merge, link.clone(), MoveStep::Pressed) };
    let allowed = match ident_of(&record).and_then(|ident| settings_for(&ident, &link)) {
        Ok(allowed) => allowed,
        Err(reason) => return Ok(Err(entry.next(MoveStep::Skipped).because(reason))),
    };
    if allowed.updates.on_merge == EventTarget::NoChange {
        return Ok(Err(entry.next(MoveStep::Skipped).because(MoveReason::NoChange)));
    }
    match &tick {
        Some(tick) if tick.task_id != link.task_id => {
            return Ok(Err(entry.next(MoveStep::Skipped).because(MoveReason::SettingsChanged)));
        }
        None if allowed.updates.mode == StatusUpdateMode::Offer => return Ok(Ok(None)),
        _ => {}
    }
    let ToMerge { commits, unread } = commits_to_merge(&record, &project_of(&record)?)?;
    if !commits.is_empty() {
        return Ok(Ok(Some(TaskMove { commits, ..entry })));
    }
    if tick.is_none() {
        return Ok(Ok(None));
    }
    // No commit can prove a later merge, so the box changes nothing.
    let reason = if unread { MoveReason::WorkUnread } else { MoveReason::NothingToMerge };
    Ok(Err(entry.next(MoveStep::Skipped).because(reason)))
}

/// The press in `events`, session `session_id`'s transcript, when it still
/// counts.
fn current_press(session_id: &str, events: &[SessionEvent]) -> Result<Option<TaskMove>, String> {
    let Some(press) = pending_press(events) else { return Ok(None) };
    let Some(record) = TranscriptStore::default_location()?.find_record(session_id)? else { return Ok(None) };
    let Some(link) = record.task_link.clone() else { return Ok(None) };
    let Ok(allowed) = ident_of(&record).and_then(|ident| settings_for(&ident, &link)) else { return Ok(None) };
    let linked_at = record.task_linked_at.as_deref().and_then(parsed);
    let counts = same_task(&press.link, &link)
        && press_is_current(&press, Utc::now(), &[linked_at, allowed.updates.since])
        // Nothing can prove a merge into a branch whose name was not saved.
        && press.commits.iter().all(|commit| commit.into.is_some());
    Ok(counts.then_some(press))
}

/// The press of session `session_id`, when it still counts. Blocks on git.
fn merged_press(session_id: &str) -> Result<PressState, String> {
    let Some(press) = current_press(session_id, &events_of(session_id)?)? else { return Ok(PressState::None) };
    let record = TranscriptStore::default_location()?.load_record(session_id)?;
    Ok(match are_merged(&press.commits, &record, &project_of(&record)?)? {
        true => PressState::Merged(Box::new(press)),
        false => PressState::Waiting,
    })
}

// ── Pull requests ────────────────────────────────────────────────────────

/// A session whose pull request was opened for its task.
struct OpenedPull {
    session_id: String,
    link: TaskLink,
    updates: StatusUpdates,
}

/// The sessions with a task that one of `pulls` was opened for, after the
/// link was made and the settings were last changed. `drafts` says when each
/// pull request was last seen as a draft: one marked ready after that counts
/// as opened then. Blocks.
fn sessions_with_pull(pulls: &[PullSummary], drafts: &HashMap<(String, u64), DateTime<Utc>>) -> Result<Vec<OpenedPull>, String> {
    if pulls.is_empty() || !tasks_are_on()? {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for record in TranscriptStore::default_location()?.list_records()? {
        // A link from before the time was kept cannot say which came first.
        let (Some(link), Some(linked_at)) = (record.task_link.clone(), record.task_linked_at.as_deref().and_then(parsed)) else {
            continue;
        };
        let own: Vec<&PullSummary> = pulls.iter().filter(|pull| has_own_work(&record) && is_pull_of(pull, &record)).collect();
        if own.is_empty() {
            continue;
        }
        let Ok(allowed) = ident_of(&record).and_then(|ident| settings_for(&ident, &link)) else { continue };
        let from = allowed.updates.since.map_or(linked_at, |since| since.max(linked_at));
        let opened = |pull: &&PullSummary| {
            let times = [parsed(&pull.created_at), drafts.get(&(pull.repo.clone(), pull.number)).copied()];
            !pull.is_draft && times.into_iter().flatten().any(|at| at >= from)
        };
        if own.iter().any(opened) {
            found.push(OpenedPull { session_id: record.id.clone(), link, updates: allowed.updates });
        }
    }
    Ok(found)
}

/// Whether `pull` is from the branch Automatic made for `record`'s session,
/// and not one the session was started to work on. As `authorSessionFor` in
/// `src/plugins/github-prs/logic.ts`.
fn is_pull_of(pull: &PullSummary, record: &SessionRecord) -> bool {
    // A fork's branch can have any name.
    if pull.is_cross_repository || record.external_ref.as_deref() == Some(format!("{}#{}", pull.repo, pull.number).as_str()) {
        return false;
    }
    let mut here = pull.projects.iter().filter(|project| project.key == record.project || project.name == record.project);
    if record.repositories.is_empty() {
        return record.worktree_branch.as_deref() == Some(pull.head_ref.as_str()) && here.next().is_some();
    }
    here.any(|project| {
        record.repositories.iter().any(|repository| {
            repository.branch.as_deref() == Some(pull.head_ref.as_str()) && project.repository.as_deref() == Some(repository.name.as_str())
        })
    })
}

#[cfg(test)]
#[path = "task_moves_tests.rs"]
mod tests;
