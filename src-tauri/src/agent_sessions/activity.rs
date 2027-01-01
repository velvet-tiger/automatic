//! What a running session is doing, for the session list.
//!
//! The registry steps an [`Activity`] with every event a session emits, so
//! the list can show which sessions need the user without opening each one.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::events::{BackgroundTask, SessionEvent, SubagentStatus, TurnStop};
use super::pause::paused_after;
use super::work_type_requests::is_switch;

/// What a running session is doing now. The session list ranks Question and
/// NeedsApproval first, then Waiting, then Working. The declaration order does not set the rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionActivity {
    /// The agent asked the user a question and waits for the answer.
    Question,
    /// The agent waits for the user to allow or deny an action.
    NeedsApproval,
    /// The agent is working on a turn, or a subagent it started is still
    /// running after the turn ended.
    Working,
    /// No turn or subagent is running. The agent waits for the user's next
    /// message, or for a background task such as a shell command to end.
    /// See [`Activity::background_tasks`].
    Waiting,
}

/// A change in a session that the user should hear about, because the
/// session now waits for them. The GUI turns it into a system notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attention {
    /// A turn ran to its end. The agent waits for the next message.
    TurnFinished,
    /// A turn ended on an error. The agent waits for the next message.
    TurnFailed,
    /// The agent waits for the user to allow or deny an action.
    NeedsApproval,
    /// The agent asked the user a question.
    Question,
}

/// Whether `event`, which moved a session from `before` to `after`, calls
/// for the user. Only a change of state counts, so a second request while
/// one is open, or a session that resumes in Waiting, stays quiet. A turn
/// the user cancelled stays quiet too: the user is already there. Both
/// states are the agent's own ([`Activity::agent_state`]), so an open
/// session request hides none of this. Each session request, proposed move,
/// work type request and server start request calls for the user by itself, whatever the agent
/// is doing.
pub fn attention_for(before: SessionActivity, after: SessionActivity, event: &SessionEvent) -> Option<Attention> {
    if matches!(event, SessionEvent::SessionRequested { .. } | SessionEvent::MoveRequested { .. } | SessionEvent::WorkTypeRequested { .. } | SessionEvent::ServerStartRequested { .. }) {
        return Some(Attention::NeedsApproval);
    }
    if before == after {
        return None;
    }
    match (event, after) {
        (SessionEvent::QuestionAsked { .. }, SessionActivity::Question) => Some(Attention::Question),
        (SessionEvent::PermissionRequested { .. }, SessionActivity::NeedsApproval) => Some(Attention::NeedsApproval),
        (SessionEvent::TurnEnded { stop, .. }, SessionActivity::Waiting) if before == SessionActivity::Working => {
            match stop {
                TurnStop::Completed => Some(Attention::TurnFinished),
                TurnStop::Failed => Some(Attention::TurnFailed),
                TurnStop::Cancelled => None,
            }
        }
        _ => None,
    }
}

/// How long a background task can count as one the agent waits for. A
/// longer one is taken for a server, which never ends by itself.
pub const TASK_WAIT_LIMIT: chrono::Duration = chrono::Duration::minutes(10);

/// An open background task, and what tells a wait from a server. The agent
/// CLI does not say which a task is.
#[derive(Debug, Clone, PartialEq)]
struct OpenTask {
    task: BackgroundTask,
    /// When it was first listed, as RFC 3339.
    opened: String,
    /// It was open when a message arrived between turns.
    open_at_prompt: bool,
    /// It was still open when the turn that message started ended.
    outlasted_turn: bool,
}

impl OpenTask {
    /// Whether the agent may still be waiting for the task at `now`. An
    /// unreadable time counts as no time passed.
    fn awaited(&self, now: &str) -> bool {
        let parse = |text: &str| chrono::DateTime::parse_from_rfc3339(text).ok();
        let expired = parse(&self.opened).zip(parse(now)).is_some_and(|(opened, now)| now - opened >= TASK_WAIT_LIMIT);
        !self.outlasted_turn && !expired
    }
}

/// What a session's transcript still holds open for the user, for a session
/// that resumes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenRequests {
    /// The ids of the session requests, the proposed move and the dev
    /// servers to start.
    pub ids: Vec<String>,
    /// The agent asked for another work type.
    pub work_type: bool,
}

