//! Turns that Automatic cut off when it quit or crashed.
//!
//! A session that was mid-turn when the app quit resumes at the next start
//! with its turn stopped. The transcript shows this, and the user can ask
//! the agent to carry on. Nothing here restarts a turn by itself: the user
//! chooses to, so a turn that brought the app down cannot loop.

use super::events::{AttachedFile, PromptOrigin, SessionEvent, TurnStop};
use super::pause::paused_after;
use super::transcript::SavedEvent;

/// The start of every restart message. A restart of a restart sends the
/// same message again rather than quoting it inside a new one.
const RESTART_LEAD: &str = "Automatic restarted while you were working on my last message, so that turn stopped.";

/// What the saved events say about the session's last turn.
struct TurnState<'a> {
    /// The user's last message.
    prompt: Option<(&'a str, &'a [AttachedFile])>,
    /// Who sent that message, when it was not the user.
    origin: Option<&'a PromptOrigin>,
    /// That message's turn is still running, or a retry of it is.
    open: bool,
    /// A resume found the turn open and cut it off. Nothing has moved on since.
    resumed_open: bool,
}

impl TurnState<'_> {
    /// The message whose turn runs is a switch of the work type.
    fn serves_a_switch(&self) -> bool {
        self.prompt.is_some() && matches!(self.origin, Some(PromptOrigin::WorkType { .. }))
    }
}

/// Reads the events in order. A failed turn closes its turn, and the
/// `TurnStarted` of its retry opens it again. A backward scan would stop
/// at the failed turn and miss the retry.
fn read_turns(events: &[SavedEvent]) -> TurnState<'_> {
    let mut state = TurnState { prompt: None, origin: None, open: false, resumed_open: false };
    for saved in events {
        match &saved.event {
            // A work type switched during a turn asks for no work, so the
            // message to restart is still the one that turn serves. When that
            // one is a switch itself, the later switch replaces it.
            SessionEvent::UserPrompt { origin: Some(PromptOrigin::WorkType { .. }), .. }
                if state.open && !state.resumed_open && !state.serves_a_switch() => {}
            SessionEvent::UserPrompt { text, attachments, origin } => {
                state.prompt = Some((text.as_str(), attachments.as_slice()));
                state.origin = origin.as_ref();
                state.open = true;
                state.resumed_open = false;
            }
            // A turn that starts after a resume is a new one, so it cannot be restarted.
            SessionEvent::TurnStarted => {
                state.open = true;
                state.resumed_open = false;
            }
            SessionEvent::TurnEnded { stop: TurnStop::Failed, .. } => {
                state.open = false;
                state.resumed_open = false;
            }
            SessionEvent::TurnEnded { .. } | SessionEvent::Exited { .. } => {
                state.prompt = None;
                state.open = false;
                state.resumed_open = false;
            }
            SessionEvent::ResumedAfterRestart { interrupted_turn: true } => {
                state.resumed_open = state.open;
            }
            _ => {}
        }
    }
    state
}

/// The user's message whose turn was still open when the transcript ends.
/// Use it on the events saved before a resume, to learn whether the app
/// quit mid-turn. A failed turn with a retry still to run counts as open
/// only once the retry has started. `None` when the last turn ended for
/// good, when the CLI ended by itself after it, or when a retry was
/// waiting at the quit.
pub fn open_prompt(events: &[SavedEvent]) -> Option<(&str, &[AttachedFile])> {
    let state = read_turns(events);
    if state.open {
        state.prompt
    } else {
        None
    }
}

/// The message to restart: the user's last message, when a resume after a
/// restart that found its turn open came after it, and nothing has ended
/// that turn or started another since. For a retry, that message is the
/// request the retries were serving. `None` when there is no turn to
/// restart, or the user already moved on. `None` too when that message was
/// a pause: sending it again would pause the session again.
pub fn restartable_prompt(events: &[SavedEvent]) -> Option<(&str, &[AttachedFile])> {
    let state = read_turns(events);
    if state.resumed_open && !paused_after(state.origin) {
        state.prompt
    } else {
        None
    }
}

/// Who sent the message [`restartable_prompt`] returns, when it was not
/// the user, so its restart is shown as theirs too. `None` for the user's
/// own message, or when there is no turn to restart. The restart of a work
/// type switch is Automatic's message: it is no new switch, so it must not
/// set the type again or close a request the agent made since. So is the
/// restart of a queue's message: it gives no turn.
pub fn restartable_origin(events: &[SavedEvent]) -> Option<PromptOrigin> {
    let state = read_turns(events);
    if state.resumed_open && state.prompt.is_some() {
        match state.origin {
            Some(PromptOrigin::WorkType { .. } | PromptOrigin::Queue) => Some(PromptOrigin::Automatic),
            origin => origin.cloned(),
        }
    } else {
        None
    }
}

