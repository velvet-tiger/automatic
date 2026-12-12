//! Review and merge state of a worker's work, and the stage machine.
//!
//! A worker's review verdict, check results, conflicts and merge are facts
//! about its branch, not about one orchestrator: a Reviewer records a
//! verdict that a Merge queue relies on. So they live in one file per
//! session, `<automatic dir>/orchestrators/work/<session id>.json`, written
//! only by Automatic. Each fact names the branch head it was true for; a
//! new commit makes it stale.
//!
//! [`stage_for`] decides a worker's stage from those facts and its git
//! state, with no model involved. [`parse_verdict`] reads a review worker's
//! verdict line.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::agent_sessions::events::SessionEvent;

use super::ledger::Stage;
use super::record::write_atomic;

/// The line a review worker ends its last message with.
pub const VERDICT_INSTRUCTION: &str = "End your final message with exactly one line, either \
`VERDICT: approved` or `VERDICT: changes_requested`. Put your findings above it.";

/// A reviewer's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Approved,
    ChangesRequested,
}

/// The verdict on the last non-empty line of `text`, if it is a verdict
/// line. Anything else, including a verdict earlier in the text, is none.
pub fn parse_verdict(text: &str) -> Option<Verdict> {
    let line = text.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    let line = line.trim_matches(|c| c == '`' || c == '*');
    let value = line.strip_prefix("VERDICT:").or_else(|| line.strip_prefix("Verdict:"))?.trim().to_ascii_lowercase();
    match value.as_str() {
        "approved" => Some(Verdict::Approved),
        "changes_requested" | "changes requested" => Some(Verdict::ChangesRequested),
        _ => None,
    }
}

