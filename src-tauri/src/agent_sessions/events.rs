//! The one event vocabulary every agent protocol maps onto.
//!
//! The frontend sees only these. Each protocol module turns its CLI's own
//! messages into them, so the GUI does not know which agent it is showing.

use serde::{Deserialize, Serialize};

use super::mode::PermissionMode;
use super::usage::{ContextUsage, UsageLimit};

/// Something that happened in a session, sent to the frontend as the
/// `event` field of an `agent-session-event`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SessionEvent {
    /// The CLI is up and has a session of its own.
    #[serde(rename_all = "camelCase")]
    Started {
        agent_session_id: String,
        model: Option<String>,
    },
    /// The user sent a message, which the agent took.
    UserPrompt { text: String },
    /// The agent is working on a turn.
    TurnStarted,
    /// A piece of the agent's reply text.
    MessageChunk { text: String },
    /// A piece of the agent's visible reasoning.
    ThoughtChunk { text: String },
    /// The agent called a tool.
    #[serde(rename_all = "camelCase")]
    ToolCall {
        tool_call_id: String,
        name: String,
        /// A short human-readable summary, such as the file path.
        title: String,
    },
    /// A tool call finished.
    #[serde(rename_all = "camelCase")]
    ToolCallUpdate {
        tool_call_id: String,
        status: ToolStatus,
        output: String,
    },
    /// The agent needs the user's permission before it goes on.
    #[serde(rename_all = "camelCase")]
    PermissionRequested {
        request_id: String,
        title: String,
        /// What will actually happen, built from the tool input: the
        /// command, or the paths and content of a change. Never text the
        /// model wrote, so the user approves the real action.
        detail: String,
        /// The model's own explanation, if it gave one. Shown as
        /// secondary text: it can be wrong or misleading.
        reason: Option<String>,
        options: Vec<PermissionOption>,
        /// False when `detail` had to be cut short. The GUI then offers
        /// only the options that refuse, since the user cannot see the
        /// whole action.
        complete: bool,
    },
    /// A permission request was answered or withdrawn.
    #[serde(rename_all = "camelCase")]
    PermissionResolved { request_id: String },
    /// The session's permission mode changed. Sent once the CLI has taken
    /// the change, or when the CLI reports a mode change of its own.
    #[serde(rename_all = "camelCase")]
    ModeChanged {
        mode: PermissionMode,
        /// The change applies from the next message, not the turn that is
        /// running. Codex reads its mode only when a turn starts.
        next_turn: bool,
    },
    /// The CLI reported plan limits or context use. A `None` field did not
    /// change. Only true while the session runs: a saved one is history.
    #[serde(rename_all = "camelCase")]
    UsageUpdated {
        plan: Option<String>,
        limits: Option<Vec<UsageLimit>>,
        context: Option<ContextUsage>,
    },
    /// The turn is over.
    #[serde(rename_all = "camelCase")]
    TurnEnded { stop: TurnStop, message: Option<String> },
    /// The CLI is not signed in. `hint` says how to sign in.
    AuthRequired { hint: String },
    /// Something went wrong that the user should see. The session may go on.
    Error { message: String },
    /// The CLI process ended. The session cannot be used any more.
    Exited { code: Option<i32> },
}

/// The most a permission card carries of one action. Far more than any
/// real command or edit, so only a runaway input is cut.
pub const MAX_ACTION_CHARS: usize = 100_000;

/// Cap a permission detail at [`MAX_ACTION_CHARS`]. Returns the text and
/// whether it is whole.
pub fn capped_detail(mut text: String) -> (String, bool) {
    match text.char_indices().nth(MAX_ACTION_CHARS) {
        Some((cut, _)) => {
            text.truncate(cut);
            text.push_str("\n… (cut short)");
            (text, false)
        }
        None => (text, true),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    Completed,
    Failed,
    Declined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnStop {
    Completed,
    Cancelled,
    Failed,
}

/// One answer the user can give to a permission request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    /// Sent back unchanged in `agent_session_respond_permission`.
    pub id: String,
    pub label: String,
    pub allows: bool,
}

impl PermissionOption {
    pub fn new(id: &str, label: &str, allows: bool) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            allows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `src/lib/agentSessions.ts` mirrors this shape by hand.
    #[test]
    fn events_serialise_in_the_shape_the_frontend_reads() {
        let cases = [
            (
                SessionEvent::Started { agent_session_id: "a".into(), model: None },
                json!({ "type": "started", "agentSessionId": "a", "model": null }),
            ),
            (SessionEvent::TurnStarted, json!({ "type": "turnStarted" })),
            (
                SessionEvent::ToolCallUpdate { tool_call_id: "t".into(), status: ToolStatus::Declined, output: "".into() },
                json!({ "type": "toolCallUpdate", "toolCallId": "t", "status": "declined", "output": "" }),
            ),
            (
                SessionEvent::PermissionRequested {
                    request_id: "p".into(),
                    title: "T".into(),
                    detail: "D".into(),
                    reason: Some("R".into()),
                    options: vec![PermissionOption::new("allow", "Allow", true)],
                    complete: true,
                },
                json!({ "type": "permissionRequested", "requestId": "p", "title": "T", "detail": "D", "reason": "R",
                        "options": [{ "id": "allow", "label": "Allow", "allows": true }], "complete": true }),
            ),
            (
                SessionEvent::TurnEnded { stop: TurnStop::Cancelled, message: None },
                json!({ "type": "turnEnded", "stop": "cancelled", "message": null }),
            ),
            (
                SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: true },
                json!({ "type": "modeChanged", "mode": "allowAll", "nextTurn": true }),
            ),
            (
                SessionEvent::UsageUpdated {
                    plan: Some("Max".into()),
                    limits: Some(vec![UsageLimit {
                        label: "Weekly".into(),
                        percent: 84.0,
                        resets_at: Some(1),
                        severity: crate::agent_sessions::usage::UsageSeverity::Warning,
                    }]),
                    context: Some(ContextUsage { used_tokens: 10, max_tokens: 100 }),
                },
                json!({ "type": "usageUpdated", "plan": "Max",
                        "limits": [{ "label": "Weekly", "percent": 84.0, "resetsAt": 1, "severity": "warning" }],
                        "context": { "usedTokens": 10, "maxTokens": 100 } }),
            ),
            (SessionEvent::Exited { code: Some(0) }, json!({ "type": "exited", "code": 0 })),
        ];
        for (event, expected) in cases {
            assert_eq!(serde_json::to_value(&event).unwrap(), expected);
        }
    }

    #[test]
    fn capped_detail_marks_cut_text_as_incomplete() {
        assert_eq!(capped_detail("ls".into()), ("ls".to_string(), true));
        let (text, complete) = capped_detail("e".repeat(MAX_ACTION_CHARS + 1));
        assert!(!complete);
        assert!(text.ends_with("(cut short)"));
    }
}
