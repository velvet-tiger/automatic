//! Holds: why a session was put on hold, and what the hold cut off.
//!
//! A hold ends the session's CLI. A turn that was running stops, open
//! approvals and questions are withdrawn, and background tasks such as
//! shell commands end with it. For an orchestrator's hold or a pause, the
//! session record keeps what was cut off ([`HeldWith`]) until the agent
//! takes its next message, so the orchestrator's release, or the user's
//! next resume, can tell the agent to pick it up again
//! ([`continue_prompt`]). The user's own hold keeps nothing: the user
//! stopped the work and picks it up themselves.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::activity::SessionActivity;
use super::events::{is_format_or_separator, SessionEvent, SubagentStatus};

/// Who put a session on hold, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HoldReason {
    /// The user paused the orchestrator that started the session. Resuming
    /// the orchestrator releases it.
    Pause,
    /// An orchestrator held it with `orch_hold`.
    Orchestrator,
    /// The user held it.
    User,
}

/// What a session was doing when it was put on hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldWith {
    /// A turn or a subagent was running, or the agent waited on an
    /// approval or a question inside a turn.
    #[serde(default)]
    pub mid_turn: bool,
    /// The approvals and questions that were open, in the order asked, as
    /// short descriptions.
    #[serde(default)]
    pub open_requests: Vec<String>,
    /// Background tasks that were open, such as shell commands. The
    /// transcript does not record their commands, only how many there were.
    #[serde(default)]
    pub background_tasks: usize,
}

impl HeldWith {
    /// Whether the hold cut anything off.
    pub fn cut_off_anything(&self) -> bool {
        self.mid_turn || !self.open_requests.is_empty() || self.background_tasks > 0
    }
}

/// The most open requests a [`HeldWith`] keeps.
const MAX_REQUESTS: usize = 10;
/// The longest description of one open request, in characters.
const REQUEST_CHARS: usize = 200;

/// What a session doing `activity`, with `background_tasks` open and
/// transcript `events`, would lose to a hold now. `activity` is `None` for
/// a session that is not running, which loses nothing.
pub fn held_with(activity: Option<SessionActivity>, background_tasks: usize, events: &[SessionEvent]) -> HeldWith {
    let Some(activity) = activity else { return HeldWith::default() };
    HeldWith {
        mid_turn: matches!(activity, SessionActivity::Working | SessionActivity::Question | SessionActivity::NeedsApproval),
        open_requests: open_requests(events),
        background_tasks,
    }
}

/// One open request, as [`open_requests`] tracks it.
struct OpenRequest {
    id: String,
    approval: bool,
    /// The subagent that asked. `None`: the main agent asked.
    asker: Option<String>,
    description: String,
}

/// The approvals and questions still open at the end of `events`, as the
/// session's activity tracks them: a turn's end withdraws approvals, except
/// a running subagent's, a subagent's end withdraws its own, and the end or
/// restart of the CLI withdraws everything.
fn open_requests(events: &[SessionEvent]) -> Vec<String> {
    // In the order asked.
    let mut open: Vec<OpenRequest> = Vec::new();
    let mut running: HashSet<&str> = HashSet::new();
    for event in events {
        match event {
            SessionEvent::PermissionRequested { request_id, title, subagent_id, .. } => {
                open.retain(|r| r.id != *request_id);
                open.push(OpenRequest {
                    id: request_id.clone(),
                    approval: true,
                    asker: subagent_id.clone(),
                    description: format!("an approval for {}", clip(title)),
                });
            }
            SessionEvent::QuestionAsked { request_id, questions, subagent_id, .. } => {
                let asked = questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" / ");
                open.retain(|r| r.id != *request_id);
                open.push(OpenRequest {
                    id: request_id.clone(),
                    approval: false,
                    asker: subagent_id.clone(),
                    description: format!("a question: {}", clip(&asked)),
                });
            }
            SessionEvent::SubagentUpdated { subagent_id, status, .. } => {
                if *status == SubagentStatus::Running {
                    running.insert(subagent_id);
                } else {
                    running.remove(subagent_id.as_str());
                    open.retain(|r| r.asker.as_deref() != Some(subagent_id.as_str()));
                }
            }
            SessionEvent::PermissionResolved { request_id } => open.retain(|r| r.id != *request_id),
            SessionEvent::TurnEnded { .. } => {
                open.retain(|r| !r.approval || r.asker.as_deref().is_some_and(|id| running.contains(id)))
            }
            SessionEvent::Exited { .. } | SessionEvent::Resumed | SessionEvent::ResumedAfterRestart { .. } => {
                open.clear();
                running.clear();
            }
            _ => {}
        }
    }
    open.into_iter().take(MAX_REQUESTS).map(|r| r.description).collect()
}

