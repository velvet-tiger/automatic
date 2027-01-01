//! What a session waits for between its turns.
//!
//! A session whose turn ended waits for the user, unless something else
//! will move it on. A message to an orchestrator is such a thing: the reply
//! starts a turn by itself. The session record keeps that wait, so the
//! session list can tell it from a session that needs the user. It starts
//! by itself when the message goes, and the agent can correct it with the
//! `set_waiting` tool.
//!
//! The record says what the session waits for. Whether a reply can still
//! come is worked out when the list is read, as a [`WaitLoss`], because the
//! orchestrator can be paused, deleted or restarted in the meantime.

use serde::{Deserialize, Serialize};

use super::events::{PromptOrigin, TurnStop};

/// The most characters of the reason an agent gives for a wait. It shows on
/// one line of a session row.
pub const REASON_CHARS: usize = 80;

/// What a session waits for once its turn has ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SessionWait {
    /// The user, for `reason`, in the agent's words. A session with no wait
    /// waits for the user too, without saying why.
    User { reason: String },
    /// A reply from an orchestrator.
    Orchestrator {
        orchestrator_id: String,
        /// Its name when the wait started.
        name: String,
        /// When the message it answers went, as RFC 3339.
        since: String,
        /// Why, in the agent's words, when it said so.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Its turn in a queue ([`super::queues`]). Worked out from the queue
    /// when the session list is read and not saved in the record, so it
    /// ends exactly when the request stops waiting.
    Queue {
        queue_id: String,
        name: String,
        /// When it asked, as RFC 3339.
        since: String,
    },
}

/// Why the reply a session waits for can no longer come. The session then
/// waits for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitLoss {
    /// The orchestrator is paused, which dropped the messages it had.
    Paused,
    /// It was paused and resumed since the message went.
    WasPaused,
    /// It was deleted, or its record cannot be read.
    Deleted,
    /// It may no longer message this session.
    CannotReply,
    /// The user turned orchestrators off, which dropped the messages.
    Off,
    /// Its message to this session could not be delivered.
    Missed,
    /// It has not written for [`crate::orchestrators::requests::REPLY_LIMIT`].
    /// It still can, and then its message starts a turn as always.
    Overdue,
    /// Automatic restarted. Messages to orchestrators are kept in memory only.
    Restarted,
}

/// What is left of `wait` once the agent took a message from `origin`. A
/// message from the awaited orchestrator is its reply, so it ends the wait.
/// Any other message leaves that wait: the reply can still come. The user's
/// own message answers the reason the agent gave for needing them. It can
/// join a running turn, which starts no new one. A message about a queue
/// ends the wait for a turn there.
pub fn after_prompt(wait: Option<&SessionWait>, origin: Option<&PromptOrigin>) -> Option<SessionWait> {
    let replied = match (wait, origin) {
        (Some(SessionWait::Orchestrator { orchestrator_id, .. }), Some(PromptOrigin::Orchestrator { id: Some(from), .. })) => {
            orchestrator_id == from
        }
        (Some(SessionWait::User { .. }), None) => true,
        (Some(SessionWait::Queue { .. }), Some(PromptOrigin::Queue)) => true,
        _ => false,
    };
    if replied { None } else { wait.cloned() }
}

/// What is left of `wait` once a new turn started. The agent's reasons were
/// about the turn before, so they go. A wait for an orchestrator or a queue
/// stays.
pub fn after_turn_started(wait: Option<&SessionWait>) -> Option<SessionWait> {
    match wait {
        None | Some(SessionWait::User { .. }) => None,
        Some(queue @ SessionWait::Queue { .. }) => Some(queue.clone()),
        Some(SessionWait::Orchestrator { orchestrator_id, name, since, .. }) => Some(SessionWait::Orchestrator {
            orchestrator_id: orchestrator_id.clone(),
            name: name.clone(),
            since: since.clone(),
            reason: None,
        }),
    }
}

