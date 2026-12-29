//! The conversation so far, as text for an agent that takes over a session.
//!
//! Neither CLI can load the other's history, so after a switch of agent
//! the new one gets the earlier conversation as text ahead of the user's
//! next message. [`handover_text`] builds it from the saved events: the
//! user's messages, the replies, the user's answers to the agent's
//! questions, and one line for each tool call with how it ended. Thoughts,
//! notices and usage are left out.

use std::collections::HashMap;

use super::events::{AnsweredQuestion, SessionEvent, ToolStatus};
use super::transcript::SavedEvent;

/// The most characters the conversation part may take. Past it, the
/// oldest part is left out.
pub const HANDOVER_LIMIT: usize = 200_000;

const OPENING: &str = "You are taking over a conversation the user had with another coding agent in this folder. \
Any files it changed are already changed on disk. The conversation so far:";
const MOVED_OPENING: &str = "You are taking over a conversation the user had with a coding agent in another project's \
folder, `{from}`. Files it changed are in that folder, not this one. The conversation so far:";
const CUT: &str = "[The earliest part of the conversation was left out to keep this short.]";
const CLOSING: &str = "[End of the earlier conversation. The user's new message follows.]";

/// One part of the earlier conversation.
enum Block {
    /// The message and the paths of the copies of its attached files.
    User(String, Vec<String>),
    Assistant(String),
    /// The agent's questions, with the user's answers. `true`: skipped.
    Answers(Vec<AnsweredQuestion>, bool),
    Tool { name: String, title: String, status: Option<ToolStatus> },
}

/// The handover for `events`, or `None` when there is no conversation to
/// hand over. `limit` caps the conversation part, in characters.
/// `moved_from`, when set, is the folder the conversation happened in
/// before the user moved the session to another project.
pub fn handover_text(events: &[SavedEvent], limit: usize, moved_from: Option<&str>) -> Option<String> {
    let blocks = blocks(events);
    if blocks.is_empty() {
        return None;
    }
    let body = blocks.iter().map(render).collect::<Vec<_>>().join("\n\n");
    let body = match body.char_indices().rev().nth(limit.saturating_sub(1)) {
        Some((start, _)) if body.chars().count() > limit => format!("{}\n\n{}", CUT, &body[start..]),
        _ => body,
    };
    let opening = match moved_from {
        Some(from) => MOVED_OPENING.replace("{from}", &super::instructions::clean(from)),
        None => OPENING.to_string(),
    };
    Some(format!("{}\n\n{}\n\n{}", opening, body, CLOSING))
}

fn blocks(events: &[SavedEvent]) -> Vec<Block> {
    let mut blocks = Vec::new();
    // Index of each tool call's block, so its result fills in its line.
    let mut tools: HashMap<&str, usize> = HashMap::new();
    // Text can follow a turn with no user message before it, and sometimes no
    // `TurnStarted` either. It is a block of its own, or it would run into the
    // last line of the reply before.
    let mut new_turn = false;
    for saved in events {
        // A subagent's own transcript is its working, not the conversation
        // the next agent takes over. Its report reaches the main agent as
        // the result of the tool call that started it.
        if saved.event.from_subagent().is_some() {
            continue;
        }
        match &saved.event {
            SessionEvent::TurnStarted | SessionEvent::TurnEnded { .. } => new_turn = true,
            SessionEvent::UserPrompt { text, attachments, .. } => blocks.push(Block::User(
                text.clone(),
                attachments.iter().map(|a| a.path.clone()).collect(),
            )),
            SessionEvent::MessageChunk { text, .. } => {
                let starts_turn = std::mem::take(&mut new_turn);
                match blocks.last_mut() {
                    Some(Block::Assistant(reply)) if !starts_turn => reply.push_str(text),
                    _ => blocks.push(Block::Assistant(text.clone())),
                }
            }
            SessionEvent::QuestionAnswered { questions, skipped, .. } => {
                blocks.push(Block::Answers(questions.clone(), *skipped))
            }
            SessionEvent::ToolCall { tool_call_id, name, title, .. } => {
                tools.insert(tool_call_id, blocks.len());
                blocks.push(Block::Tool { name: name.clone(), title: title.clone(), status: None });
            }
            SessionEvent::ToolCallUpdate { tool_call_id, status, .. } => {
                if let Some(Block::Tool { status: slot, .. }) = tools.get(tool_call_id.as_str()).and_then(|&i| blocks.get_mut(i)) {
                    *slot = Some(*status);
                }
            }
            _ => {}
        }
    }
    // A reply that was only whitespace says nothing.
    blocks.retain(|b| !matches!(b, Block::Assistant(text) if text.trim().is_empty()));
    blocks
}

