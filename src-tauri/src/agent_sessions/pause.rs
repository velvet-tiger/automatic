//! Pauses: the messages that pause a session and set it going again.
//!
//! A pause asks the agent to finish its current step and wait. The CLI
//! keeps running, unlike a hold ([`super::hold`]), which ends it. The pause
//! message carries [`PromptOrigin::Pause`], and the session record is
//! paused from that message until the agent takes any other one.

use super::events::PromptOrigin;

/// The message that asks the agent to pause.
pub const PAUSE_TEXT: &str = "Pause this session. Finish the step you are on, then stop. \
     Do not start anything new, including commands and subagents. \
     Reply with a short note of where you stopped and what is left, then wait. \
     If a background task or a subagent ends while you are paused, do not act on it. \
     Wait until you are asked to carry on.";

/// The message that sets a paused agent going again.
pub const CONTINUE_TEXT: &str = "The pause is over. Carry on from where you stopped. \
     Check the result of any background task or subagent that ended during the pause. \
     Do not repeat work that is already done.";

/// Why a paused session takes no message from an orchestrator, its engine,
/// the merge queue or a queue, and no switch of work type.
pub const PAUSED_TEXT: &str = "The user paused this session. It takes no messages until the user restarts it.";

/// What a session does with a message that arrives while it is paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhilePaused {
    /// Send it: the user's own message, or the restart message.
    Send,
    /// Send nothing and report success: the session is already paused.
    AlreadyPaused,
    /// Refuse it with [`PAUSED_TEXT`]: only the user ends a pause.
    Refuse,
}

/// What a paused session does with a message from `origin`.
pub fn while_paused(origin: Option<&PromptOrigin>) -> WhilePaused {
    match origin {
        Some(PromptOrigin::Pause) => WhilePaused::AlreadyPaused,
        Some(PromptOrigin::Orchestrator { .. } | PromptOrigin::Engine { .. } | PromptOrigin::MergeQueue | PromptOrigin::Queue | PromptOrigin::WorkType { .. }) => WhilePaused::Refuse,
        None | Some(PromptOrigin::Automatic | PromptOrigin::Session { .. }) => WhilePaused::Send,
    }
}

/// Whether a session is paused once the agent took a message from
/// `origin`: only the pause message pauses it, and any other ends the pause.
pub fn paused_after(origin: Option<&PromptOrigin>) -> bool {
    matches!(origin, Some(PromptOrigin::Pause))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pause_message_pauses() {
        assert!(paused_after(Some(&PromptOrigin::Pause)));
        assert!(!paused_after(None), "the user's own message");
        assert!(!paused_after(Some(&PromptOrigin::Automatic)), "the restart message");
        assert!(!paused_after(Some(&PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() })));
    }
}