/// The open requests, turn state and running subagents of one running
/// session.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    turn_active: bool,
    /// Ids of the subagents whose latest update says they are running.
    /// Claude and Codex let a subagent run on after the turn that started
    /// it has ended, so the session is still at work.
    subagents: HashSet<String>,
    /// Open background tasks that are not subagents, such as shell
    /// commands. They do not change the state: one can run for hours, such
    /// as a dev server, and the session would never call for the user.
    background_tasks: Vec<OpenTask>,
    /// Open approvals and questions, by request id, with the subagent
    /// that asked. `None`: the main agent asked.
    approvals: HashMap<String, Option<String>>,
    questions: HashMap<String, Option<String>>,
    /// New sessions and dev servers the agent asked the user to start, and
    /// the move it proposed, by request id. They wait for the user past the end of the turn.
    session_requests: HashSet<String>,
    /// The agent asked for another work type, and the user has not answered.
    /// Apart from `session_requests`, because a switch closes it by no id.
    work_type_requested: bool,
    /// A failed turn waits to be retried, so the agent carries on by itself.
    retry_pending: bool,
    /// The user paused the session, so a turn that ends is no news to them.
    paused: bool,
    /// When [`Activity::state`] last changed, as RFC 3339.
    since: String,
}

impl Activity {
    /// A session that has just started, at `now`.
    pub fn new(now: &str) -> Self {
        Self {
            turn_active: false,
            subagents: HashSet::new(),
            background_tasks: Vec::new(),
            approvals: HashMap::new(),
            questions: HashMap::new(),
            session_requests: HashSet::new(),
            work_type_requested: false,
            retry_pending: false,
            paused: false,
            since: now.to_string(),
        }
    }

    /// This activity with `open`, the requests the transcript still holds
    /// open. For a session that resumes.
    pub fn with_open_requests(self, open: OpenRequests) -> Self {
        let session_requests = self.session_requests.iter().cloned().chain(open.ids).collect();
        Self { session_requests, work_type_requested: self.work_type_requested || open.work_type, ..self }
    }

    /// This activity for a session that starts `paused`, such as one that
    /// resumes after the app restarted.
    pub fn starting_paused(self, paused: bool) -> Self {
        Self { paused, ..self }
    }

    /// The most urgent thing the session is doing.
    pub fn state(&self) -> SessionActivity {
        match self.agent_state() {
            SessionActivity::Working | SessionActivity::Waiting if !self.session_requests.is_empty() || self.work_type_requested => {
                SessionActivity::NeedsApproval
            }
            state => state,
        }
    }

    /// [`Activity::state`] without the session requests, which hold up
    /// nothing the agent does. For asking whether the CLI can be stopped.
    pub fn agent_state(&self) -> SessionActivity {
        if !self.questions.is_empty() {
            SessionActivity::Question
        } else if !self.approvals.is_empty() {
            SessionActivity::NeedsApproval
        } else if self.turn_active || !self.subagents.is_empty() {
            SessionActivity::Working
        } else {
            SessionActivity::Waiting
        }
    }

    /// Whether the agent has work a pause can stop: a turn, a subagent, a
    /// background task or a retry that waits. A question left open after its turn is not work.
    pub fn has_work(&self) -> bool {
        self.turn_active || !self.subagents.is_empty() || !self.background_tasks.is_empty() || self.retry_pending
    }

    /// Whether a failed turn waits to be retried.
    pub fn retry_pending(&self) -> bool {
        self.retry_pending
    }

    /// Whether a turn is in progress. A session can be at work with no turn,
    /// when a subagent runs on after its turn ended. Cancelling does nothing then.
    pub fn turn_active(&self) -> bool {
        self.turn_active
    }

    /// When the state last changed.
    pub fn since(&self) -> &str {
        &self.since
    }

    /// How many background tasks that are not subagents are open. The
    /// agent starts a turn by itself when one ends, so a Waiting session
    /// with open tasks is not only waiting for the user.
    pub fn background_tasks(&self) -> usize {
        self.background_tasks.len()
    }

    /// How many of [`Activity::background_tasks`] the agent may be waiting
    /// for at `now`. A task stops counting once it outlasts a turn that a
    /// later message started, or after [`TASK_WAIT_LIMIT`].
    pub fn awaited_background_tasks(&self, now: &str) -> usize {
        self.background_tasks.iter().filter(|open| open.awaited(now)).count()
    }

