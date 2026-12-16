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

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::agent_sessions::activity::SessionActivity;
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

/// The text of the agent's reply in the last turn of `events`. A
/// subagent's own text is not part of it.
pub fn last_reply(events: &[SessionEvent]) -> String {
    let start = events.iter().rposition(|e| matches!(e, SessionEvent::TurnStarted)).map_or(0, |i| i + 1);
    events[start..]
        .iter()
        .filter_map(|e| match e {
            SessionEvent::MessageChunk { text, subagent_id: None } => Some(text.as_str()),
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
    /// The engine's message about this conflict reached the author. Set
    /// only after delivery, so a held message is tried again on the next
    /// merge. Files written before this field read as not sent.
    #[serde(default)]
    pub sent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    pub into: String,
    /// The merge commit.
    pub commit: String,
    /// The branch head that was merged. A later commit reopens the work.
    pub head: String,
    pub at: String,
}

/// A review the engine started: only this reviewer's verdict counts, and
/// only while the work is still at this head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingReview {
    /// The review worker's session id.
    pub reviewer: String,
    /// The author's branch head the reviewer was given.
    pub head: String,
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
    #[serde(default)]
    pub pending_review: Option<PendingReview>,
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

    /// Checks do not hold `head` back: they passed on it, or none are
    /// required because the user set no check command for the project.
    pub fn checks_clear(&self, head: &str, checks_required: bool) -> bool {
        !checks_required || self.checks_passed(head)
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

/// The stage of a worker from what it is doing (`None` when it is not
/// running), its git state, and what is known about its work. Pure. The
/// git state matters only when the worker is not mid-turn or asking.
///
/// - Mid-turn: working. Asking the user: question.
/// - The target has every commit, or this head was merged: done. A new
///   commit after a merge reopens the work.
/// - Nothing committed to merge: waiting, or ended when not running.
/// - Ready, but its head conflicts with the target: back with the author.
/// - Ready, approved and checked on this head: merge queue. With
///   `checks_required` false (no check command), approval is enough.
/// - Ready, with changes requested on this head: back with the author.
/// - Ready otherwise: review.
pub fn stage_for(activity: Option<SessionActivity>, readiness: &Readiness, state: &WorkState, checks_required: bool) -> Stage {
    match activity {
        Some(SessionActivity::Working) => return Stage::Working,
        Some(SessionActivity::Question | SessionActivity::NeedsApproval) => return Stage::Question,
        _ => {}
    }
    let head = match readiness {
        Readiness::Merged => return Stage::Done,
        Readiness::NotReady if activity.is_none() => return Stage::Ended,
        Readiness::NotReady => return Stage::Waiting,
        Readiness::Ready { head } => head,
    };
    if state.merged.as_ref().is_some_and(|m| &m.head == head) {
        return Stage::Done;
    }
    if state.conflict.as_ref().is_some_and(|c| &c.head == head) {
        return Stage::Waiting;
    }
    if state.approved(head) && state.checks_clear(head, checks_required) {
        return Stage::MergeQueue;
    }
    if state.review.as_ref().is_some_and(|r| r.verdict == Verdict::ChangesRequested && &r.head == head) {
        return Stage::Waiting;
    }
    Stage::Review
}

/// Reads and writes work state files. Each session's state has a lock of
/// its own, held across a read, a change and the write. A step that holds
/// one session's lock while it reads git, such as
/// [`super::engine::Engine::refresh`], never holds up another session's.
#[derive(Debug, Clone)]
pub struct WorkStore {
    dir: PathBuf,
    locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

impl WorkStore {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir, locks: Arc::default() }
    }

    /// Run `work` under session `session_id`'s lock. The lock is dropped
    /// from the map once no one else holds or waits for it, so the map
    /// keeps only the sessions in use.
    fn locked<T>(&self, session_id: &str, work: impl FnOnce() -> T) -> T {
        let lock = Arc::clone(self.locks.lock().unwrap().entry(session_id.to_string()).or_default());
        let result = {
            let _held = lock.lock().unwrap();
            work()
        };
        let mut locks = self.locks.lock().unwrap();
        // The map's copy and this one: no one else can reach it without
        // the map's lock, which is held here.
        if Arc::strong_count(&lock) == 2 {
            locks.remove(session_id);
        }
        result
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
        self.locked(session_id, || self.read_unlocked(session_id))
    }

    /// Change session `session_id`'s work state with a change that can
    /// fail, under its lock. Nothing is saved when it fails.
    pub fn try_update<T>(&self, session_id: &str, change: impl FnOnce(&mut WorkState) -> Result<T, String>) -> Result<T, String> {
        self.locked(session_id, || {
            let mut state = self.read_unlocked(session_id)?;
            let result = change(&mut state)?;
            let text = serde_json::to_string_pretty(&state).map_err(|e| format!("Could not encode the work state: {}", e))?;
            fs::create_dir_all(&self.dir).map_err(|e| format!("Could not create {}: {}", self.dir.display(), e))?;
            write_atomic(&self.path(session_id)?, &text)?;
            Ok(result)
        })
    }

    /// Change session `session_id`'s work state and save it.
    pub fn update<T>(&self, session_id: &str, change: impl FnOnce(&mut WorkState) -> T) -> Result<T, String> {
        self.try_update(session_id, |state| Ok(change(state)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11";

    #[test]
    fn a_change_to_one_session_never_holds_up_another() {
        const OTHER: &str = "7b1c0f2e-9a4d-4c3e-8f21-5d6e7a8b9c0d";
        let dir = tempfile::tempdir().unwrap();
        let store = WorkStore::at(dir.path().to_path_buf());
        let other = store.clone();
        store
            .try_update(S, |_| {
                // Holding S's lock, as a refresh does while it reads git.
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || tx.send(other.update(OTHER, |s| s.stage = Some(Stage::Working))).unwrap());
                rx.recv_timeout(std::time::Duration::from_secs(5)).expect("another session's change waited for this lock")
            })
            .unwrap();
        assert_eq!(store.read(OTHER).unwrap().stage, Some(Stage::Working));
        assert!(store.locks.lock().unwrap().is_empty(), "no lock is kept for a session no one uses");
    }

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
            SessionEvent::MessageChunk { text: "old".into(), subagent_id: None },
            SessionEvent::TurnStarted,
            SessionEvent::MessageChunk { text: "Fine.\nVERDICT: ".into(), subagent_id: None },
            SessionEvent::MessageChunk { text: "approved".into(), subagent_id: None },
            // A subagent's text is not the agent's reply.
            SessionEvent::MessageChunk { text: "\nVERDICT: changes_requested".into(), subagent_id: Some("a1".into()) },
        ];
        assert_eq!(parse_verdict(&last_reply(&events)), Some(Verdict::Approved));
    }

    #[test]
    fn the_stage_machine_moves_work_from_review_to_the_queue_to_done() {
        use SessionActivity::*;
        let waiting = Some(Waiting);
        let mut state = WorkState::default();
        assert_eq!(stage_for(Some(Working), &Readiness::NotReady, &state, true), Stage::Working);
        assert_eq!(stage_for(Some(Question), &ready("h1"), &state, true), Stage::Question);
        assert_eq!(stage_for(waiting, &Readiness::NotReady, &state, true), Stage::Waiting);
        assert_eq!(stage_for(None, &Readiness::NotReady, &state, true), Stage::Ended, "ended with nothing to merge");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Review, "a turn ended with the branch ready");
        assert_eq!(stage_for(None, &ready("h1"), &state, true), Stage::Review, "an ended session's work still needs review");

        state.review = review(Verdict::Approved, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Review, "checks have not passed yet");
        state.checks = checks(true, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::MergeQueue);
        assert_eq!(stage_for(waiting, &ready("h2"), &state, true), Stage::Review, "a new commit needs a new review");

        state.checks = checks(false, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Review, "failing checks keep it out of the queue");

        state.review = review(Verdict::ChangesRequested, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Waiting, "back with the author");

        state.conflict = Some(Conflict { head: "h1".into(), target: "main".into(), files: vec![], at: "t".into(), sent: false });
        state.review = review(Verdict::Approved, "h1");
        state.checks = checks(true, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Waiting, "a conflict goes back to the author");

        state.merged = Some(Merged { into: "main".into(), commit: "m".into(), head: "h1".into(), at: "t".into() });
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Done);
        assert_eq!(stage_for(waiting, &ready("h3"), &state, true), Stage::Review, "a commit after the merge reopens the work");
        assert_eq!(stage_for(None, &Readiness::Merged, &WorkState::default(), true), Stage::Done);
    }

    #[test]
    fn approved_work_skips_checks_when_none_are_required() {
        let waiting = Some(SessionActivity::Waiting);
        let mut state = WorkState::default();
        assert_eq!(stage_for(waiting, &ready("h1"), &state, false), Stage::Review, "still needs a review");
        state.review = review(Verdict::Approved, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, false), Stage::MergeQueue, "no check command");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Review, "a check command needs a run");
        state.checks = checks(false, "h1");
        assert_eq!(stage_for(waiting, &ready("h1"), &state, true), Stage::Review, "failing checks hold it back");
        assert!(state.checks_clear("h1", false));
        assert!(!state.checks_clear("h1", true));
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
