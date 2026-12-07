//! The one event vocabulary every agent protocol maps onto.
//!
//! The frontend sees only these. Each protocol module turns its CLI's own
//! messages into them, so the GUI does not know which agent it is showing.

use serde::Serialize;

/// Something that happened in a session, sent to the frontend as the
/// `event` field of an `agent-session-event`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SessionEvent {
    /// The CLI is up and has a session of its own.
    #[serde(rename_all = "camelCase")]
    Started {
        agent_session_id: String,
        model: Option<String>,
    },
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
    },
    /// A permission request was answered or withdrawn.
    #[serde(rename_all = "camelCase")]
    PermissionResolved { request_id: String },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    Completed,
    Failed,
    Declined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnStop {
    Completed,
    Cancelled,
    Failed,
}

/// One answer the user can give to a permission request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
                },
                json!({ "type": "permissionRequested", "requestId": "p", "title": "T", "detail": "D", "reason": "R",
                        "options": [{ "id": "allow", "label": "Allow", "allows": true }] }),
            ),
            (
                SessionEvent::TurnEnded { stop: TurnStop::Cancelled, message: None },
                json!({ "type": "turnEnded", "stop": "cancelled", "message": null }),
            ),
            (SessionEvent::Exited { code: Some(0) }, json!({ "type": "exited", "code": 0 })),
        ];
        for (event, expected) in cases {
            assert_eq!(serde_json::to_value(&event).unwrap(), expected);
        }
    }
}
