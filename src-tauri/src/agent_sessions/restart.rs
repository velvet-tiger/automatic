//! Turns that Automatic cut off when it quit or crashed.
//!
//! A session that was mid-turn when the app quit resumes at the next start
//! with its turn stopped. The transcript shows this, and the user can ask
//! the agent to carry on. Nothing here restarts a turn by itself: the user
//! chooses to, so a turn that brought the app down cannot loop.

use super::events::{AttachedFile, SessionEvent};
use super::transcript::SavedEvent;

/// The start of every restart message. A restart of a restart sends the
/// same message again rather than quoting it inside a new one.
const RESTART_LEAD: &str = "Automatic restarted while you were working on my last message, so that turn stopped.";

/// The user's message whose turn was still open when the transcript ends:
/// no `TurnEnded` or `Exited` follows it. Use it on the events saved
/// before a resume, to learn whether the app quit mid-turn. `None` when
/// the last turn ended, or the CLI ended by itself after it.
pub fn open_prompt(events: &[SavedEvent]) -> Option<(&str, &[AttachedFile])> {
    for saved in events.iter().rev() {
        match &saved.event {
            SessionEvent::TurnEnded { .. } | SessionEvent::Exited { .. } => return None,
            SessionEvent::UserPrompt { text, attachments } => return Some((text, attachments)),
            _ => {}
        }
    }
    None
}

/// The message to restart: the user's last message, when a resume after a
/// restart that found its turn open came after it, and nothing has ended
/// that turn or started another since. `None` when there is no turn to
/// restart, or the user already moved on.
pub fn restartable_prompt(events: &[SavedEvent]) -> Option<(&str, &[AttachedFile])> {
    let mut resumed_open = false;
    for saved in events.iter().rev() {
        match &saved.event {
            SessionEvent::TurnEnded { .. } | SessionEvent::Exited { .. } => return None,
            // A turn that started after the resume is a new one. The
            // stopped turn's own start comes before the resume.
            SessionEvent::TurnStarted if !resumed_open => return None,
            SessionEvent::ResumedAfterRestart { interrupted_turn: true } => resumed_open = true,
            SessionEvent::UserPrompt { text, attachments } => {
                return resumed_open.then_some((text.as_str(), attachments.as_slice()));
            }
            _ => {}
        }
    }
    None
}

/// What to send the agent to restart the turn for `text`. It quotes the
/// message, since the CLI may not have saved it before the app quit, and
/// names the attached files by path rather than sending them again.
pub fn restart_text(text: &str, attachments: &[AttachedFile]) -> String {
    if text.starts_with(RESTART_LEAD) {
        return text.to_string();
    }
    let mut message = format!(
        "{} Check what you had already done, then carry on from where you stopped. \
         Do not repeat work that is already done.",
        RESTART_LEAD
    );
    // A message of files alone has no text to quote.
    if !text.trim().is_empty() {
        message.push_str(&format!(" My last message was:\n\n{}", text));
    }
    if !attachments.is_empty() {
        message.push_str("\n\nThe files attached to it are at these paths:");
        for file in attachments {
            message.push_str(&format!("\n- {}", file.path));
        }
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::events::TurnStop;

    fn saved(events: Vec<SessionEvent>) -> Vec<SavedEvent> {
        events
            .into_iter()
            .enumerate()
            .map(|(i, event)| SavedEvent { seq: i as u64 + 1, event })
            .collect()
    }

    fn prompt(text: &str) -> SessionEvent {
        SessionEvent::UserPrompt { text: text.into(), attachments: vec![] }
    }

    fn ended() -> SessionEvent {
        SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }
    }

    fn restarted(interrupted_turn: bool) -> SessionEvent {
        SessionEvent::ResumedAfterRestart { interrupted_turn }
    }

    #[test]
    fn a_turn_with_no_end_is_open() {
        let events = saved(vec![prompt("one"), ended(), prompt("two"), SessionEvent::TurnStarted]);
        assert_eq!(open_prompt(&events).map(|(t, _)| t), Some("two"));
    }

    #[test]
    fn an_ended_turn_is_not_open() {
        let events = saved(vec![prompt("one"), SessionEvent::TurnStarted, ended()]);
        assert_eq!(open_prompt(&events), None);
    }

    #[test]
    fn a_cli_that_exited_mid_turn_leaves_no_open_turn() {
        let events = saved(vec![prompt("one"), SessionEvent::Exited { code: Some(1), requested: false }]);
        assert_eq!(open_prompt(&events), None);
    }

    #[test]
    fn a_session_with_no_messages_has_no_open_turn() {
        assert_eq!(open_prompt(&saved(vec![restarted(false)])), None);
    }

    #[test]
    fn a_turn_cut_off_by_a_restart_can_restart() {
        let events = saved(vec![prompt("two"), SessionEvent::TurnStarted, restarted(true)]);
        assert_eq!(restartable_prompt(&events).map(|(t, _)| t), Some("two"));
    }

    #[test]
    fn a_resume_that_found_no_open_turn_offers_no_restart() {
        let events = saved(vec![prompt("one"), ended(), restarted(false)]);
        assert_eq!(restartable_prompt(&events), None);
    }

    #[test]
    fn a_turn_started_after_the_resume_cannot_restart() {
        let events = saved(vec![prompt("two"), restarted(true), SessionEvent::TurnStarted]);
        assert_eq!(restartable_prompt(&events), None);
    }

    #[test]
    fn a_new_message_after_the_resume_cannot_restart() {
        let events = saved(vec![prompt("two"), restarted(true), prompt("three")]);
        assert_eq!(restartable_prompt(&events), None);
    }

    #[test]
    fn a_second_restart_keeps_the_turn_restartable() {
        let events = saved(vec![prompt("two"), restarted(true), restarted(true)]);
        assert_eq!(restartable_prompt(&events).map(|(t, _)| t), Some("two"));
    }

    #[test]
    fn the_restart_text_quotes_the_message_and_its_files() {
        let files = vec![AttachedFile { name: "a.png".into(), path: "/tmp/s/a.png".into() }];
        let text = restart_text("fix the bug", &files);
        assert!(text.starts_with(RESTART_LEAD));
        assert!(text.contains("My last message was:\n\nfix the bug"));
        assert!(text.ends_with("\n- /tmp/s/a.png"));
    }

    #[test]
    fn the_restart_text_for_files_alone_quotes_no_message() {
        let files = vec![AttachedFile { name: "a.png".into(), path: "/tmp/s/a.png".into() }];
        let text = restart_text("", &files);
        assert!(!text.contains("My last message was"));
        assert!(text.ends_with("already done.\n\nThe files attached to it are at these paths:\n- /tmp/s/a.png"));
    }

    #[test]
    fn a_restart_of_a_restart_sends_the_same_text() {
        let first = restart_text("fix the bug", &[]);
        assert_eq!(restart_text(&first, &[]), first);
    }
}
