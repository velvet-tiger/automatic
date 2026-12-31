//! The messages from ordinary sessions that an orchestrator could still
//! answer.
//!
//! The router keeps the messages an orchestrator has not read in memory
//! only, and drops them when it is paused or turned off. This is kept in
//! memory too, so both are lost together when Automatic stops, and a
//! session never shows a wait for a reply that cannot come.

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::{DateTime, Duration, Utc};

/// How long a session waits for an orchestrator to write before the user's
/// turn comes again. Counted from its message, or the last one it got back.
pub const REPLY_LIMIT: Duration = Duration::minutes(30);

/// What became of the last message a session sent an orchestrator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The orchestrator has it, or will. It went at `since`, as RFC 3339,
    /// and the session last heard from the orchestrator, or asked it, at
    /// `heard`.
    Open { since: String, heard: DateTime<Utc> },
    /// The orchestrator did not write within [`REPLY_LIMIT`]. It still can.
    Overdue { since: String },
    /// A pause dropped it.
    Paused,
    /// Turning orchestrators off dropped it.
    TurnedOff,
    /// It went at `since`, but the orchestrator's last message back could
    /// not be delivered. The orchestrator may try again.
    Missed { since: String },
}

/// The last message of each session to each orchestrator since Automatic
/// started. A reply does not close one, because an orchestrator can write
/// first that the work is queued, and send the result later.
#[derive(Debug, Default)]
pub struct OpenRequests {
    /// By orchestrator id, then session id.
    sent: Mutex<HashMap<String, HashMap<String, Request>>>,
}

impl OpenRequests {
    /// Session `session_id` sent orchestrator `to` a message at `now`.
    pub fn open(&self, to: &str, session_id: &str, now: DateTime<Utc>) {
        let mut sent = self.sent.lock().unwrap();
        sent.entry(to.to_string()).or_default().insert(session_id.to_string(), Request::Open { since: now.to_rfc3339(), heard: now });
    }

    /// Mark the messages that got no answer within [`REPLY_LIMIT`] as of
    /// `now`. Returns the ids of their orchestrators.
    pub fn expire(&self, now: DateTime<Utc>) -> Vec<String> {
        let mut sent = self.sent.lock().unwrap();
        let mut late = Vec::new();
        for (to, sessions) in sent.iter_mut() {
            let mut changed = false;
            for request in sessions.values_mut() {
                if let Request::Open { since, heard } = request {
                    if now.signed_duration_since(*heard) >= REPLY_LIMIT {
                        *request = Request::Overdue { since: since.clone() };
                        changed = true;
                    }
                }
            }
            if changed {
                late.push(to.clone());
            }
        }
        late
    }

    /// What became of the last message of `session_id` to `to`. `None` when
    /// it sent none since Automatic started.
    pub fn of(&self, to: &str, session_id: &str) -> Option<Request> {
        self.sent.lock().unwrap().get(to)?.get(session_id).cloned()
    }

    /// A pause dropped the messages of orchestrator `to`.
    pub fn drop_for(&self, to: &str) {
        if let Some(sessions) = self.sent.lock().unwrap().get_mut(to) {
            drop_as(sessions, Request::Paused);
        }
    }

    /// Orchestrators were turned off, which dropped every message. Returns
    /// the ids of the orchestrators that lost one now.
    pub fn drop_all(&self) -> Vec<String> {
        let mut sent = self.sent.lock().unwrap();
        sent.iter_mut().filter_map(|(to, sessions)| drop_as(sessions, Request::TurnedOff).then(|| to.clone())).collect()
    }

