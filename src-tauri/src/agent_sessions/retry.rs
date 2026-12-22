//! Retries a failed turn after a fault that may pass by itself.
//!
//! A turn can fail because the connection dropped, the service was
//! overloaded, or the account hit a rate limit. Outages often last minutes,
//! so the waits grow to an hour. When the last wait's retry fails too, the
//! turn stays failed and the user decides what to do next.
//!
//! This module holds the decisions and the timer's state. [`super::session`]
//! owns the clock and the I/O.

use std::time::Duration;

use tokio::time::Instant;

use super::events::{SessionEvent, TurnStop};
use super::pause::paused_after;

/// What the agent reads before each retry. It asks the agent to check its
/// work first, because the failed turn may already have changed files.
pub const CARRY_ON: &str = "The model service failed or could not be reached during your last turn, so that turn stopped. Check what you had already done, then carry on from where you stopped.";

/// The waits before each retry, in order. A turn that fails after the last
/// wait is not retried again.
pub const RETRY_DELAYS: &[Duration] = &[
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(60 * 60),
];

/// Codes Node prints for a failed connection, and the CLI's own text for one.
const NETWORK_FAULTS: [&str; 7] = [
    "ENOTFOUND",
    "EAI_AGAIN",
    "ECONNRESET",
    "ETIMEDOUT",
    "ECONNREFUSED",
    "reach the API server",
    "Connection dropped",
];

/// Error kinds the API sends with a rate limit or an overload.
const SERVICE_FAULTS: [&str; 2] = ["rate_limit_error", "overloaded_error"];

/// Whether a failed turn's message names a fault that may pass.
///
/// Connection failures, rate limits, overloads and 5xx responses are
/// transient. Authentication, billing and invalid-request errors are not:
/// a retry would fail the same way.
pub fn is_transient(message: &str) -> bool {
    NETWORK_FAULTS.iter().any(|fault| message.contains(fault))
        || SERVICE_FAULTS.iter().any(|kind| message.contains(kind))
        || api_status(message).is_some_and(|status| status == 429 || (500..600).contains(&status))
}

/// The HTTP status in an `API Error: <status> ...` message, if it has one.
fn api_status(message: &str) -> Option<u16> {
    let rest = message.strip_prefix("API Error: ")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// A retry the session waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scheduled {
    /// 1 for the first retry of the failed turn.
    pub attempt: usize,
    /// How many retries the schedule allows in all.
    pub max: usize,
    pub delay: Duration,
}

/// The retries of the current run of failed turns, the retry that is
/// waiting to fire, and whether the user paused the session. A paused
/// session is never retried: a retry tells the agent to carry on.
#[derive(Debug)]
pub struct RetryTimer {
    delays: &'static [Duration],
    used: usize,
    due: Option<Instant>,
    paused: bool,
}

impl RetryTimer {
    pub fn new(delays: &'static [Duration]) -> Self {
        Self {
            delays,
            used: 0,
            due: None,
            paused: false,
        }
    }

    /// This timer for a session that starts `paused`, such as one that
    /// resumes after the app restarted.
    pub fn starting_paused(self, paused: bool) -> Self {
        Self { paused, ..self }
    }

    /// Whether the last message the agent took was the pause message.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// When the waiting retry fires, if one waits.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// The waiting retry fired. The caller sends [`CARRY_ON`] next.
    pub fn fired(&mut self) {
        self.due = None;
    }