/// `text` on one line, cut to [`REQUEST_CHARS`]. The worker wrote it, and
/// it goes into a message shown as Automatic's or an orchestrator's, so
/// control, format and separator characters, which could hide what it
/// says, are dropped.
fn clip(text: &str) -> String {
    let shown: String = text.chars().filter(|&c| c.is_whitespace() || !(c.is_control() || is_format_or_separator(c))).collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(REQUEST_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

/// The message Automatic sends a released session so it carries on with
/// what the hold cut off. `None` when the hold cut nothing off: a session
/// that had finished its turn waits for its next message as before.
pub fn continue_prompt(held: &HeldWith) -> Option<String> {
    if !held.cut_off_anything() {
        return None;
    }
    let mut lines = vec!["You were held and resumed. These were cut off:".to_string()];
    if held.mid_turn {
        lines.push("- the turn you were working on".into());
    }
    for request in &held.open_requests {
        lines.push(format!("- {}", request));
    }
    match held.background_tasks {
        0 => {}
        1 => lines.push("- 1 background task, such as a shell command".into()),
        n => lines.push(format!("- {} background tasks, such as shell commands", n)),
    }
    lines.push("Continue where you left off, and rerun anything that was cut off.".into());
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::events::{Question, TurnStop};

    fn approval(id: &str, title: &str) -> SessionEvent {
        SessionEvent::PermissionRequested {
            request_id: id.into(),
            title: title.into(),
            detail: "d".into(),
            reason: None,
            options: Vec::new(),
            complete: true,
            subagent_id: None,
        }
    }

    fn question(id: &str, text: &str) -> SessionEvent {
        let q = Question {
            id: "q".into(),
            header: String::new(),
            question: text.into(),
            options: Vec::new(),
            multi_select: false,
            allow_other: true,
            secret: false,
        };
        SessionEvent::QuestionAsked { request_id: id.into(), questions: vec![q], answer_as_message: false, subagent_id: None }
    }

    #[test]
    fn a_session_that_is_not_running_loses_nothing() {
        let held = held_with(None, 3, &[approval("a", "Run tests")]);
        assert_eq!(held, HeldWith::default());
        assert_eq!(continue_prompt(&held), None);
    }

    #[test]
    fn an_idle_session_with_a_finished_turn_gets_no_prompt() {
        let events = [SessionEvent::TurnStarted, SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }];
        let held = held_with(Some(SessionActivity::Waiting), 0, &events);
        assert!(!held.cut_off_anything());
        assert_eq!(continue_prompt(&held), None);
    }

    #[test]
    fn open_approvals_questions_and_tasks_are_kept_in_order() {
        let events = [
            approval("old", "Old"),
            SessionEvent::Exited { code: Some(0), requested: true },
            SessionEvent::Resumed,
            SessionEvent::TurnStarted,
            approval("done", "Done"),
            SessionEvent::PermissionResolved { request_id: "done".into() },
            question("q1", "Which  database?\nPick one"),
            approval("a1", "Run `make test`"),
        ];
        let held = held_with(Some(SessionActivity::Question), 2, &events);
        assert!(held.mid_turn);
        assert_eq!(held.open_requests, vec!["a question: Which database? Pick one", "an approval for Run `make test`"]);
        assert_eq!(held.background_tasks, 2);
        let prompt = continue_prompt(&held).unwrap();
        assert!(prompt.starts_with("You were held and resumed. These were cut off:"));
        assert!(prompt.contains("- the turn you were working on"));
        assert!(prompt.contains("- an approval for Run `make test`"));
        assert!(prompt.contains("- 2 background tasks"));
        assert!(prompt.ends_with("Continue where you left off, and rerun anything that was cut off."));
    }

    #[test]
    fn a_turn_end_withdraws_approvals_but_keeps_questions() {
        let events = [
            SessionEvent::TurnStarted,
            approval("a1", "Edit"),
            question("q1", "Why?"),
            SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None },
        ];
        let held = held_with(Some(SessionActivity::Question), 0, &events);
        assert_eq!(held.open_requests, vec!["a question: Why?"]);
    }

    #[test]
    fn background_tasks_alone_call_for_a_prompt() {
        let held = held_with(Some(SessionActivity::Waiting), 1, &[]);
        assert!(!held.mid_turn);
        assert!(continue_prompt(&held).unwrap().contains("- 1 background task,"));
    }

    #[test]
    fn hidden_characters_in_worker_text_are_dropped() {
        let sneaky = "Run\u{202E}evil\u{200B} tests\u{0007}\u{2028}now";
        let held = held_with(Some(SessionActivity::NeedsApproval), 0, &[approval("a", sneaky)]);
        assert_eq!(held.open_requests, vec!["an approval for Runevil tests now"]);
    }

    #[test]
    fn a_long_request_is_cut() {
        let long = "x".repeat(500);
        let held = held_with(Some(SessionActivity::NeedsApproval), 0, &[approval("a", &long)]);
        assert!(held.open_requests[0].chars().count() < 230);
        assert!(held.open_requests[0].ends_with('…'));
    }

    #[test]
    fn a_running_subagent_s_approval_outlives_the_turn_until_the_subagent_ends() {
        let started = crate::agent_sessions::events::SubagentChange::new("a1").into_event();
        let mut done = crate::agent_sessions::events::SubagentChange::new("a1");
        done.status = SubagentStatus::Completed;
        let SessionEvent::PermissionRequested { request_id, title, detail, reason, options, complete, .. } = approval("s1", "Run ls") else {
            unreachable!()
        };
        let from_subagent =
            SessionEvent::PermissionRequested { request_id, title, detail, reason, options, complete, subagent_id: Some("a1".into()) };
        let turn_end = SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None };
        let open = open_requests(&[started.clone(), from_subagent.clone(), approval("m1", "Main"), turn_end.clone()]);
        assert_eq!(open, vec!["an approval for Run ls"]);
        let open = open_requests(&[started, from_subagent, turn_end, done.into_event()]);
        assert!(open.is_empty(), "the subagent's end withdraws it");
    }
}
