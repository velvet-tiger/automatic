//! Instructions Automatic adds to every agent session it launches.
//!
//! The session window shows an agent's structured questions as buttons
//! (Claude's `AskUserQuestion`, Codex's question messages and
//! `requestUserInput`). A question written as plain text gets no buttons,
//! so the user has to type the reply. Agents often ask in plain text, so
//! these instructions tell them to use their question tool instead.
//!
//! Claude gets the text with `--append-system-prompt`, which adds to its
//! own system prompt. Codex gets it as `developerInstructions` on
//! `thread/start` and `thread/resume`. That field replaces the user's own
//! `developer_instructions` setting, so [`codex_developer_instructions`]
//! puts the user's text first.

/// Tells the agent to ask choices with its question tool.
pub const QUESTION_INSTRUCTIONS: &str = "\
You are running in Automatic's agent session window. It shows the questions you ask with your \
question tool as buttons the user can click. A question written in your reply text gets no \
buttons, so the user has to type the answer.

When you need the user to choose or confirm something before you continue, ask with your \
question tool instead of writing the question in your reply. This includes approving a plan, \
choosing between approaches, and deciding whether to commit, merge or open a ticket. Give 2 to 4 \
options with short labels, and put the one you recommend first. The user can still type a \
different answer. Write the question as text only when it is open-ended and has no clear options.";

/// The `developerInstructions` to send Codex: the user's own
/// `developer_instructions` from its effective config, when set, followed
/// by [`QUESTION_INSTRUCTIONS`].
pub fn codex_developer_instructions(user: Option<&str>) -> String {
    match user.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => format!("{text}\n\n{QUESTION_INSTRUCTIONS}"),
        None => QUESTION_INSTRUCTIONS.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_keeps_the_users_own_instructions_first() {
        let merged = codex_developer_instructions(Some("Use British spelling.\n"));
        assert!(merged.starts_with("Use British spelling.\n\n"));
        assert!(merged.ends_with(QUESTION_INSTRUCTIONS));
    }

    #[test]
    fn codex_without_user_instructions_gets_only_ours() {
        assert_eq!(codex_developer_instructions(None), QUESTION_INSTRUCTIONS);
        assert_eq!(codex_developer_instructions(Some("  \n")), QUESTION_INSTRUCTIONS);
    }
}
