//! The parts of the Agent Client Protocol (ACP) that any ACP agent shares.
//!
//! ACP v1 is JSON-RPC 2.0, one message per line over stdio. The client
//! sends `initialize`, then `session/new` or `session/load`, then one
//! `session/prompt` per message, whose reply ends the turn. The agent
//! streams `session/update` notifications and asks for permission with the
//! `session/request_permission` request. See
//! <https://agentclientprotocol.com>.
//!
//! This module builds the client's messages and reads the agent's, with no
//! I/O and no state beyond [`ToolCalls`]. [`super::cursor`] uses it, with
//! Cursor's own quirks on top. Nothing here is Cursor-specific, so a later
//! ACP agent can share it.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::attachments::{self, Attachment};
use super::events::{PermissionOption, SessionEvent, ToolStatus, TurnStop};

/// The ACP version this code speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// JSON-RPC "method not found".
pub const METHOD_NOT_FOUND: i64 = -32601;

/// ACP's "authentication required" error code.
pub const AUTH_REQUIRED: i64 = -32000;

/// A JSON-RPC request.
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// A JSON-RPC notification, which gets no reply.
pub fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// The reply to the agent's request `id`, exactly as the agent sent it.
pub fn reply(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// An error reply to a request the client does not handle, such as
/// `fs/read_text_file`: the client offers none of those capabilities.
pub fn method_not_found(id: &Value, method: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id,
            "error": { "code": METHOD_NOT_FOUND, "message": format!("Automatic does not support '{}'", method) } })
}

/// `initialize`'s parameters. The client offers no file system and no
/// terminal, so the agent uses its own tools for both.
pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
        "clientInfo": { "name": "automatic", "title": "Automatic", "version": env!("CARGO_PKG_VERSION") },
    })
}

/// Cursor's method that lists every model with its settings. It needs no
/// session. The name has no leading underscore: `_cursor/...` is "method
/// not found" (checked with 2026.10.22).
pub const CURSOR_LIST_MODELS: &str = "cursor/list_available_models";

/// [`initialize_params`] for Cursor, which also asks for its
/// "parameterized" model picker. With it, Cursor's model setting takes the
/// bare model name and each model parameter, the effort included, is a
/// setting of its own. Without it, Cursor offers one fixed variant per
/// model and refuses any other effort. Other ACP agents get the plain
/// parameters.
pub fn cursor_initialize_params() -> Value {
    let mut params = initialize_params();
    params["clientCapabilities"]["_meta"] = json!({ "parameterizedModelPicker": true });
    params
}

/// The `prompt` of a `session/prompt`. `instructions`, when given, goes as
/// a text block of its own ahead of the user's text: ACP has no system
/// prompt. The user's text lists every attached file's copy, and each
/// image is also sent as an `image` block.
pub fn prompt_blocks(instructions: Option<&str>, text: &str, attached: &[Attachment]) -> Value {
    let mut blocks = Vec::new();
    if let Some(instructions) = instructions.filter(|i| !i.trim().is_empty()) {
        blocks.push(json!({ "type": "text", "text": instructions }));
    }
    blocks.push(json!({ "type": "text", "text": attachments::text_with_paths(text, attached) }));
    blocks.extend(
        attached
            .iter()
            .filter_map(|a| a.image.as_ref())
            .map(|image| json!({ "type": "image", "mimeType": image.media_type, "data": image.data })),
    );
    Value::Array(blocks)
}

/// The result that answers a permission request with `option_id`.
pub fn permission_selected(option_id: &str) -> Value {
    json!({ "outcome": { "outcome": "selected", "optionId": option_id } })
}

/// The result that answers a permission request the turn's cancel closed.
pub fn permission_cancelled() -> Value {
    json!({ "outcome": { "outcome": "cancelled" } })
}

/// How a `session/prompt` reply ends the turn. ACP's stop reasons are
/// `end_turn`, `max_tokens`, `max_turn_requests`, `refusal` and
/// `cancelled`.
pub fn turn_end(stop_reason: Option<&str>) -> (TurnStop, Option<String>) {
    match stop_reason {
        Some("end_turn") => (TurnStop::Completed, None),
        Some("cancelled") => (TurnStop::Cancelled, None),
        Some("max_tokens") => (TurnStop::Failed, Some("The reply reached the model's token limit.".into())),
        Some("max_turn_requests") => (TurnStop::Failed, Some("The turn reached the agent's limit of model requests.".into())),
        Some("refusal") => (TurnStop::Failed, Some("The agent refused to go on.".into())),
        Some(other) => (TurnStop::Failed, Some(format!("The turn ended for a reason Automatic does not know: {}", other))),
        None => (TurnStop::Failed, Some("The agent ended the turn without saying why.".into())),
    }
}