    /// What each open background task is, in the agent's order.
    pub fn background_task_descriptions(&self) -> Vec<String> {
        self.background_tasks.iter().map(|open| open.task.description.clone()).collect()
    }

    /// The agent's own id of each open background task, however old.
    pub fn background_task_ids(&self) -> BTreeSet<String> {
        self.background_tasks.iter().map(|open| open.task.id.clone()).collect()
    }

    /// Replace the open tasks with `tasks`, keeping what is known about
    /// the ones that were open already.
    fn set_background_tasks(&mut self, tasks: &[BackgroundTask], now: &str) {
        let known = std::mem::take(&mut self.background_tasks);
        self.background_tasks = tasks
            .iter()
            .map(|task| match known.iter().find(|open| open.task.id == task.id) {
                Some(open) => OpenTask { task: task.clone(), ..open.clone() },
                None => OpenTask { task: task.clone(), opened: now.to_string(), open_at_prompt: false, outlasted_turn: false },
            })
            .collect();
    }

    /// The ids of the subagents that are running now, sorted so callers
    /// get the same order for the same set.
    pub fn running_subagents(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.subagents.iter().cloned().collect();
        ids.sort();
        ids
    }

    /// Take one event the session emitted at `now`. Returns what the user
    /// should hear about, if the event left the session waiting for them. A
    /// finished turn stays quiet while paused: the user asked for it to stop.
    pub fn apply(&mut self, event: &SessionEvent, now: &str) -> Option<Attention> {
        let before = self.state();
        let agent_before = self.agent_state();
        match event {
            SessionEvent::UserPrompt { origin, .. } => {
                self.paused = paused_after(origin.as_ref());
                if is_switch(event) {
                    self.work_type_requested = false;
                }
                // A message that joins a running turn says nothing about a
                // task that same turn started.
                if !self.turn_active {
                    self.background_tasks.iter_mut().for_each(|open| open.open_at_prompt = true);
                }
            }
            SessionEvent::TurnStarted => {
                self.turn_active = true;
                self.retry_pending = false;
            }
            SessionEvent::RetryScheduled { .. } => self.retry_pending = true,
            SessionEvent::RetryCancelled => self.retry_pending = false,
            SessionEvent::SubagentUpdated { subagent_id, status, .. } => {
                if *status == SubagentStatus::Running {
                    self.subagents.insert(subagent_id.clone());
                } else {
                    self.subagents.remove(subagent_id);
                    // The protocols withdraw an ended subagent's requests.
                    // Dropping them here too keeps a missed withdrawal from
                    // leaving the session in "needs you" for good.
                    self.approvals.retain(|_, asker| asker.as_deref() != Some(subagent_id.as_str()));
                    self.questions.retain(|_, asker| asker.as_deref() != Some(subagent_id.as_str()));
                }
            }
            SessionEvent::BackgroundTasksChanged { tasks, .. } => self.set_background_tasks(tasks, now),
            SessionEvent::PermissionRequested { request_id, subagent_id, .. } => {
                self.approvals.insert(request_id.clone(), subagent_id.clone());
            }
            SessionEvent::QuestionAsked { request_id, subagent_id, .. } => {
                self.questions.insert(request_id.clone(), subagent_id.clone());
            }
            SessionEvent::SessionRequested { request } => {
                self.session_requests.insert(request.request_id.clone());
            }
            SessionEvent::MoveRequested { request } => {
                self.session_requests.insert(request.request_id.clone());
            }
            SessionEvent::ServerStartRequested { request } => {
                self.session_requests.insert(request.request_id.clone());
            }
            SessionEvent::WorkTypeRequested { .. } => self.work_type_requested = true,
            SessionEvent::WorkTypeDeclined { .. } => self.work_type_requested = false,
            // A move by hand restarts the session, whose launch leaves the
            // proposal out.
            SessionEvent::SessionRequestClosed { request_id, .. }
            | SessionEvent::MoveDeclined { request_id, .. }
            | SessionEvent::ServerStartClosed { request_id, .. } => {
                self.session_requests.remove(request_id);
            }
            SessionEvent::PermissionResolved { request_id } => {
                self.approvals.remove(request_id);
                self.questions.remove(request_id);
            }
            // The protocols withdraw open approvals at the end of a turn.
            // Clearing them here too keeps a missed withdrawal from leaving
            // a session in "needs you" for good. Questions stay: Codex asks
            // in a message, and that question is open until the user
            // replies, after the turn has ended. A running subagent's
            // approvals stay too: it runs on after the turn, and its own
            // end withdraws them.
            SessionEvent::TurnEnded { .. } => {
                self.turn_active = false;
                self.background_tasks.iter_mut().for_each(|open| open.outlasted_turn |= open.open_at_prompt);
                let running = &self.subagents;
                self.approvals.retain(|_, asker| asker.as_ref().is_some_and(|id| running.contains(id)));
            }
            // The CLI's subagents and background tasks end with it.
            SessionEvent::Exited { .. } => {
                self.turn_active = false;
                self.subagents.clear();
                self.background_tasks.clear();
                self.retry_pending = false;
                self.approvals.clear();
                self.questions.clear();
            }
            _ => {}
        }
        let after = self.state();
        if after != before {
            self.since = now.to_string();
        }
        attention_for(agent_before, self.agent_state(), event).filter(|a| !(self.paused && *a == Attention::TurnFinished))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permission(id: &str) -> SessionEvent {
        SessionEvent::PermissionRequested {
            request_id: id.into(),
            title: "T".into(),
            detail: "D".into(),
            reason: None,
            options: Vec::new(),
            complete: true,
            subagent_id: None,
        }
    }

    fn question(id: &str) -> SessionEvent {
        SessionEvent::QuestionAsked { request_id: id.into(), questions: Vec::new(), answer_as_message: false, subagent_id: None }
    }

    fn open_tasks(ids: &[&str]) -> SessionEvent {
        let tasks = ids.iter().map(|id| BackgroundTask { id: (*id).into(), description: format!("Run {}", id) }).collect();
        SessionEvent::BackgroundTasksChanged { count: ids.len(), tasks }
    }

    #[test]
    fn a_waiting_retry_is_work_a_pause_can_stop() {
        let scheduled = SessionEvent::RetryScheduled { attempt: 1, max_retries: 2, delay_ms: 10 };
        let exited = SessionEvent::Exited { code: None, requested: false };
        for over in [SessionEvent::RetryCancelled, SessionEvent::TurnStarted, exited] {
            let mut activity = Activity::new("t0");
            activity.apply(&scheduled, "t1");
            assert!(activity.has_work() && activity.retry_pending());
            activity.apply(&over, "t2");
            assert!(!activity.retry_pending(), "{:?}", over);
        }
    }

    #[test]
    fn a_session_that_resumes_paused_stays_quiet_when_a_turn_ends() {
        let mut activity = Activity::new("t0").starting_paused(true);
        activity.apply(&SessionEvent::TurnStarted, "t1");
        let ended = SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None };
        assert_eq!(activity.apply(&ended, "t2"), None);
    }

