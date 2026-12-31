//! The messages from ordinary sessions that an orchestrator could still
//! answer.
//!
//! The router keeps the messages an orchestrator has not read in memory
//! only, and drops them when it is paused or turned off. This is kept in
//! memory too, so both are lost together when Automatic stops, and a
//! session never shows a wait for a reply that cannot come.

use std::collections::HashMap;
use std::sync::Mutex;

/// What became of the last message a session sent an orchestrator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The orchestrator has it, or will. It went at `since`, as RFC 3339.
    Open { since: String },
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
    /// Session `session_id` sent orchestrator `to` a message at `since`.
    pub fn open(&self, to: &str, session_id: &str, since: &str) {
        let mut sent = self.sent.lock().unwrap();
        sent.entry(to.to_string()).or_default().insert(session_id.to_string(), Request::Open { since: since.to_string() });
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
    /// `session_id`. Returns whether that changed its request.
    pub fn answered(&self, to: &str, session_id: &str, arrived: bool) -> bool {
        let mut sent = self.sent.lock().unwrap();
        let Some(request) = sent.get_mut(to).and_then(|sessions| sessions.get_mut(session_id)) else { return false };
        let now = match (&*request, arrived) {
            (Request::Open { since }, false) => Request::Missed { since: since.clone() },
            (Request::Missed { since }, true) => Request::Open { since: since.clone() },
            _ => return false,
        };
        *request = now;
        true
    }
}

/// Mark the messages that could still get a reply as `lost`. The first cause
/// stays, so the user reads what happened first. Returns whether any changed.
fn drop_as(sessions: &mut HashMap<String, Request>, lost: Request) -> bool {
    let mut changed = false;
    for request in sessions.values_mut().filter(|r| matches!(r, Request::Open { .. } | Request::Missed { .. })) {
        *request = lost.clone();
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_reaches_only_its_own_orchestrator_and_a_new_message_opens_again() {
        let requests = OpenRequests::default();
        assert_eq!(requests.of("o1", "s1"), None);
        requests.open("o1", "s1", "t1");
        requests.open("o2", "s1", "t1");
        requests.drop_for("o1");
        assert_eq!(requests.of("o1", "s1"), Some(Request::Paused));
        assert_eq!(requests.of("o2", "s1"), Some(Request::Open { since: "t1".into() }));
        assert_eq!(requests.drop_all(), ["o2"], "o1 had none left to lose");
        assert_eq!((requests.of("o1", "s1"), requests.of("o2", "s1")), (Some(Request::Paused), Some(Request::TurnedOff)));
        assert!(requests.drop_all().is_empty(), "each tick while off tells nobody again");
        requests.open("o1", "s1", "t2");
        assert_eq!(requests.of("o1", "s1"), Some(Request::Open { since: "t2".into() }));
    }

    #[test]
    fn a_reply_that_did_not_arrive_is_missed_until_one_does() {
        let requests = OpenRequests::default();
        assert!(!requests.answered("o1", "s1", false), "it asked nothing");
        requests.open("o1", "s1", "t1");
        assert!(!requests.answered("o1", "s1", true), "an interim reply leaves it open");
        assert!(requests.answered("o1", "s1", false));
        assert_eq!(requests.of("o1", "s1"), Some(Request::Missed { since: "t1".into() }));
        assert!(requests.answered("o1", "s1", true));
        assert_eq!(requests.of("o1", "s1"), Some(Request::Open { since: "t1".into() }));
        requests.drop_for("o1");
        assert!(!requests.answered("o1", "s1", true), "a dropped message stays dropped");
    }
}