    /// Note whether a message from orchestrator `to` reached session
    /// `session_id` at `now`. One that did starts [`REPLY_LIMIT`] again, for
    /// a result that comes later. Returns whether the list shows a change.
    pub fn answered(&self, to: &str, session_id: &str, arrived: bool, now: DateTime<Utc>) -> bool {
        let mut sent = self.sent.lock().unwrap();
        let Some(request) = sent.get_mut(to).and_then(|sessions| sessions.get_mut(session_id)) else { return false };
        let was_open = matches!(request, Request::Open { .. });
        let next = match (&*request, arrived) {
            (Request::Open { since, .. } | Request::Overdue { since }, false) => Request::Missed { since: since.clone() },
            (Request::Open { since, .. } | Request::Overdue { since } | Request::Missed { since }, true) => {
                Request::Open { since: since.clone(), heard: now }
            }
            _ => return false,
        };
        *request = next;
        !(was_open && arrived)
    }
}

/// Mark the messages that could still get a reply as `lost`. The first cause
/// stays, so the user reads what happened first. Returns whether any changed.
fn drop_as(sessions: &mut HashMap<String, Request>, lost: Request) -> bool {
    let mut changed = false;
    for request in sessions.values_mut().filter(|r| matches!(r, Request::Open { .. } | Request::Overdue { .. } | Request::Missed { .. })) {
        *request = lost.clone();
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(minute: u32) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-31T10:00:00Z").unwrap().with_timezone(&Utc) + Duration::minutes(minute.into())
    }

    fn open(since: u32, heard: u32) -> Option<Request> {
        Some(Request::Open { since: at(since).to_rfc3339(), heard: at(heard) })
    }

    #[test]
    fn a_drop_reaches_only_its_own_orchestrator_and_a_new_message_opens_again() {
        let requests = OpenRequests::default();
        assert_eq!(requests.of("o1", "s1"), None);
        requests.open("o1", "s1", at(0));
        requests.open("o2", "s1", at(0));
        requests.drop_for("o1");
        assert_eq!(requests.of("o1", "s1"), Some(Request::Paused));
        assert_eq!(requests.of("o2", "s1"), open(0, 0));
        assert_eq!(requests.drop_all(), ["o2"], "o1 had none left to lose");
        assert_eq!((requests.of("o1", "s1"), requests.of("o2", "s1")), (Some(Request::Paused), Some(Request::TurnedOff)));
        assert!(requests.drop_all().is_empty(), "each tick while off tells nobody again");
        requests.open("o1", "s1", at(2));
        assert_eq!(requests.of("o1", "s1"), open(2, 2));
    }

    #[test]
    fn a_reply_that_did_not_arrive_is_missed_until_one_does() {
        let requests = OpenRequests::default();
        assert!(!requests.answered("o1", "s1", false, at(0)), "it asked nothing");
        requests.open("o1", "s1", at(0));
        assert!(!requests.answered("o1", "s1", true, at(1)), "an interim reply leaves it open");
        assert!(requests.answered("o1", "s1", false, at(2)));
        assert_eq!(requests.of("o1", "s1"), Some(Request::Missed { since: at(0).to_rfc3339() }));
        assert!(requests.answered("o1", "s1", true, at(3)));
        assert_eq!(requests.of("o1", "s1"), open(0, 3));
        requests.drop_for("o1");
        assert!(!requests.answered("o1", "s1", true, at(4)), "a dropped message stays dropped");
    }

    #[test]
    fn a_request_is_overdue_half_an_hour_after_the_last_word() {
        let requests = OpenRequests::default();
        requests.open("o1", "s1", at(0));
        requests.open("o2", "s2", at(0));
        assert!(requests.expire(at(29)).is_empty());
        assert!(!requests.answered("o2", "s2", true, at(20)), "an interim reply");
        assert_eq!(requests.expire(at(30)), ["o1"], "o2 wrote ten minutes ago");
        assert_eq!(requests.of("o1", "s1"), Some(Request::Overdue { since: at(0).to_rfc3339() }));
        assert!(requests.expire(at(31)).is_empty(), "told once");
        assert_eq!(requests.expire(at(50)), ["o2"]);
        assert!(requests.answered("o1", "s1", true, at(60)), "a late reply still counts");
        assert_eq!(requests.of("o1", "s1"), open(0, 60));
    }
}
