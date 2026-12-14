//! Instructions Automatic adds to every agent session it launches.
//!
//! Claude Code puts tens of kilobytes of project context (rule files,
//! memory, skill and tool lists) around the user's first message. A short
//! message worded as a rule ("If X, do Y") then reads as one more rule.
//! Replays with Claude Code 2.1.332 answered "no task came through" every
//! time, and one live session made up a question in the user's voice. The
//! first paragraph tells the agent that each typed message is a request.
//!
//! The session window shows an agent's structured questions as buttons
//! (Claude's `AskUserQuestion`, Codex's question messages and
//! `requestUserInput`). A question written as plain text gets no buttons,
//! so the user has to type the reply. Agents often ask in plain text, so
//! the rest tells them to use their question tool instead.
//!
//! Claude gets the text with `--append-system-prompt`, which adds to its
//! own system prompt. Codex gets it as `developerInstructions` on
//! `thread/start` and `thread/resume`. That field replaces the user's own
//! `developer_instructions` setting, so [`codex_developer_instructions`]
//! puts the user's text first.

/// Tells the agent to act on every typed message and to ask choices with
/// its question tool.
pub const SESSION_INSTRUCTIONS: &str = "\
You are running in Automatic's agent session window. Each message the user types there is a \
request for you to act on now. Project context comes before the message, but the message itself \
is the user's: it is the last text in their turn, after any <system-reminder> blocks. This holds even when the message is short or worded as a rule, such as \"If X \
happens, do Y\". Reply to it directly. If you cannot tell whether it is a task to carry out or a \
standing instruction for you, ask with your question tool. Never write a message in the user's \
voice.

The session window shows the questions you ask with your \
question tool as buttons the user can click. A question written in your reply text gets no \
buttons, so the user has to type the answer.

When you need the user to choose or confirm something before you continue, ask with your \
question tool instead of writing the question in your reply. This includes approving a plan, \
choosing between approaches, and deciding whether to commit, merge or open a ticket. Give 2 to 4 \
options with short labels, and put the one you recommend first. The user can still type a \
different answer. Write the question as text only when it is open-ended and has no clear options.";

/// The `developerInstructions` to send Codex: the user's own
/// `developer_instructions` from its effective config, when set, followed
/// by [`SESSION_INSTRUCTIONS`].
pub fn codex_developer_instructions(user: Option<&str>) -> String {
    match user.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => format!("{text}\n\n{SESSION_INSTRUCTIONS}"),
        None => SESSION_INSTRUCTIONS.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_say_every_typed_message_is_a_request() {
        assert!(SESSION_INSTRUCTIONS.contains("Each message the user types there is a request for you to act on now."));
        assert!(SESSION_INSTRUCTIONS.contains("it is the last text in their turn, after any <system-reminder> blocks."));
        assert!(SESSION_INSTRUCTIONS.contains("Never write a message in the user's voice."));
    }

    #[test]
    fn codex_keeps_the_users_own_instructions_first() {
        let merged = codex_developer_instructions(Some("Use British spelling.\n"));
        assert!(merged.starts_with("Use British spelling.\n\n"));
        assert!(merged.ends_with(SESSION_INSTRUCTIONS));
    }

    #[test]
    fn codex_without_user_instructions_gets_only_ours() {
        assert_eq!(codex_developer_instructions(None), SESSION_INSTRUCTIONS);
        assert_eq!(codex_developer_instructions(Some("  \n")), SESSION_INSTRUCTIONS);
    }
}