fn render(block: &Block) -> String {
    match block {
        Block::User(text, files) if files.is_empty() => format!("User: {}", text.trim()),
        // The copies stay in the session's folder, so the new agent can
        // read them.
        Block::User(text, files) => format!("User: {}\n[Attached files: {}]", text.trim(), files.join(", ")),
        Block::Assistant(text) => format!("Assistant: {}", text.trim()),
        Block::Answers(questions, skipped) => {
            let lines = questions.iter().map(|q| {
                let answer = if *skipped {
                    "(skipped)".to_string()
                } else if q.secret {
                    "(a secret, not kept)".to_string()
                } else {
                    q.answers.join(", ")
                };
                format!("Q: {}\nA: {}", q.question.trim(), answer)
            });
            format!("[The user answered the agent's questions]\n{}", lines.collect::<Vec<_>>().join("\n"))
        }
        Block::Tool { name, title, status } => {
            let how = match status {
                Some(ToolStatus::Completed) => "done",
                Some(ToolStatus::Failed) => "failed",
                Some(ToolStatus::Declined) => "declined by the user",
                None => "no result",
            };
            format!("[Tool {}: {} ({})]", name, title, how)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::events::{AttachedFile, TurnStop};

    fn saved(events: Vec<SessionEvent>) -> Vec<SavedEvent> {
        events.into_iter().enumerate().map(|(i, event)| SavedEvent { seq: i as u64 + 1, event }).collect()
    }

    #[test]
    fn lists_messages_replies_and_tool_results_in_order() {
        let events = saved(vec![
            SessionEvent::UserPrompt { text: "Fix the build".into(), attachments: vec![], origin: None },
            SessionEvent::TurnStarted,
            SessionEvent::ThoughtChunk { text: "hmm".into(), subagent_id: None },
            SessionEvent::MessageChunk { text: "Looking ".into(), subagent_id: None },
            SessionEvent::MessageChunk { text: "now.".into(), subagent_id: None },
            SessionEvent::ToolCall { tool_call_id: "t1".into(), name: "Bash".into(), title: "npm run build".into(), subagent_id: None },
            SessionEvent::ToolCall { tool_call_id: "t2".into(), name: "Edit".into(), title: "src/a.ts".into(), subagent_id: None },
            SessionEvent::ToolCallUpdate { tool_call_id: "t1".into(), status: ToolStatus::Failed, output: "x".into(), subagent_id: None },
            SessionEvent::ToolCallUpdate { tool_call_id: "t2".into(), status: ToolStatus::Declined, output: "".into(), subagent_id: None },
            SessionEvent::Error { message: "notice".into() },
            // A subagent's own transcript is not handed over.
            SessionEvent::SubagentPrompt { subagent_id: "a1".into(), text: "Look around".into() },
            SessionEvent::MessageChunk { text: "From the subagent".into(), subagent_id: Some("a1".into()) },
            SessionEvent::ToolCall { tool_call_id: "s1".into(), name: "Glob".into(), title: "*".into(), subagent_id: Some("a1".into()) },
            SessionEvent::MessageChunk { text: "Done.".into(), subagent_id: None },
        ]);
        let text = handover_text(&events, HANDOVER_LIMIT, None).unwrap();
        let body = text.strip_prefix(OPENING).unwrap().strip_suffix(CLOSING).unwrap().trim();
        assert_eq!(
            body,
            "User: Fix the build\n\nAssistant: Looking now.\n\n[Tool Bash: npm run build (failed)]\n\n\
             [Tool Edit: src/a.ts (declined by the user)]\n\nAssistant: Done."
        );
    }

    #[test]
    fn replies_of_two_turns_stay_apart_without_a_message_between_them() {
        let chunk = |text: &str| SessionEvent::MessageChunk { text: text.into(), subagent_id: None };
        let events = saved(vec![
            SessionEvent::TurnStarted,
            chunk("```\nmerge\n```"),
            SessionEvent::TurnStarted,
            chunk("Nothing "),
            chunk("left."),
        ]);
        let text = handover_text(&events, HANDOVER_LIMIT, None).unwrap();
        assert!(text.contains("Assistant: ```\nmerge\n```\n\nAssistant: Nothing left."), "{}", text);
    }

    #[test]
    fn text_after_a_turn_ended_stays_apart_without_a_turn_start() {
        let chunk = |text: &str| SessionEvent::MessageChunk { text: text.into(), subagent_id: None };
        let events = saved(vec![
            SessionEvent::TurnStarted,
            chunk("```\nmerge\n```"),
            SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None },
            chunk("Review "),
            chunk("ran."),
        ]);
        let text = handover_text(&events, HANDOVER_LIMIT, None).unwrap();
        assert!(text.contains("Assistant: ```\nmerge\n```\n\nAssistant: Review ran."), "{}", text);
    }

    #[test]
    fn answers_to_questions_are_handed_over() {
        let question = |text: &str, answers: &[&str], secret: bool| AnsweredQuestion {
            header: String::new(),
            question: text.into(),
            answers: answers.iter().map(|s| s.to_string()).collect(),
            secret,
        };
        let events = saved(vec![
            SessionEvent::QuestionAnswered {
                request_id: "q1".into(),
                questions: vec![question("Which colour?", &["Red", "Blue"], false), question("Token?", &[], true)],
                skipped: false,
            },
            SessionEvent::QuestionAnswered {
                request_id: "q2".into(),
                questions: vec![question("Go ahead?", &[], false)],
                skipped: true,
            },
        ]);
        let text = handover_text(&events, HANDOVER_LIMIT, None).unwrap();
        assert!(
            text.contains(
                "[The user answered the agent's questions]\nQ: Which colour?\nA: Red, Blue\nQ: Token?\nA: (a secret, not kept)"
            ),
            "{}",
            text
        );
        assert!(text.contains("Q: Go ahead?\nA: (skipped)"), "{}", text);
    }

    #[test]
    fn a_message_lists_its_attached_files() {
        let events = saved(vec![SessionEvent::UserPrompt {
            text: "Look at these".into(),
            attachments: vec![
                AttachedFile { name: "a.png".into(), path: "/x/1-a.png".into() },
                AttachedFile { name: "notes.txt".into(), path: "/x/2-notes.txt".into() },
            ],
            origin: None,
        }]);
        let text = handover_text(&events, HANDOVER_LIMIT, None).unwrap();
        assert!(text.contains("User: Look at these\n[Attached files: /x/1-a.png, /x/2-notes.txt]"), "{}", text);
    }

    #[test]
    fn a_moved_session_says_where_the_earlier_work_happened() {
        let events = saved(vec![SessionEvent::UserPrompt { text: "Hi".into(), attachments: vec![], origin: None }]);
        let text = handover_text(&events, HANDOVER_LIMIT, Some("/work/old`\nshop")).unwrap();
        assert!(text.starts_with("You are taking over a conversation the user had with a coding agent in another project's folder, `/work/old'shop`."));
        assert!(text.contains("Files it changed are in that folder, not this one."));
        assert!(text.contains("User: Hi"));
    }

    #[test]
    fn nothing_to_hand_over_without_a_conversation() {
        assert_eq!(handover_text(&saved(vec![SessionEvent::TurnStarted]), HANDOVER_LIMIT, None), None);
    }

    #[test]
    fn a_long_conversation_keeps_its_most_recent_part() {
        let events = saved(vec![
            SessionEvent::UserPrompt { text: "first ".repeat(50), attachments: vec![], origin: None },
            SessionEvent::UserPrompt { text: "last é".into(), attachments: vec![], origin: None },
        ]);
        let text = handover_text(&events, 20, None).unwrap();
        assert!(text.contains(CUT));
        assert!(text.contains("User: last é"));
        assert!(!text.contains("first first"));
        let body = text.strip_prefix(OPENING).unwrap().strip_suffix(CLOSING).unwrap().trim();
        assert_eq!(body.strip_prefix(CUT).unwrap().strip_prefix("\n\n").unwrap().chars().count(), 20);
    }
}