/// The text of the agent's reply in the last turn of `events`.
pub fn last_reply(events: &[SessionEvent]) -> String {
    let start = events.iter().rposition(|e| matches!(e, SessionEvent::TurnStarted)).map_or(0, |i| i + 1);
    events[start..]
        .iter()
        .filter_map(|e| match e {
            SessionEvent::MessageChunk { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub verdict: Verdict,
    /// The branch head the review saw.
    pub head: String,
    /// The review worker's session id.
    pub reviewer: String,
    /// RFC 3339.
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checks {
    pub passed: bool,
    pub head: String,
    /// The exit code and the last lines of output.
    pub summary: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub head: String,
    pub target: String,
    pub files: Vec<String>,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    pub into: String,
    /// The merge commit.
    pub commit: String,
    pub at: String,
}

/// What is known about one worker's work. Every field defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkState {
    #[serde(default)]
    pub review: Option<Review>,
    #[serde(default)]
    pub checks: Option<Checks>,
    #[serde(default)]
    pub conflict: Option<Conflict>,
    #[serde(default)]
    pub merged: Option<Merged>,
    /// The stage the engine last worked out, so it moves work only once.
    #[serde(default)]
    pub stage: Option<Stage>,
}

impl WorkState {
    /// The review is an approval of `head`.
    pub fn approved(&self, head: &str) -> bool {
        self.review.as_ref().is_some_and(|r| r.verdict == Verdict::Approved && r.head == head)
    }

    /// Checks passed on `head`.
    pub fn checks_passed(&self, head: &str) -> bool {
        self.checks.as_ref().is_some_and(|c| c.passed && c.head == head)
    }
}

/// Where a worker's branch stands in git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    /// Uncommitted changes, or no commits the target lacks.
    NotReady,
    /// Committed, with commits the target lacks. `head` is the branch head.
    Ready { head: String },
    /// The target already has every commit.
    Merged,
}

/// The stage of a worker from its git state, whether a turn is running,
/// and what is known about its work. Pure.
///
/// - Merged: done.
/// - A turn running, or nothing committed to merge: working or waiting.
/// - Ready, but its head conflicts with the target: back with the author.
/// - Ready, approved and checked on this head: merge queue.
/// - Ready, with changes requested on this head: back with the author.
/// - Ready otherwise: review.
pub fn stage_for(readiness: &Readiness, turn_running: bool, state: &WorkState) -> Stage {
    if state.merged.is_some() || *readiness == Readiness::Merged {
        return Stage::Done;
    }
    if turn_running {
        return Stage::Working;
    }
    let Readiness::Ready { head } = readiness else { return Stage::Waiting };
    if state.conflict.as_ref().is_some_and(|c| &c.head == head) {
        return Stage::Waiting;
    }
    if state.approved(head) && state.checks_passed(head) {
        return Stage::MergeQueue;
    }
    if state.review.as_ref().is_some_and(|r| r.verdict == Verdict::ChangesRequested && &r.head == head) {
        return Stage::Waiting;
    }
    Stage::Review
}

/// Reads and writes work state files. One lock covers every change.
#[derive(Debug, Clone)]
pub struct WorkStore {
    dir: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl WorkStore {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir, lock: Arc::new(Mutex::new(())) }
    }

    /// `<automatic dir>/orchestrators/work`.
    pub fn default_location() -> Result<Self, String> {
        Ok(Self::at(crate::core::get_automatic_dir()?.join("orchestrators").join("work")))
    }

    fn path(&self, session_id: &str) -> Result<PathBuf, String> {
        uuid::Uuid::parse_str(session_id).map_err(|_| format!("'{}' is not a session id", session_id))?;
        Ok(self.dir.join(format!("{}.json", session_id)))
    }

    fn read_unlocked(&self, session_id: &str) -> Result<WorkState, String> {
        let path = self.path(session_id)?;
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("The work state of {} is damaged: {}", session_id, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(WorkState::default()),
            Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
        }
    }

    /// Session `session_id`'s work state. A missing file is an empty state.
    pub fn read(&self, session_id: &str) -> Result<WorkState, String> {
        let _held = self.lock.lock().unwrap();
        self.read_unlocked(session_id)
    }

    /// Change session `session_id`'s work state and save it.
    pub fn update<T>(&self, session_id: &str, change: impl FnOnce(&mut WorkState) -> T) -> Result<T, String> {
        let _held = self.lock.lock().unwrap();
        let mut state = self.read_unlocked(session_id)?;
        let result = change(&mut state);
        let text = serde_json::to_string_pretty(&state).map_err(|e| format!("Could not encode the work state: {}", e))?;
        write_atomic(&self.path(session_id)?, &text)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

    fn ready(head: &str) -> Readiness {
        Readiness::Ready { head: head.into() }
    }

    fn review(verdict: Verdict, head: &str) -> Option<Review> {
        Some(Review { verdict, head: head.into(), reviewer: "r".into(), at: "t".into() })
    }

    fn checks(passed: bool, head: &str) -> Option<Checks> {
        Some(Checks { passed, head: head.into(), summary: "".into(), at: "t".into() })
    }

    #[test]
    fn verdicts_are_read_from_the_last_line_only() {
        assert_eq!(parse_verdict("Looks good.\n\nVERDICT: approved\n"), Some(Verdict::Approved));
        assert_eq!(parse_verdict("Fix the test.\n`VERDICT: changes_requested`"), Some(Verdict::ChangesRequested));
        assert_eq!(parse_verdict("VERDICT: approved\nBut one more thing."), None, "an earlier verdict does not count");
        assert_eq!(parse_verdict("VERDICT: maybe"), None);
        assert_eq!(parse_verdict(""), None);
    }

    #[test]
    fn the_last_reply_is_the_last_turns_text() {
        let events = vec![
            SessionEvent::TurnStarted,
            SessionEvent::MessageChunk { text: "old".into() },
            SessionEvent::TurnStarted,
            SessionEvent::MessageChunk { text: "Fine.\nVERDICT: ".into() },
            SessionEvent::MessageChunk { text: "approved".into() },
        ];
        assert_eq!(parse_verdict(&last_reply(&events)), Some(Verdict::Approved));
    }

    #[test]
    fn the_stage_machine_moves_work_from_review_to_the_queue_to_done() {
        let mut state = WorkState::default();
        assert_eq!(stage_for(&Readiness::NotReady, true, &state), Stage::Working);
        assert_eq!(stage_for(&Readiness::NotReady, false, &state), Stage::Waiting);
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::Review, "a turn ended with the branch ready");

        state.review = review(Verdict::Approved, "h1");
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::Review, "checks have not passed yet");
        state.checks = checks(true, "h1");
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::MergeQueue);
        assert_eq!(stage_for(&ready("h2"), false, &state), Stage::Review, "a new commit needs a new review");

        state.checks = checks(false, "h1");
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::Review, "failing checks keep it out of the queue");

        state.review = review(Verdict::ChangesRequested, "h1");
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::Waiting, "back with the author");

        state.conflict = Some(Conflict { head: "h1".into(), target: "main".into(), files: vec![], at: "t".into() });
        state.review = review(Verdict::Approved, "h1");
        state.checks = checks(true, "h1");
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::Waiting, "a conflict goes back to the author");

        state.merged = Some(Merged { into: "main".into(), commit: "m".into(), at: "t".into() });
        assert_eq!(stage_for(&ready("h1"), false, &state), Stage::Done);
        assert_eq!(stage_for(&Readiness::Merged, false, &WorkState::default()), Stage::Done);
    }

    #[test]
    fn the_store_round_trips_and_refuses_bad_ids() {
        let dir = tempfile::tempdir().unwrap();
        let store = WorkStore::at(dir.path().to_path_buf());
        assert_eq!(store.read(S).unwrap(), WorkState::default());
        store.update(S, |s| s.checks = checks(true, "h")).unwrap();
        assert!(store.read(S).unwrap().checks_passed("h"));
        assert!(store.read("../x").is_err());
    }
}