/// One answer the agent offers for a permission request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedOption {
    pub id: String,
    /// Whether choosing it lets the action run.
    pub allows: bool,
    pub label: String,
}

/// The options of a `session/request_permission`. Options of a kind this
/// code does not know are left out, so the user never picks an answer
/// whose effect is unknown.
pub fn permission_options(params: &Value) -> Vec<OfferedOption> {
    params
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|option| {
            let id = str_at(option, "optionId")?;
            let (allows, label) = match str_at(option, "kind")? {
                "allow_once" => (true, "Allow"),
                "allow_always" => (true, "Allow always"),
                "reject_once" => (false, "Deny"),
                "reject_always" => (false, "Always deny"),
                _ => return None,
            };
            Some(OfferedOption { id: id.to_string(), allows, label: label.to_string() })
        })
        .collect()
}

impl OfferedOption {
    pub fn to_event_option(&self) -> PermissionOption {
        PermissionOption::new(&self.id, &self.label, self.allows)
    }
}

/// The text of a `content` block (`{type: "text", text}`), or `None` for
/// another type.
pub fn block_text(content: &Value) -> Option<&str> {
    (str_at(content, "type") == Some("text")).then(|| str_at(content, "text")).flatten()
}

/// What one tool call is known to do so far.
#[derive(Debug, Clone, Default)]
struct ToolCall {
    kind: String,
    /// The agent's title, with surrounding backticks removed.
    title: String,
    raw_input: Value,
    path: Option<String>,
    /// A `ToolCall` event went out.
    shown: bool,
    /// The client's own answer to a permission request for it: `true`
    /// allowed, `false` denied.
    answer: Option<bool>,
    /// A final `ToolCallUpdate` went out.
    closed: bool,
}

impl ToolCall {
    /// Whether the agent has said more than a generic placeholder. Some
    /// agents (Cursor) send the first `tool_call` with an empty
    /// `rawInput` and a title such as "Terminal", and the real one in the
    /// first `tool_call_update`.
    fn is_specific(&self) -> bool {
        self.raw_input.as_object().is_some_and(|o| !o.is_empty()) || self.path.is_some()
    }

    /// The event name and short title: the command, the path, or the MCP
    /// server.
    fn name_and_title(&self) -> (String, String) {
        let input = |key: &str| str_at(&self.raw_input, key).map(str::to_string);
        match self.kind.as_str() {
            "execute" => ("Shell".into(), input("command").unwrap_or_else(|| self.title.clone())),
            "edit" => ("Edit file".into(), self.path.clone().or_else(|| input("path")).unwrap_or_else(|| self.title.clone())),
            "read" => ("Read".into(), self.path.clone().unwrap_or_else(|| self.title.clone())),
            "delete" => ("Delete".into(), self.path.clone().unwrap_or_else(|| self.title.clone())),
            "move" => ("Move".into(), self.title.clone()),
            "search" => ("Search".into(), self.title.clone()),
            "fetch" => ("Fetch".into(), self.title.clone()),
            "think" => ("Think".into(), self.title.clone()),
            _ => match (input("providerIdentifier"), input("toolName")) {
                (Some(server), Some(tool)) => (tool, server),
                _ => ("Tool".into(), self.title.clone()),
            },
        }
    }

    /// The concrete action, for a permission request: the command, the
    /// path, or the MCP tool and its arguments. `None` when the agent has
    /// not said.
    fn action(&self) -> Option<String> {
        let input = |key: &str| str_at(&self.raw_input, key).map(str::to_string);
        match self.kind.as_str() {
            "execute" => input("command"),
            "edit" | "read" | "delete" => self.path.clone().or_else(|| input("path")),
            _ => match (input("providerIdentifier"), input("toolName")) {
                (Some(server), Some(tool)) => {
                    let args = self.raw_input.get("args").map(|a| serde_json::to_string_pretty(a).unwrap_or_default());
                    Some(match args {
                        Some(args) => format!("{} from the MCP server {}, with:\n{}", tool, server, args),
                        None => format!("{} from the MCP server {}", tool, server),
                    })
                }
                _ => None,
            },
        }
    }