    fn resolved(id: &str) -> SessionEvent {
        SessionEvent::PermissionResolved { request_id: id.into() }
    }

    fn session_request(id: &str) -> SessionEvent {
        let request = serde_json::json!({
            "requestId": id, "project": "shop", "projectName": "Shop", "folder": "/work/shop", "agent": "claude",
            "plan": null, "planLabel": null, "model": null, "effort": null, "permissionMode": "ask",
            "worktree": true, "repository": null, "title": "T", "prompt": "P", "reason": "R",
        });
        SessionEvent::SessionRequested { request: serde_json::from_value(request).unwrap() }
    }

    fn session_request_closed(id: &str) -> SessionEvent {
        let outcome = crate::agent_sessions::events::SessionRequestOutcome::Declined;
        SessionEvent::SessionRequestClosed { request_id: id.into(), title: "T".into(), outcome }
    }

    #[test]
    fn a_session_request_waits_for_the_user_past_the_turn() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        assert_eq!(activity.apply(&session_request("r1"), "t2"), Some(Attention::NeedsApproval));
        assert_eq!(activity.apply(&session_request("r2"), "t2"), Some(Attention::NeedsApproval), "each one is news");
        activity.apply(&session_request_closed("r2"), "t2");
        activity.apply(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }, "t3");
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
        assert_eq!(activity.agent_state(), SessionActivity::Waiting, "the agent itself is idle");
        activity.apply(&SessionEvent::SessionRequestFailed { request_id: "r1".into(), error: "e".into() }, "t4");
        assert_eq!(activity.state(), SessionActivity::NeedsApproval, "a failed start is still open");
        activity.apply(&session_request_closed("r1"), "t5");
        assert_eq!(activity.state(), SessionActivity::Waiting);
    }

    #[test]
    fn a_proposed_move_waits_for_the_user_and_leaves_the_agent_idle() {
        let request = serde_json::json!({
            "requestId": "m1", "project": "site", "projectName": "Site", "folder": "/work/site", "reason": "R",
        });
        let asked = SessionEvent::MoveRequested { request: serde_json::from_value(request).unwrap() };
        let mut activity = Activity::new("t0");
        assert_eq!(activity.apply(&asked, "t1"), Some(Attention::NeedsApproval));
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
        assert_eq!(activity.agent_state(), SessionActivity::Waiting, "so the session can be moved");
        let declined = SessionEvent::MoveDeclined { request_id: "m1".into(), project: "site".into(), project_name: "Site".into() };
        activity.apply(&declined, "t2");
        assert_eq!(activity.state(), SessionActivity::Waiting);
    }

    #[test]
    fn a_work_type_request_waits_for_the_user_until_declined_or_any_switch() {
        let request = serde_json::json!({
            "requestId": "w1", "workType": "bug-fix", "name": "Bug fix", "summary": "S", "current": "General", "reason": "R",
        });
        let asked = SessionEvent::WorkTypeRequested { request: serde_json::from_value(request).unwrap() };
        let declined = SessionEvent::WorkTypeDeclined { request_id: "w1".into(), work_type: "bug-fix".into(), name: "Bug fix".into() };
        let sent = |origin| SessionEvent::UserPrompt { text: "T".into(), attachments: vec![], origin };
        let switched = sent(Some(crate::agent_sessions::events::PromptOrigin::WorkType { chosen: None }));
        for closing in [declined, switched] {
            let open = crate::agent_sessions::session_requests::open_requests;
            let resumed = |events: &[SessionEvent]| Activity::new("t0").with_open_requests(open(events)).state();
            assert_eq!(resumed(&[asked.clone()]), SessionActivity::NeedsApproval);
            assert_eq!(resumed(&[asked.clone(), closing.clone()]), SessionActivity::Waiting);

            let mut activity = Activity::new("t0");
            assert_eq!(activity.apply(&asked, "t1"), Some(Attention::NeedsApproval));
            activity.apply(&sent(None), "t2");
            assert_eq!(activity.state(), SessionActivity::NeedsApproval, "the user's message is no answer");
            assert_eq!(activity.agent_state(), SessionActivity::Waiting);
            activity.apply(&closing, "t3");
            assert_eq!(activity.state(), SessionActivity::Waiting);
        }
    }

    #[test]
    fn an_open_session_request_hides_no_other_call_for_the_user() {
        let ended = |stop| SessionEvent::TurnEnded { stop, message: None };
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&session_request("r1"), "t2");
        assert_eq!(activity.apply(&permission("p1"), "t3"), Some(Attention::NeedsApproval));
        activity.apply(&resolved("p1"), "t4");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t5"), Some(Attention::TurnFinished));
        activity.apply(&SessionEvent::TurnStarted, "t6");
        assert_eq!(activity.apply(&ended(TurnStop::Failed), "t7"), Some(Attention::TurnFailed));
        activity.apply(&SessionEvent::TurnStarted, "t8");
        assert_eq!(activity.apply(&ended(TurnStop::Cancelled), "t9"), None);
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
    }

    #[test]
    fn a_resumed_session_waits_on_the_requests_still_open() {
        let mut activity = Activity::new("t0").with_open_requests(OpenRequests { ids: vec!["r1".into()], work_type: false });
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
        activity.apply(&session_request_closed("r1"), "t1");
        assert_eq!(activity.state(), SessionActivity::Waiting);
    }

    #[test]
    fn a_turn_moves_from_waiting_to_working_and_back() {
        let mut activity = Activity::new("t0");
        assert_eq!(activity.state(), SessionActivity::Waiting);
        activity.apply(&SessionEvent::TurnStarted, "t1");
        assert_eq!(activity.state(), SessionActivity::Working);
        activity.apply(&SessionEvent::MessageChunk { text: "hi".into(), subagent_id: None }, "t2");
        assert_eq!(activity.since(), "t1", "a chunk does not change the state");
        activity.apply(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }, "t3");
        assert_eq!(activity.state(), SessionActivity::Waiting);
        assert_eq!(activity.since(), "t3");
    }

    #[test]
    fn open_requests_outrank_the_turn_and_questions_outrank_approvals() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&permission("p1"), "t2");
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
        activity.apply(&question("q1"), "t3");
        assert_eq!(activity.state(), SessionActivity::Question);
        activity.apply(&resolved("q1"), "t4");
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
        activity.apply(&resolved("p1"), "t5");
        assert_eq!(activity.state(), SessionActivity::Working);
        assert_eq!(activity.since(), "t5");
    }

    #[test]
    fn the_end_of_a_turn_clears_approvals_but_keeps_questions() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&permission("p1"), "t2");
        activity.apply(&SessionEvent::TurnEnded { stop: TurnStop::Cancelled, message: None }, "t3");
        assert_eq!(activity.state(), SessionActivity::Waiting);

        activity.apply(&SessionEvent::TurnStarted, "t4");
        activity.apply(&question("q1"), "t5");
        activity.apply(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }, "t6");
        assert_eq!(activity.state(), SessionActivity::Question, "a message question outlives the turn");
        activity.apply(&SessionEvent::Exited { code: Some(0), requested: true }, "t7");
        assert_eq!(activity.state(), SessionActivity::Waiting);
    }

    fn ended(stop: TurnStop) -> SessionEvent {
        SessionEvent::TurnEnded { stop, message: None }
    }

    fn sent(origin: Option<crate::agent_sessions::events::PromptOrigin>) -> SessionEvent {
        SessionEvent::UserPrompt { text: "t".into(), attachments: vec![], origin }
    }

    #[test]
    fn a_paused_session_finishes_its_turn_quietly_until_it_carries_on() {
        use crate::agent_sessions::events::PromptOrigin;
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&sent(Some(PromptOrigin::Pause)), "t2");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t3"), None);
        activity.apply(&SessionEvent::TurnStarted, "t4");
        assert_eq!(activity.apply(&permission("p"), "t5"), Some(Attention::NeedsApproval), "a request still calls");
        activity.apply(&resolved("p"), "t6");
        assert_eq!(activity.apply(&ended(TurnStop::Failed), "t7"), Some(Attention::TurnFailed), "an error still calls");
        activity.apply(&sent(Some(PromptOrigin::Automatic)), "t8");
        activity.apply(&SessionEvent::TurnStarted, "t9");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t10"), Some(Attention::TurnFinished));
    }

    #[test]
    fn only_a_turn_a_subagent_or_a_background_task_is_work_to_pause() {
        let mut activity = Activity::new("t0");
        activity.apply(&question("q"), "t1");
        assert!(!activity.has_work(), "a question left after its turn");
        activity.apply(&open_tasks(&["b1"]), "t2");
        assert!(activity.has_work());
        activity.apply(&open_tasks(&[]), "t3");
        activity.apply(&subagent("a", SubagentStatus::Running), "t4");
        assert!(activity.has_work());
        activity.apply(&subagent("a", SubagentStatus::Completed), "t5");
        activity.apply(&SessionEvent::TurnStarted, "t6");
        assert!(activity.has_work());
    }

    #[test]
    fn a_finished_turn_calls_for_the_user() {
        let mut activity = Activity::new("t0");
        assert_eq!(activity.apply(&SessionEvent::TurnStarted, "t1"), None);
        assert_eq!(activity.apply(&SessionEvent::MessageChunk { text: "hi".into(), subagent_id: None }, "t2"), None);
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t3"), Some(Attention::TurnFinished));
    }

    #[test]
    fn a_failed_turn_calls_for_the_user_and_a_cancelled_one_does_not() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        assert_eq!(activity.apply(&ended(TurnStop::Failed), "t2"), Some(Attention::TurnFailed));
        activity.apply(&SessionEvent::TurnStarted, "t3");
        assert_eq!(activity.apply(&ended(TurnStop::Cancelled), "t4"), None);
    }

    #[test]
    fn a_new_request_calls_for_the_user_once() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        assert_eq!(activity.apply(&permission("p1"), "t2"), Some(Attention::NeedsApproval));
        assert_eq!(activity.apply(&permission("p2"), "t3"), None, "already waiting for an approval");
        assert_eq!(activity.apply(&question("q1"), "t4"), Some(Attention::Question));
        assert_eq!(activity.apply(&resolved("q1"), "t5"), None, "back to an approval the user already heard of");
        assert_eq!(activity.apply(&permission("p3"), "t6"), None);
    }

    #[test]
    fn an_answered_request_and_the_end_of_its_turn_stay_quiet_while_a_question_is_open() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&question("q1"), "t2");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t3"), None, "the question is still open");
    }

    #[test]
    fn a_resumed_or_ended_session_stays_quiet() {
        let mut activity = Activity::new("t0");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t1"), None, "no turn was running");
        activity.apply(&SessionEvent::TurnStarted, "t2");
        assert_eq!(activity.apply(&SessionEvent::Exited { code: Some(1), requested: false }, "t3"), None);
    }

    fn subagent(id: &str, status: SubagentStatus) -> SessionEvent {
        SessionEvent::SubagentUpdated {
            subagent_id: id.into(),
            tool_call_id: None,
            title: None,
            agent_type: None,
            activity: None,
            report: None,
            usage: None,
            model: None,
            status,
            at_ms: 0,
        }
    }

    #[test]
    fn a_subagent_that_outlives_its_turn_keeps_the_session_working() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        assert!(activity.turn_active());
        activity.apply(&subagent("a1", SubagentStatus::Running), "t2");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t3"), None, "the session is still at work");
        assert!(!activity.turn_active(), "the turn ended, and only the subagent runs");
        assert_eq!(activity.state(), SessionActivity::Working);
        assert_eq!(activity.since(), "t1", "the state did not change");

        // Progress updates say Running again and change nothing.
        activity.apply(&subagent("a1", SubagentStatus::Running), "t4");
        assert_eq!(activity.since(), "t1");

        assert_eq!(activity.apply(&subagent("a1", SubagentStatus::Completed), "t5"), None);
        assert_eq!(activity.state(), SessionActivity::Waiting);
        assert_eq!(activity.since(), "t5");
    }

    #[test]
    fn the_session_waits_once_every_subagent_has_ended() {
        let mut activity = Activity::new("t0");
        activity.apply(&subagent("a1", SubagentStatus::Running), "t1");
        activity.apply(&subagent("a2", SubagentStatus::Running), "t2");
        activity.apply(&subagent("a1", SubagentStatus::Failed), "t3");
        assert_eq!(activity.state(), SessionActivity::Working, "a2 still runs");
        activity.apply(&subagent("a2", SubagentStatus::Stopped), "t4");
        assert_eq!(activity.state(), SessionActivity::Waiting);
    }

    #[test]
    fn a_follow_up_turn_after_a_subagent_ends_calls_for_the_user() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&subagent("a1", SubagentStatus::Running), "t2");
        activity.apply(&ended(TurnStop::Completed), "t3");
        activity.apply(&subagent("a1", SubagentStatus::Completed), "t4");
        activity.apply(&SessionEvent::TurnStarted, "t5");
        assert_eq!(activity.apply(&ended(TurnStop::Completed), "t6"), Some(Attention::TurnFinished));
    }

    #[test]
    fn requests_outrank_running_subagents_and_an_exit_clears_them() {
        let mut activity = Activity::new("t0");
        activity.apply(&subagent("a1", SubagentStatus::Running), "t1");
        activity.apply(&SessionEvent::TurnStarted, "t2");
        activity.apply(&permission("p1"), "t3");
        assert_eq!(activity.state(), SessionActivity::NeedsApproval);
        activity.apply(&SessionEvent::Exited { code: Some(0), requested: true }, "t4");
        assert_eq!(activity.state(), SessionActivity::Waiting);
    }

    #[test]
    fn running_subagents_are_listed_sorted_and_leave_when_they_stop() {
        let mut activity = Activity::new("t0");
        assert!(activity.running_subagents().is_empty());
        activity.apply(&subagent("b2", SubagentStatus::Running), "t1");
        activity.apply(&subagent("a1", SubagentStatus::Running), "t2");
        activity.apply(&subagent("c3", SubagentStatus::Running), "t3");
        assert_eq!(activity.running_subagents(), vec!["a1", "b2", "c3"]);

        activity.apply(&subagent("b2", SubagentStatus::Completed), "t4");
        activity.apply(&subagent("c3", SubagentStatus::Failed), "t5");
        assert_eq!(activity.running_subagents(), vec!["a1"]);

        activity.apply(&SessionEvent::Exited { code: Some(0), requested: false }, "t6");
        assert!(activity.running_subagents().is_empty(), "an exit ends every subagent");
    }

    #[test]
    fn background_tasks_are_counted_without_changing_the_state() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&open_tasks(&["b1", "b2"]), "t2");
        assert_eq!(activity.state(), SessionActivity::Working);
        assert_eq!(
            activity.apply(&ended(TurnStop::Completed), "t3"),
            Some(Attention::TurnFinished),
            "a background shell can run for hours, so the turn's end still calls for the user"
        );
        assert_eq!(activity.state(), SessionActivity::Waiting);
        assert_eq!(activity.background_tasks(), 2);

        activity.apply(&open_tasks(&[]), "t4");
        assert_eq!(activity.background_tasks(), 0);
        assert_eq!(activity.since(), "t3", "the state did not change");
    }

    const TEN: &str = "2026-12-26T10:00:00+00:00";

    #[test]
    fn a_task_that_outlasts_the_users_next_turn_is_no_longer_awaited() {
        let mut activity = Activity::new(TEN);
        let mut step = |event: SessionEvent| {
            activity.apply(&event, TEN);
            (activity.background_tasks(), activity.awaited_background_tasks(TEN))
        };
        step(sent(None));
        step(SessionEvent::TurnStarted);
        step(open_tasks(&["server"]));
        assert_eq!(step(sent(None)), (1, 1), "a message that joins the turn");
        assert_eq!(step(ended(TurnStop::Completed)), (1, 1), "the turn that started it");
        step(SessionEvent::TurnStarted);
        assert_eq!(step(ended(TurnStop::Completed)), (1, 1), "a turn the agent started by itself");
        step(sent(None));
        step(SessionEvent::TurnStarted);
        assert_eq!(step(open_tasks(&["server", "build"])), (2, 2));
        assert_eq!(step(ended(TurnStop::Completed)), (2, 1), "only the new build is awaited");
        assert_eq!(step(open_tasks(&["server"])), (1, 0), "a new list keeps what is known of the server");
        assert_eq!(activity.background_task_descriptions(), vec!["Run server"]);
    }

    #[test]
    fn a_task_is_awaited_for_ten_minutes_at_most() {
        let mut activity = Activity::new(TEN);
        activity.apply(&open_tasks(&["b1"]), TEN);
        activity.apply(&open_tasks(&["b1", "b2"]), "2026-12-26T10:05:00+00:00");
        assert_eq!(activity.awaited_background_tasks("2026-12-26T10:09:59+00:00"), 2);
        assert_eq!(activity.awaited_background_tasks("2026-12-26T10:10:00+00:00"), 1);
        assert_eq!(activity.awaited_background_tasks("2026-12-26T10:15:00+00:00"), 0);
        assert_eq!(activity.background_tasks(), 2);
        assert!(activity.has_work(), "Pause still counts them");
    }

    #[test]
    fn an_exit_clears_the_background_tasks() {
        let mut activity = Activity::new("t0");
        activity.apply(&open_tasks(&["b1"]), "t1");
        activity.apply(&SessionEvent::Exited { code: Some(0), requested: false }, "t2");
        assert_eq!(activity.background_tasks(), 0);
    }

    #[test]
    fn serialises_in_the_shape_the_frontend_reads() {
        assert_eq!(serde_json::to_value(SessionActivity::NeedsApproval).unwrap(), "needsApproval");
        assert_eq!(serde_json::to_value(SessionActivity::Question).unwrap(), "question");
    }

    #[test]
    fn a_running_subagent_s_approval_outlives_the_turn_until_the_subagent_ends() {
        let mut activity = Activity::new("t0");
        activity.apply(&SessionEvent::TurnStarted, "t1");
        activity.apply(&subagent("a1", SubagentStatus::Running), "t2");
        let SessionEvent::PermissionRequested { request_id, title, detail, reason, options, complete, .. } = permission("p1") else {
            unreachable!()
        };
        let from_subagent =
            SessionEvent::PermissionRequested { request_id, title, detail, reason, options, complete, subagent_id: Some("a1".into()) };
        activity.apply(&from_subagent, "t3");
        activity.apply(&permission("p2"), "t4");
        activity.apply(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }, "t5");
        assert_eq!(activity.state(), SessionActivity::NeedsApproval, "the subagent still waits for the answer");
        activity.apply(&subagent("a1", SubagentStatus::Completed), "t6");
        assert_eq!(activity.state(), SessionActivity::Waiting, "its end withdraws its approval");
    }
}