/// What is left of `wait` once a turn ended with `stop`. After a turn that
/// failed or was cancelled the user comes first, so a wait for an
/// orchestrator goes. Its reply still starts a turn when it comes. A wait for
/// a queue stays: the request keeps its place.
pub fn after_turn_ended(wait: Option<&SessionWait>, stop: TurnStop) -> Option<SessionWait> {
    match (wait, stop) {
        (Some(SessionWait::Orchestrator { .. }), TurnStop::Failed | TurnStop::Cancelled) => None,
        _ => wait.cloned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_orchestrator(id: &str, reason: Option<&str>) -> SessionWait {
        SessionWait::Orchestrator {
            orchestrator_id: id.into(),
            name: "Test Manager".into(),
            since: "2026-12-31T01:03:17Z".into(),
            reason: reason.map(str::to_string),
        }
    }

    fn from_orchestrator(id: Option<&str>) -> PromptOrigin {
        PromptOrigin::Orchestrator { id: id.map(str::to_string), name: "Test Manager".into() }
    }

    #[test]
    fn only_the_awaited_orchestrator_ends_the_wait() {
        let wait = on_orchestrator("o1", None);
        assert_eq!(after_prompt(Some(&wait), Some(&from_orchestrator(Some("o1")))), None);
        for other in [
            None,
            Some(PromptOrigin::Pause),
            Some(PromptOrigin::MergeQueue),
            Some(from_orchestrator(Some("o2"))),
            // A name alone does not say which orchestrator it was.
            Some(from_orchestrator(None)),
        ] {
            assert_eq!(after_prompt(Some(&wait), other.as_ref()), Some(wait.clone()), "{:?}", other);
        }
        assert_eq!(after_prompt(None, Some(&from_orchestrator(Some("o1")))), None);
    }

    #[test]
    fn the_users_message_ends_the_wait_for_the_user() {
        let wait = SessionWait::User { reason: "Pick a colour".into() };
        assert_eq!(after_prompt(Some(&wait), None), None);
        assert_eq!(after_prompt(Some(&wait), Some(&from_orchestrator(Some("o1")))), Some(wait));
    }

    #[test]
    fn a_failed_or_cancelled_turn_puts_the_user_first() {
        let wait = on_orchestrator("o1", None);
        assert_eq!(after_turn_ended(Some(&wait), TurnStop::Completed), Some(wait.clone()));
        assert_eq!(after_turn_ended(Some(&wait), TurnStop::Failed), None);
        assert_eq!(after_turn_ended(Some(&wait), TurnStop::Cancelled), None);
        let asks = SessionWait::User { reason: "Pick a colour".into() };
        assert_eq!(after_turn_ended(Some(&asks), TurnStop::Failed), Some(asks));
    }

    #[test]
    fn a_new_turn_drops_the_reasons_and_keeps_the_wait_for_an_orchestrator() {
        assert_eq!(after_turn_started(Some(&SessionWait::User { reason: "Pick a colour".into() })), None);
        assert_eq!(after_turn_started(Some(&on_orchestrator("o1", Some("Second in the queue")))), Some(on_orchestrator("o1", None)));
        assert_eq!(after_turn_started(None), None);
    }

    #[test]
    fn a_wait_for_a_queue_outlives_everything_but_its_message() {
        let wait = SessionWait::Queue { queue_id: "q1".into(), name: "Builds".into(), since: "t1".into() };
        for other in [None, Some(PromptOrigin::Automatic), Some(from_orchestrator(Some("o1")))] {
            assert_eq!(after_prompt(Some(&wait), other.as_ref()), Some(wait.clone()), "{:?}", other);
        }
        assert_eq!(after_turn_started(Some(&wait)), Some(wait.clone()));
        assert_eq!(after_turn_ended(Some(&wait), TurnStop::Failed), Some(wait.clone()));
        assert_eq!(after_prompt(Some(&wait), Some(&PromptOrigin::Queue)), None);
        assert_eq!(
            serde_json::to_value(wait).unwrap(),
            serde_json::json!({ "on": "queue", "queueId": "q1", "name": "Builds", "since": "t1" })
        );
    }

    #[test]
    fn a_wait_is_saved_as_the_session_list_reads_it() {
        assert_eq!(
            serde_json::to_value(on_orchestrator("o1", None)).unwrap(),
            serde_json::json!({ "on": "orchestrator", "orchestratorId": "o1", "name": "Test Manager", "since": "2026-12-31T01:03:17Z" })
        );
        assert_eq!(
            serde_json::to_value(SessionWait::User { reason: "Pick a colour".into() }).unwrap(),
            serde_json::json!({ "on": "user", "reason": "Pick a colour" })
        );
        assert_eq!(serde_json::to_value(WaitLoss::WasPaused).unwrap(), serde_json::json!("wasPaused"));
    }
}