    /// Take what `update` (a `tool_call` or `tool_call_update`) says. A
    /// field it leaves out keeps its value.
    fn absorb(&mut self, update: &Value) {
        if let Some(kind) = str_at(update, "kind") {
            self.kind = kind.to_string();
        }
        if let Some(title) = str_at(update, "title") {
            self.title = title.trim().trim_matches('`').to_string();
        }
        if let Some(input) = update.get("rawInput").filter(|v| v.as_object().is_some_and(|o| !o.is_empty())) {
            self.raw_input = input.clone();
        }
        let location = update
            .get("locations")
            .and_then(Value::as_array)
            .and_then(|l| l.first())
            .and_then(|l| str_at(l, "path"));
        if let Some(path) = location {
            self.path = Some(path.to_string());
        }
    }
}

/// The tool calls of a session, by `toolCallId`. Turns ACP's tool call
/// updates into [`SessionEvent::ToolCall`] and
/// [`SessionEvent::ToolCallUpdate`], and closes the calls an agent leaves
/// open.
#[derive(Debug, Default)]
pub struct ToolCalls {
    calls: HashMap<String, ToolCall>,
}

impl ToolCalls {
    /// A `tool_call` update. Shown at once when it says what it does, else
    /// when the first `tool_call_update` does.
    pub fn on_tool_call(&mut self, update: &Value) -> Vec<SessionEvent> {
        let Some(id) = str_at(update, "toolCallId") else { return Vec::new() };
        let call = self.calls.entry(id.to_string()).or_default();
        call.absorb(update);
        let mut events = Vec::new();
        if call.is_specific() {
            events.extend(self.show(id));
        }
        events.extend(self.finish_if_done(id, update));
        events
    }

    /// A `tool_call_update`. Shows the call first if it is not shown, and
    /// closes it when its status is final.
    pub fn on_tool_call_update(&mut self, update: &Value) -> Vec<SessionEvent> {
        let Some(id) = str_at(update, "toolCallId") else { return Vec::new() };
        self.calls.entry(id.to_string()).or_default().absorb(update);
        let mut events = self.show(id);
        events.extend(self.finish_if_done(id, update));
        events
    }

    /// The `ToolCall` event for `id`, unless it went out already.
    pub fn show(&mut self, id: &str) -> Vec<SessionEvent> {
        let Some(call) = self.calls.get_mut(id) else { return Vec::new() };
        if call.shown {
            return Vec::new();
        }
        call.shown = true;
        let (name, title) = call.name_and_title();
        vec![SessionEvent::ToolCall { tool_call_id: id.to_string(), name, title, subagent_id: None }]
    }

    /// Take what a permission request's `toolCall` says about the call.
    pub fn absorb_request(&mut self, tool_call: &Value) {
        if let Some(id) = str_at(tool_call, "toolCallId") {
            self.calls.entry(id.to_string()).or_default().absorb(tool_call);
        }
    }

    /// What call `id` does, for a permission request.
    pub fn action(&self, id: &str) -> Option<String> {
        self.calls.get(id).and_then(ToolCall::action)
    }

    /// Show partial details from earlier updates and the request. These
    /// hints cannot establish a concrete action for automatic approval.
    pub fn permission_context(&self, request: &Value) -> String {
        let mut standalone = ToolCall::default();
        let call = str_at(request, "toolCallId").and_then(|id| self.calls.get(id)).unwrap_or_else(|| {
            standalone.absorb(request);
            &standalone
        });
        let mut lines = vec!["Automatic could not identify the exact action. Deny it if you are unsure.".to_string()];
        if !call.title.is_empty() {
            lines.push(format!("Cursor requested {}", call.title));
        }
        if !call.kind.is_empty() && call.kind != "other" {
            lines.push(format!("Action type: {}", call.kind));
        }
        if let Some(path) = &call.path {
            lines.push(path.clone());
        }
        if !call.raw_input.is_null() {
            lines.push(format!("{:#}", call.raw_input));
        }
        lines.join("\n")
    }

    /// The kind of call `id`, such as `execute`.
    pub fn kind(&self, id: &str) -> Option<&str> {
        self.calls.get(id).map(|c| c.kind.as_str())
    }

    /// The MCP server call `id` runs a tool of, when it is an MCP call.
    pub fn mcp_server(&self, id: &str) -> Option<&str> {
        self.calls.get(id).and_then(|c| str_at(&c.raw_input, "providerIdentifier"))
    }

    /// The short title of call `id`, as the transcript shows it.
    pub fn title(&self, id: &str) -> Option<String> {
        self.calls.get(id).map(|c| c.name_and_title().1)
    }

    /// Keep the client's answer to a permission request for call `id`. An
    /// agent may report a denied call as `completed` (Cursor does), so the
    /// answer decides how it closes.
    pub fn record_answer(&mut self, id: &str, allowed: bool) {
        self.calls.entry(id.to_string()).or_default().answer = Some(allowed);
    }

