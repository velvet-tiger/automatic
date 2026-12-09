//! What a running session is doing, for the session list.
//!
//! The registry steps an [`Activity`] with every event a session emits, so
//! the list can show which sessions need the user without opening each one.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::events::{SessionEvent, TurnStop};

/// What a running session is doing now. The session list ranks Question and
/// NeedsApproval first, then Waiting, then Working. The declaration order does not set the rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionActivity {
    /// The agent asked the user a question and waits for the answer.
    Question,
    /// The agent waits for the user to allow or deny an action.
    NeedsApproval,
    /// The agent is working on a turn.
    Working,
    /// No turn is running. The agent waits for the user's next message.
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
/// the user cancelled stays quiet too: the user is already there.
pub fn attention_for(before: SessionActivity, after: SessionActivity, event: &SessionEvent) -> Option<Attention> {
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

/// The open requests and turn state of one running session.
#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    turn_active: bool,
    approvals: HashSet<String>,
    questions: HashSet<String>,
    /// When [`Activity::state`] last changed, as RFC 3339.
    since: String,
}

impl Activity {
    /// A session that has just started, at `now`.
    pub fn new(now: &str) -> Self {
        Self {
            turn_active: false,
            approvals: HashSet::new(),
            questions: HashSet::new(),
            since: now.to_string(),
        }
    }

    /// The most urgent thing the session is doing.
    pub fn state(&self) -> SessionActivity {
        if !self.questions.is_empty() {
            SessionActivity::Question
        } else if !self.approvals.is_empty() {
            SessionActivity::NeedsApproval
        } else if self.turn_active {
            SessionActivity::Working
        } else {
            SessionActivity::Waiting
        }
    }

    /// When the state last changed.
    pub fn since(&self) -> &str {
        &self.since
    }

    /// Take one event the session emitted at `now`. Returns what the user
    /// should hear about, if the event left the session waiting for them.
    pub fn apply(&mut self, event: &SessionEvent, now: &str) -> Option<Attention> {
        let before = self.state();
        match event {
            SessionEvent::TurnStarted => self.turn_active = true,
            SessionEvent::PermissionRequested { request_id, .. } => {
                self.approvals.insert(request_id.clone());
            }
            SessionEvent::QuestionAsked { request_id, .. } => {
                self.questions.insert(request_id.clone());
            }
            SessionEvent::PermissionResolved { request_id } => {
                self.approvals.remove(request_id);
                self.questions.remove(request_id);
            }
            // The protocols withdraw open approvals at the end of a turn.
            // Clearing them here too keeps a missed withdrawal from leaving
            // a session in "needs you" for good. Questions stay: Codex asks
            // in a message, and that question is open until the user
            // replies, after the turn has ended.
            SessionEvent::TurnEnded { .. } => {
                self.turn_active = false;
                self.approvals.clear();
            }
            SessionEvent::Exited { .. } => {
                self.turn_active = false;
                self.approvals.clear();
                self.questions.clear();
            }
            _ => {}
        }
        let after = self.state();
        if after != before {
            self.since = now.to_string();
        }
        attention_for(before, after, event)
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
        }
    }

    fn question(id: &str) -> SessionEvent {
        SessionEvent::QuestionAsked { request_id: id.into(), questions: Vec::new(), answer_as_message: false }
    }

    fn resolved(id: &str) -> SessionEvent {
        SessionEvent::PermissionResolved { request_id: id.into() }
    }

    #[test]
    fn a_turn_moves_from_waiting_to_working_and_back() {
        let mut activity = Activity::new("t0");
        assert_eq!(activity.state(), SessionActivity::Waiting);
        activity.apply(&SessionEvent::TurnStarted, "t1");
        assert_eq!(activity.state(), SessionActivity::Working);
        activity.apply(&SessionEvent::MessageChunk { text: "hi".into() }, "t2");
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

    #[test]
    fn a_finished_turn_calls_for_the_user() {
        let mut activity = Activity::new("t0");
        assert_eq!(activity.apply(&SessionEvent::TurnStarted, "t1"), None);
        assert_eq!(activity.apply(&SessionEvent::MessageChunk { text: "hi".into() }, "t2"), None);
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

    #[test]
    fn serialises_in_the_shape_the_frontend_reads() {
        assert_eq!(serde_json::to_value(SessionActivity::NeedsApproval).unwrap(), "needsApproval");
        assert_eq!(serde_json::to_value(SessionActivity::Question).unwrap(), "question");
    }
}
