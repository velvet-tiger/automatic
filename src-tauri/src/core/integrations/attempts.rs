//! Sign-ins the user can cancel, by an id the interface makes for each.
//!
//! A cancel and the writes of a sign-in take the same lock, so exactly one of
//! them wins: either nothing is stored, or the cancel learns which account
//! was. A cancel holds no other lock while it waits, so it cannot deadlock.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

const CANCELLED: &str = "The sign-in was cancelled.";

/// How many finished attempts are remembered, so that a cancel arriving late
/// still learns what its attempt recorded.
const REMEMBERED: usize = 64;

enum Stage {
    /// Nothing is stored yet, or storing failed.
    Open,
    Cancelled,
    /// The sign-in of this connection is stored.
    Recorded(String),
}

/// One sign-in, from the click to the stored token.
pub struct SignInAttempt {
    stage: Mutex<Stage>,
    cancelled: Notify,
}

static ATTEMPTS: Mutex<VecDeque<(String, Arc<SignInAttempt>)>> = Mutex::new(VecDeque::new());

/// A panic leaves a list or a stage that is still true.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_attempt_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
}

/// Add an attempt and forget the oldest ones no command is running.
fn remember(
    attempts: &mut VecDeque<(String, Arc<SignInAttempt>)>,
    id: &str,
    stage: Stage,
) -> Arc<SignInAttempt> {
    while attempts.len() >= REMEMBERED {
        let Some(at) = attempts.iter().position(|(_, a)| Arc::strong_count(a) == 1) else { break };
        attempts.remove(at);
    }
    let attempt =
        Arc::new(SignInAttempt { stage: Mutex::new(stage), cancelled: Notify::new() });
    attempts.push_back((id.to_string(), Arc::clone(&attempt)));
    attempt
}

impl SignInAttempt {
    /// Start the attempt `id`. An error when that id was used before, or was
    /// cancelled before it started.
    pub fn begin(id: &str) -> Result<Arc<Self>, String> {
        if !is_attempt_id(id) {
            return Err("This sign-in has no valid attempt id.".to_string());
        }
        let mut attempts = lock(&ATTEMPTS);
        match attempts.iter().find(|(known, _)| known == id) {
            None => Ok(remember(&mut attempts, id, Stage::Open)),
            Some((_, known)) if matches!(*lock(&known.stage), Stage::Cancelled) => {
                Err(CANCELLED.to_string())
            }
            Some(_) => Err("This sign-in was already started.".to_string()),
        }
    }

    /// Run `sign_in`, and drop it as soon as the attempt is cancelled. That
    /// closes the port that waits for the browser.
    pub(crate) async fn unless_cancelled<T>(
        &self,
        sign_in: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        tokio::select! {
            biased;
            () = self.cancelled.notified() => Err(CANCELLED.to_string()),
            result = sign_in => result,
        }
    }

    /// Run `store`, which writes the sign-in of `connection`, unless the
    /// attempt was cancelled. A cancel waits until it is done. When `store`
    /// fails it must have taken back what it wrote.
    pub(crate) fn record<T>(
        &self,
        connection: &str,
        store: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut stage = lock(&self.stage);
        if matches!(*stage, Stage::Cancelled) {
            return Err(CANCELLED.to_string());
        }
        let stored = store()?;
        *stage = Stage::Recorded(connection.to_string());
        Ok(stored)
    }

    fn cancel(&self) -> Option<String> {
        let mut stage = lock(&self.stage);
        if let Stage::Recorded(connection) = &*stage {
            return Some(connection.clone());
        }
        *stage = Stage::Cancelled;
        self.cancelled.notify_one();
        None
    }
}

/// Cancel the attempt `id`. Returns the connection whose sign-in it already
/// stored. `None` means nothing was stored and nothing will be, also for an
/// attempt that has not started yet.
pub fn cancel_sign_in(id: &str) -> Option<String> {
    if !is_attempt_id(id) {
        return None;
    }
    let attempt = {
        let mut attempts = lock(&ATTEMPTS);
        match attempts.iter().find(|(known, _)| known == id) {
            Some((_, attempt)) => Arc::clone(attempt),
            None => {
                remember(&mut attempts, id, Stage::Cancelled);
                return None;
            }
        }
    };
    attempt.cancel()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_before_the_start_stops_the_attempt() {
        assert_eq!(cancel_sign_in("attempt-early"), None);
        let refused = SignInAttempt::begin("attempt-early").err();
        assert_eq!(refused.as_deref(), Some(CANCELLED));
        assert_eq!(cancel_sign_in(""), None);
        assert!(SignInAttempt::begin("").is_err());
    }

    #[test]
    fn an_attempt_id_works_once() {
        let _running = SignInAttempt::begin("attempt-once").expect("begin");
        assert!(SignInAttempt::begin("attempt-once").is_err());
    }

    #[test]
    fn a_cancelled_attempt_stores_nothing_and_a_stored_one_says_so() {
        let attempt = SignInAttempt::begin("attempt-lost").expect("begin");
        assert_eq!(cancel_sign_in("attempt-lost"), None);
        attempt.record("account", || -> Result<(), String> { panic!("stored") }).expect_err("cancelled");

        let attempt = SignInAttempt::begin("attempt-won").expect("begin");
        attempt.record("account", || Ok(())).expect("store");
        drop(attempt);
        assert_eq!(cancel_sign_in("attempt-won").as_deref(), Some("account"));

        let attempt = SignInAttempt::begin("attempt-failed").expect("begin");
        attempt.record("account", || Err::<(), _>("full".to_string())).expect_err("fails");
        assert_eq!(cancel_sign_in("attempt-failed"), None);
    }

    #[test]
    fn a_running_attempt_is_never_forgotten() {
        let mut attempts = VecDeque::new();
        let running = remember(&mut attempts, "running", Stage::Open);
        for n in 0..REMEMBERED * 2 {
            remember(&mut attempts, &n.to_string(), Stage::Open);
        }
        assert_eq!(attempts.len(), REMEMBERED);
        assert!(attempts.iter().any(|(_, attempt)| Arc::ptr_eq(attempt, &running)));
    }
}