    /// Updates the timer for the events a step emitted, as they were at
    /// `now`. Returns the events to emit for the change.
    pub fn observe(&mut self, events: &[SessionEvent], now: Instant) -> Vec<SessionEvent> {
        if let Some(paused) = last_prompt_pauses(events) {
            self.paused = paused;
        }
        let mut changes = Vec::new();
        if self.due.is_some()
            && events
                .iter()
                .any(|e| matches!(e, SessionEvent::TurnStarted))
        {
            // The CLI started a turn of its own. A retry sent now would
            // steer that turn, so the retry waits for the next failure.
            changes.extend(self.cancel());
        }
        if let Some((stop, message)) = last_turn_end(events) {
            if let Some(next) = self.turn_ended(stop, message) {
                self.due = Some(now + next.delay);
                changes.push(SessionEvent::RetryScheduled {
                    attempt: next.attempt,
                    max_retries: next.max,
                    delay_ms: u64::try_from(next.delay.as_millis()).unwrap_or(u64::MAX),
                });
            }
        }
        changes
    }

    /// The user sent a message, compacted or stopped the session. A waiting
    /// retry is dropped, and the next failure starts a new run of retries.
    pub fn user_acted(&mut self) -> Vec<SessionEvent> {
        self.used = 0;
        self.cancel()
    }

    fn cancel(&mut self) -> Vec<SessionEvent> {
        match self.due.take() {
            Some(_) => vec![SessionEvent::RetryCancelled],
            None => Vec::new(),
        }
    }

    fn turn_ended(&mut self, stop: TurnStop, message: Option<&str>) -> Option<Scheduled> {
        let transient = !self.paused && stop == TurnStop::Failed && message.is_some_and(is_transient);
        match self.delays.get(self.used) {
            Some(&delay) if transient => {
                self.used += 1;
                Some(Scheduled {
                    attempt: self.used,
                    max: self.delays.len(),
                    delay,
                })
            }
            // A turn that completes, is stopped, fails for another reason, or
            // ends while the session is paused ends the run. So does a turn that fails after the last retry.
            _ => {
                self.used = 0;
                None
            }
        }
    }
}

/// Whether the last message taken in `events` pauses the session. `None`
/// when no message was taken.
fn last_prompt_pauses(events: &[SessionEvent]) -> Option<bool> {
    events.iter().rev().find_map(|event| match event {
        SessionEvent::UserPrompt { origin, .. } => Some(paused_after(origin.as_ref())),
        _ => None,
    })
}