/// What the restart of a queue's message has to add, because the session's
/// slot went when Automatic quit. `None` for any other message.
pub fn lost_slot_note(events: &[SavedEvent]) -> Option<&'static str> {
    matches!(read_turns(events).origin, Some(PromptOrigin::Queue))
        .then_some("Any turn you had in a queue ended with the restart. Ask for a new one with request_turn before you run anything that needs one.")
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

    fn saved(events: Vec<SessionEvent>) -> Vec<SavedEvent> {
        events
            .into_iter()
            .enumerate()
            .map(|(i, event)| SavedEvent { seq: i as u64 + 1, event })
            .collect()
    }

    fn prompt(text: &str) -> SessionEvent {
        SessionEvent::UserPrompt { text: text.into(), attachments: vec![], origin: None }
    }

    #[test]
    fn a_work_type_switched_during_a_turn_leaves_the_users_message_to_restart() {
        let switch = SessionEvent::UserPrompt { text: "Switch".into(), attachments: vec![], origin: Some(PromptOrigin::WorkType { chosen: None }) };
        let events = saved(vec![prompt("Fix it"), SessionEvent::TurnStarted, switch, SessionEvent::ResumedAfterRestart { interrupted_turn: true }]);
        assert_eq!(restartable_prompt(&events).map(|(text, _)| text), Some("Fix it"));
        assert_eq!(restartable_origin(&events), None);
    }

    #[test]
    fn a_restarted_switch_is_the_latest_one_and_does_not_switch_again() {
        let switch = |text: &str| SessionEvent::UserPrompt {
            text: text.into(),
            attachments: vec![],
            origin: Some(PromptOrigin::WorkType { chosen: None }),
        };
        let events = saved(vec![switch("To B"), SessionEvent::TurnStarted, switch("To C"), restarted(true)]);
        assert_eq!(restartable_prompt(&events).map(|(text, _)| text), Some("To C"));
        assert_eq!(restartable_origin(&events), Some(PromptOrigin::Automatic));
    }

    fn ended() -> SessionEvent {
        SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }
    }

    fn restarted(interrupted_turn: bool) -> SessionEvent {
        SessionEvent::ResumedAfterRestart { interrupted_turn }
    }

    #[test]
    fn a_pause_is_never_the_message_to_restart() {
        let pause = SessionEvent::UserPrompt { text: "Pause".into(), attachments: vec![], origin: Some(PromptOrigin::Pause) };
        let events = saved(vec![prompt("one"), SessionEvent::TurnStarted, pause, restarted(true)]);
        assert_eq!(restartable_prompt(&events), None);
    }

    #[test]
    fn a_restarted_queue_message_gives_no_turn() {
        let turn = SessionEvent::UserPrompt { text: "Your turn".into(), attachments: vec![], origin: Some(PromptOrigin::Queue) };
        let events = saved(vec![turn, SessionEvent::TurnStarted, restarted(true)]);
        assert_eq!(restartable_origin(&events), Some(PromptOrigin::Automatic));
        assert!(lost_slot_note(&events).unwrap().contains("request_turn"));
        assert_eq!(lost_slot_note(&saved(vec![prompt("one"), restarted(true)])), None);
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
    fn a_restart_keeps_the_origin_of_the_message_it_restarts() {
        let origin = PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() };
        let brief = SessionEvent::UserPrompt { text: "Fix it".into(), attachments: vec![], origin: Some(origin.clone()) };
        assert_eq!(restartable_origin(&saved(vec![brief, restarted(true)])), Some(origin));
        assert_eq!(restartable_origin(&saved(vec![prompt("two"), restarted(true)])), None);
        assert_eq!(restartable_origin(&saved(vec![prompt("two"), ended(), restarted(false)])), None);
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

    fn failed() -> SessionEvent {
        SessionEvent::TurnEnded { stop: TurnStop::Failed, message: Some("API Error: 503".into()) }
    }

    fn retry_scheduled() -> SessionEvent {
        SessionEvent::RetryScheduled { attempt: 1, max_retries: 6, delay_ms: 10_000 }
    }

    #[test]
    fn a_retry_running_at_the_quit_is_open_with_the_users_message() {
        let events = saved(vec![
            prompt("two"),
            SessionEvent::TurnStarted,
            failed(),
            retry_scheduled(),
            SessionEvent::TurnStarted,
        ]);
        assert_eq!(open_prompt(&events).map(|(t, _)| t), Some("two"));
    }

    #[test]
    fn a_retry_cut_off_by_a_restart_can_restart_with_the_users_message() {
        let events = saved(vec![
            prompt("two"),
            SessionEvent::TurnStarted,
            failed(),
            retry_scheduled(),
            SessionEvent::TurnStarted,
            restarted(true),
        ]);
        assert_eq!(restartable_prompt(&events).map(|(t, _)| t), Some("two"));
    }

    #[test]
    fn a_failed_turn_waiting_for_its_retry_at_the_quit_is_not_open() {
        let events = saved(vec![prompt("two"), SessionEvent::TurnStarted, failed(), retry_scheduled()]);
        assert_eq!(open_prompt(&events), None);
    }

    #[test]
    fn a_failed_turn_with_no_retry_is_not_open() {
        let events = saved(vec![prompt("two"), SessionEvent::TurnStarted, failed()]);
        assert_eq!(open_prompt(&events), None);
    }

    #[test]
    fn a_restart_of_a_restart_sends_the_same_text() {
        let first = restart_text("fix the bug", &[]);
        assert_eq!(restart_text(&first, &[]), first);
    }
}