    /// Close every call that is still open, because the turn ended without
    /// their final update. Each closes as declined when the client denied
    /// it, else as failed with `why`. Forgets every call.
    pub fn close_open(&mut self, why: &str) -> Vec<SessionEvent> {
        let mut ids: Vec<String> = self.calls.iter().filter(|(_, c)| !c.closed).map(|(id, _)| id.clone()).collect();
        ids.sort();
        let mut events = Vec::new();
        for id in ids {
            events.extend(self.show(&id));
            let status = if self.calls[&id].answer == Some(false) { ToolStatus::Declined } else { ToolStatus::Failed };
            events.push(SessionEvent::ToolCallUpdate { tool_call_id: id, status, output: why.to_string(), subagent_id: None });
        }
        self.calls.clear();
        events
    }

    /// Forget every call, without events. For history a resumed session
    /// replays.
    pub fn clear(&mut self) {
        self.calls.clear();
    }

    /// The final `ToolCallUpdate` when `update` carries a final status.
    fn finish_if_done(&mut self, id: &str, update: &Value) -> Vec<SessionEvent> {
        let finished = match str_at(update, "status") {
            Some("completed") => ToolStatus::Completed,
            Some("failed") => ToolStatus::Failed,
            _ => return Vec::new(),
        };
        let Some(call) = self.calls.get_mut(id) else { return Vec::new() };
        if call.closed {
            return Vec::new();
        }
        call.closed = true;
        let exit_code = update.pointer("/rawOutput/exitCode").and_then(Value::as_i64);
        let status = match (call.answer, finished, exit_code) {
            (Some(false), _, _) => ToolStatus::Declined,
            (_, ToolStatus::Failed, _) => ToolStatus::Failed,
            (_, _, Some(code)) if code != 0 => ToolStatus::Failed,
            _ => ToolStatus::Completed,
        };
        let output = if status == ToolStatus::Declined { "You denied this.".to_string() } else { tool_output(update, exit_code) };
        vec![SessionEvent::ToolCallUpdate { tool_call_id: id.to_string(), status, output, subagent_id: None }]
    }
}

/// What a finished call printed: its `rawOutput` stdout and stderr, else
/// its text `content`, else its exit code when not zero. `diff` content is
/// left out: the Changes view reads changes from git.
fn tool_output(update: &Value, exit_code: Option<i64>) -> String {
    let raw = update.get("rawOutput");
    let streams: Vec<&str> = ["stdout", "stderr"]
        .iter()
        .filter_map(|key| raw.and_then(|r| str_at(r, key)))
        .filter(|s| !s.is_empty())
        .collect();
    if !streams.is_empty() {
        return streams.join("\n");
    }
    let content: Vec<&str> = update
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|c| str_at(c, "type") == Some("content"))
        .filter_map(|c| c.get("content").and_then(block_text))
        .collect();
    if !content.is_empty() {
        return content.join("\n");
    }
    match exit_code {
        Some(code) if code != 0 => format!("exit code {}", code),
        _ => String::new(),
    }
}