/// The stop and message of the last turn that ended in `events`.
fn last_turn_end(events: &[SessionEvent]) -> Option<(TurnStop, Option<&str>)> {
    events.iter().rev().find_map(|event| match event {
        SessionEvent::TurnEnded { stop, message } => Some((*stop, message.as_deref())),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &[Duration] = &[Duration::from_secs(1), Duration::from_secs(2)];

    fn failed(message: &str) -> SessionEvent {
        SessionEvent::TurnEnded {
            stop: TurnStop::Failed,
            message: Some(message.into()),
        }
    }

    fn scheduled(attempt: usize, max: usize, delay_ms: u64) -> SessionEvent {
        SessionEvent::RetryScheduled {
            attempt,
            max_retries: max,
            delay_ms,
        }
    }

    #[test]
    fn the_dns_failure_from_the_screen_is_transient() {
        let message =
            "API Error: Can't reach the API server — check your internet or DNS (ENOTFOUND)";
        assert!(is_transient(message));
    }

    #[test]
    fn connection_rate_limit_overload_and_server_errors_are_transient() {
        for message in [
            "API Error: Connection dropped (ECONNRESET). A VPN, firewall, or security tool may be blocking it.",
            "getaddrinfo EAI_AGAIN api.anthropic.com",
            "API Error: 429 rate limited",
            "API Error: 500 internal error",
            "API Error: 503 unavailable",
            "API Error: 529 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\"}}",
            "{\"error\":{\"type\":\"rate_limit_error\"}}",
        ] {
            assert!(is_transient(message), "should retry: {}", message);
        }
    }

    #[test]
    fn authentication_billing_and_request_errors_are_not_transient() {
        for message in [
            "API Error: 401 invalid x-api-key",
            "API Error: 400 invalid request",
            "API Error: 403 forbidden",
            "Credit balance is too low",
            "The turn failed (error_during_execution)",
            "API Error: 5 is not a status",
        ] {
            assert!(!is_transient(message), "should not retry: {}", message);
        }
    }

    #[test]
    fn each_failure_waits_for_the_next_delay_and_the_last_one_gives_up() {
        let now = Instant::now();
        let mut timer = RetryTimer::new(TWO);
        assert_eq!(
            timer.observe(&[failed("API Error: 503")], now),
            vec![scheduled(1, 2, 1000)]
        );
        assert_eq!(timer.due(), Some(now + Duration::from_secs(1)));
        timer.fired();
        assert_eq!(
            timer.observe(&[failed("API Error: 503")], now),
            vec![scheduled(2, 2, 2000)]
        );
        timer.fired();
        assert!(timer.observe(&[failed("API Error: 503")], now).is_empty());
        assert_eq!(timer.due(), None);
    }

    #[test]
    fn a_completed_turn_starts_the_next_run_of_retries_again() {
        let now = Instant::now();
        let mut timer = RetryTimer::new(TWO);
        timer.observe(&[failed("API Error: 503")], now);
        timer.fired();
        let completed = SessionEvent::TurnEnded {
            stop: TurnStop::Completed,
            message: None,
        };
        assert!(timer.observe(&[completed], now).is_empty());
        assert_eq!(
            timer.observe(&[failed("API Error: 503")], now),
            vec![scheduled(1, 2, 1000)]
        );
    }

    #[test]
    fn a_failure_that_is_not_transient_is_not_retried() {
        let now = Instant::now();
        let mut timer = RetryTimer::new(TWO);
        assert!(timer
            .observe(&[failed("API Error: 401 invalid x-api-key")], now)
            .is_empty());
        assert_eq!(timer.due(), None);
    }

    #[test]
    fn a_user_message_drops_the_waiting_retry_and_starts_again() {
        let now = Instant::now();
        let mut timer = RetryTimer::new(TWO);
        timer.observe(&[failed("API Error: 503")], now);
        assert_eq!(timer.user_acted(), vec![SessionEvent::RetryCancelled]);
        assert_eq!(timer.due(), None);
        assert_eq!(
            timer.observe(&[failed("API Error: 503")], now),
            vec![scheduled(1, 2, 1000)]
        );
    }

    #[test]
    fn a_paused_session_is_not_retried_until_another_message_is_taken() {
        use crate::agent_sessions::events::PromptOrigin;
        let prompt = |origin| SessionEvent::UserPrompt { text: "t".into(), attachments: Vec::new(), origin };
        let now = Instant::now();
        let mut timer = RetryTimer::new(TWO);
        timer.observe(&[prompt(Some(PromptOrigin::Pause))], now);
        assert!(timer.paused());
        assert!(timer.observe(&[failed("API Error: 503")], now).is_empty());
        assert_eq!(timer.due(), None);
        timer.observe(&[prompt(None)], now);
        assert_eq!(timer.observe(&[failed("API Error: 503")], now), vec![scheduled(1, 2, 1000)]);

        let mut resumed = RetryTimer::new(TWO).starting_paused(true);
        assert!(resumed.observe(&[failed("API Error: 503")], now).is_empty());
    }

    #[test]
    fn a_user_action_with_no_waiting_retry_changes_nothing_visible() {
        let mut timer = RetryTimer::new(TWO);
        assert!(timer.user_acted().is_empty());
    }

    #[test]
    fn a_turn_the_cli_starts_itself_drops_the_waiting_retry_and_keeps_the_count() {
        let now = Instant::now();
        let mut timer = RetryTimer::new(TWO);
        timer.observe(&[failed("API Error: 503")], now);
        assert_eq!(
            timer.observe(&[SessionEvent::TurnStarted], now),
            vec![SessionEvent::RetryCancelled]
        );
        assert_eq!(
            timer.observe(&[failed("API Error: 503")], now),
            vec![scheduled(2, 2, 2000)]
        );
    }
}