pub fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn instructions_go_as_their_own_block_ahead_of_the_users_text() {
        let image = Attachment {
            name: "shot.png".into(),
            path: PathBuf::from("/a/1-shot.png"),
            image: Some(attachments::Image { media_type: "image/png", data: "QUJD".into() }),
        };
        assert_eq!(
            prompt_blocks(Some("Facts"), "Look", &[image]),
            json!([
                { "type": "text", "text": "Facts" },
                { "type": "text", "text": "Look\n\nThe user attached these files:\n- /a/1-shot.png" },
                { "type": "image", "mimeType": "image/png", "data": "QUJD" },
            ])
        );
        assert_eq!(prompt_blocks(None, "hi", &[]), json!([{ "type": "text", "text": "hi" }]));
        assert_eq!(prompt_blocks(Some(" "), "hi", &[]), json!([{ "type": "text", "text": "hi" }]));
    }

    #[test]
    fn only_cursors_initialize_asks_for_the_parameterized_model_picker() {
        assert_eq!(cursor_initialize_params()["clientCapabilities"]["_meta"], json!({ "parameterizedModelPicker": true }));
        assert_eq!(cursor_initialize_params()["clientCapabilities"]["terminal"], json!(false));
        assert!(initialize_params()["clientCapabilities"].get("_meta").is_none());
    }

    #[test]
    fn stop_reasons_end_the_turn() {
        assert_eq!(turn_end(Some("end_turn")), (TurnStop::Completed, None));
        assert_eq!(turn_end(Some("cancelled")), (TurnStop::Cancelled, None));
        assert_eq!(turn_end(Some("refusal")).0, TurnStop::Failed);
        assert_eq!(turn_end(None).0, TurnStop::Failed);
    }

    #[test]
    fn unknown_permission_options_are_left_out() {
        let params = json!({ "options": [
            { "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" },
            { "optionId": "x", "name": "Maybe", "kind": "perhaps" },
            { "optionId": "reject-once", "name": "Reject", "kind": "reject_once" } ] });
        let ids: Vec<(String, bool)> = permission_options(&params).into_iter().map(|o| (o.id, o.allows)).collect();
        assert_eq!(ids, vec![("allow-once".to_string(), true), ("reject-once".to_string(), false)]);
    }

    #[test]
    fn a_generic_first_tool_call_waits_for_its_real_title() {
        let mut calls = ToolCalls::default();
        let first = json!({ "toolCallId": "t", "title": "Terminal", "kind": "execute", "status": "pending", "rawInput": {} });
        assert!(calls.on_tool_call(&first).is_empty());
        let update = json!({ "toolCallId": "t", "title": "`ls -a`", "rawInput": { "command": "ls -a" } });
        assert_eq!(
            calls.on_tool_call_update(&update),
            vec![SessionEvent::ToolCall { tool_call_id: "t".into(), name: "Shell".into(), title: "ls -a".into(), subagent_id: None }]
        );
        let done = json!({ "toolCallId": "t", "status": "completed", "rawOutput": { "exitCode": 2, "stdout": "", "stderr": "nope" } });
        assert_eq!(
            calls.on_tool_call_update(&done),
            vec![SessionEvent::ToolCallUpdate { tool_call_id: "t".into(), status: ToolStatus::Failed, output: "nope".into(), subagent_id: None }]
        );
    }

    #[test]
    fn a_denied_call_closes_as_declined_even_when_reported_completed() {
        let mut calls = ToolCalls::default();
        calls.on_tool_call(&json!({ "toolCallId": "t", "kind": "execute", "rawInput": { "command": "rm x" } }));
        calls.record_answer("t", false);
        let events = calls.on_tool_call_update(&json!({ "toolCallId": "t", "status": "completed" }));
        assert!(matches!(&events[..], [SessionEvent::ToolCallUpdate { status: ToolStatus::Declined, .. }]));
    }

    #[test]
    fn open_calls_close_when_the_turn_ends_without_them() {
        let mut calls = ToolCalls::default();
        calls.on_tool_call(&json!({ "toolCallId": "a", "kind": "execute", "title": "Terminal", "rawInput": {} }));
        calls.on_tool_call(&json!({ "toolCallId": "b", "kind": "execute", "rawInput": { "command": "sleep 9" } }));
        calls.on_tool_call_update(&json!({ "toolCallId": "b", "status": "completed" }));
        let events = calls.close_open("Stopped");
        assert_eq!(
            events,
            vec![
                SessionEvent::ToolCall { tool_call_id: "a".into(), name: "Shell".into(), title: "Terminal".into(), subagent_id: None },
                SessionEvent::ToolCallUpdate { tool_call_id: "a".into(), status: ToolStatus::Failed, output: "Stopped".into(), subagent_id: None },
            ]
        );
        assert!(calls.close_open("Stopped").is_empty());
    }

    #[test]
    fn mcp_calls_name_the_tool_and_server_and_diffs_are_ignored() {
        let mut calls = ToolCalls::default();
        calls.on_tool_call(&json!({ "toolCallId": "m", "title": "MCP: tool", "kind": "other", "rawInput": {} }));
        let shown = calls.on_tool_call_update(&json!({ "toolCallId": "m", "title": "srv: echo",
            "rawInput": { "providerIdentifier": "srv", "toolName": "echo", "args": { "x": 1 } } }));
        assert!(matches!(&shown[..], [SessionEvent::ToolCall { name, title, .. }] if name == "echo" && title == "srv"));
        assert_eq!(calls.mcp_server("m"), Some("srv"));
        assert!(calls.action("m").unwrap().starts_with("echo from the MCP server srv"));
        let edit = json!({ "toolCallId": "e", "kind": "edit", "status": "completed",
            "locations": [{ "path": "/p/a.txt" }],
            "content": [{ "type": "diff", "path": "/p/a.txt", "oldText": "-- /dev/null", "newText": "++ b//p/a.txt\nx" }] });
        let events = calls.on_tool_call(&edit);
        assert!(matches!(&events[1], SessionEvent::ToolCallUpdate { output, status: ToolStatus::Completed, .. } if output.is_empty()));
    }
}
