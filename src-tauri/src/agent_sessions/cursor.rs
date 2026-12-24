//! Cursor's protocol: `cursor-agent acp`, the Agent Client Protocol.
//!
//! The generic ACP parts are in [`super::acp`]. The shapes and behaviour
//! here were recorded from `cursor-agent` 2026.10.22. The fixtures under
//! `fixtures/cursor_*` are those recordings with private data removed. See
//! automatic-meta/general/plans/harness/cursor-spike/findings.md.
//!
//! The session:
//! 1. `initialize`, asking for Cursor's parameterized model picker
//!    ([`acp::cursor_initialize_params`]).
//! 2. `session/new {cwd, mcpServers}`, or `session/load {sessionId, cwd,
//!    mcpServers}` to continue a saved session. `mcpServers` holds the
//!    servers of the session folder's `.cursor/mcp.json`, which Cursor
//!    itself loads only once each is approved for that folder (see
//!    [`super::cursor_mcp`]), then Automatic's own. `session/load` replays the
//!    whole conversation as `session/update`s before it replies. Automatic
//!    shows its own saved transcript, so the replay is dropped. The reply
//!    holds the current mode and the session's settings, `configOptions`:
//!    the model, by its bare name, and that model's parameters.
//! 3. `session/set_mode` when the session should run in a mode other than
//!    the one Cursor reports. `session/set_config_option {sessionId,
//!    configId: "model", value}` for another model, then `{configId, value}`
//!    for another effort. The effort is the model's setting in the
//!    `thought_level` category, and its id differs from model to model
//!    (`effort`, `reasoning`, `thinking`, ...), so it is read from the
//!    `configOptions` each reply returns. A model with no such setting takes
//!    no effort, and the chosen effort is cleared.
//! 4. `session/prompt` per message. The reply ends the turn with a stop
//!    reason. The first prompt of each process carries Automatic's
//!    instructions as a text block of its own, ahead of the user's text:
//!    ACP has no system prompt.
//!
//! What Cursor does that the protocol must work around:
//! - A second `session/prompt` while a turn runs stops that turn (its
//!   prompt returns `cancelled`) and starts a new one. Automatic's GUI
//!   holds a message sent mid-turn until the turn ends, unless the user
//!   chooses to send it now, which stops the turn. No `session/cancel` is
//!   sent first, because a cancel that arrived late could stop the new
//!   turn too.
//! - A tool call the user denied reports `completed`. The protocol keeps
//!   its own answers and shows the call as declined.
//! - A turn that is cancelled or interrupted leaves its tool calls open.
//!   They are closed when the prompt returns.
//! - The first `tool_call` is generic ("Terminal", "Edit File"); the real
//!   command or path comes in the first `tool_call_update`.
//! - Edit diffs are malformed, so they are not shown. The Changes view
//!   reads changes from git.
//! - File edits never ask, in any mode; only shell commands outside the
//!   user's Cursor allowlist and MCP tools do. See [`super::mode`].
//!
//! Cursor reports no plan limits and no context use, and cannot compact.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{json, Value};

use super::acp::{self, str_at, OfferedOption, ToolCalls};
use super::attachments::Attachment;
use super::choice::{cursor_current_model, cursor_effort_option, ModelChoice};
use super::events::{capped_detail, Answers, SessionEvent, TurnStop};
use super::mode::PermissionMode;
use super::session::{AgentProtocol, Step};
use super::AgentKind;

/// The arguments that start Cursor in this protocol. `acp` takes no flags.
pub fn cursor_args() -> Vec<String> {
    vec!["acp".to_string()]
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Initialize,
    Session,
    Prompt,
    SetMode(PermissionMode),
    /// The model of this choice; its effort follows once Cursor takes it.
    SetModel(ModelChoice, String),
    /// The effort of this choice, whose model Cursor already runs.
    SetEffort(ModelChoice),
}

/// A permission request Cursor is waiting on.
struct OpenPermission {
    /// The JSON-RPC id to answer, exactly as Cursor sent it.
    rpc_id: Value,
    tool_call_id: Option<String>,
    options: Vec<OfferedOption>,
}

/// What a tool call stopped by the end of its turn says.
const STOPPED_BY_CANCEL: &str = "Stopped when the turn was cancelled.";
const STOPPED_BY_MESSAGE: &str = "Stopped when you sent a new message.";
const STOPPED_BY_END: &str = "Stopped when the turn ended.";

/// Everything a Cursor session starts with, from the launch.
#[derive(Debug, Clone, Default)]
pub struct CursorStart {
    pub cwd: PathBuf,
    /// The Cursor session to continue with `session/load`.
    pub resume: Option<String>,
    pub choice: ModelChoice,
    pub mode: PermissionMode,
    /// Automatic's instructions, sent ahead of the first prompt.
    pub instructions: String,
    /// The `mcpServers` of `session/new` and `session/load`. Holds secrets.
    pub mcp_servers: Vec<Value>,
    /// MCP servers whose tools run without asking the user.
    pub auto_allow_servers: Vec<String>,
}

/// Cursor ACP protocol state. See the module docs.
pub struct CursorProtocol {
    start: CursorStart,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    session_id: Option<String>,
    /// `session/load` has not replied: its replay is being dropped.
    loading: bool,
    /// A turn was requested and has not ended.
    turn_active: bool,
    /// The open `session/prompt` requests, oldest first. More than one
    /// while a message sent mid-turn interrupts the turn.
    prompts: Vec<u64>,
    /// A prompt sent before the session existed, with its attachments.
    queued_prompt: Option<(String, Vec<Attachment>)>,
    permissions: HashMap<String, OpenPermission>,
    tools: ToolCalls,
    mode: PermissionMode,
    /// A mode sent with `session/set_mode` that Cursor has not answered.
    mode_requested: Option<PermissionMode>,
    /// The mode id Cursor last reported.
    cursor_mode: Option<String>,
    choice: ModelChoice,
    /// The model Cursor reported when the session started. "Default"
    /// returns to it, because Cursor keeps the last model set.
    session_model: Option<String>,
    /// The model Cursor runs now: the one it last reported, else the one it
    /// last took.
    running_model: Option<String>,
    /// The session's settings as Cursor last reported them: its
    /// `configOptions`. `Null` when Cursor has not said.
    config_options: Value,
    /// The effort each model had when Cursor first reported it, by model.
    /// Cursor starts a model at its own default effort, so "Default" effort
    /// returns to this value.
    default_efforts: HashMap<String, String>,
    /// The instructions went with a prompt of this process.
    instructions_sent: bool,
    /// The session cannot go on; nothing more is sent.
    blocked: bool,
}

impl CursorProtocol {
    pub fn new(start: CursorStart) -> Self {
        Self {
            mode: start.mode,
            // Saved choices may hold the bracketed ids Cursor once took.
            choice: start.choice.clone().for_cursor(),
            start,
            next_id: 0,
            pending: HashMap::new(),
            session_id: None,
            loading: false,
            turn_active: false,
            prompts: Vec::new(),
            queued_prompt: None,
            permissions: HashMap::new(),
            tools: ToolCalls::default(),
            mode_requested: None,
            cursor_mode: None,
            session_model: None,
            running_model: None,
            config_options: Value::Null,
            default_efforts: HashMap::new(),
            instructions_sent: false,
            blocked: false,
        }
    }

    /// The protocol for a session launched from `spec`.
    pub fn from_spec(spec: &super::launch::LaunchSpec) -> Self {
        Self::new(CursorStart {
            cwd: spec.cwd.clone(),
            resume: spec.resume.clone(),
            choice: spec.choice.clone(),
            mode: spec.mode,
            instructions: spec.instructions.clone(),
            mcp_servers: spec.acp_mcp_servers.0.clone(),
            auto_allow_servers: spec.auto_allow_servers.clone(),
        })
    }

    fn request(&mut self, kind: Pending, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.pending.insert(self.next_id, kind);
        acp::request(self.next_id, method, params)
    }

    fn session_params(&self) -> Value {
        let mut params = json!({ "cwd": self.start.cwd.to_string_lossy(), "mcpServers": self.start.mcp_servers });
        if let Some(id) = &self.start.resume {
            params["sessionId"] = json!(id);
        }
        params
    }

    fn send_prompt(&mut self, session_id: &str, text: &str, attachments: &[Attachment]) -> Value {
        let instructions = (!self.instructions_sent).then_some(self.start.instructions.as_str());
        self.instructions_sent = true;
        let prompt = acp::prompt_blocks(instructions, text, attachments);
        let message = self.request(Pending::Prompt, "session/prompt", json!({ "sessionId": session_id, "prompt": prompt }));
        self.prompts.push(self.next_id);
        message
    }

    /// Stop the session: refuse further prompts, drop a waiting prompt,
    /// and end the turn it started.
    fn block(&mut self, reason: &str) -> Vec<SessionEvent> {
        self.blocked = true;
        self.queued_prompt = None;
        if !self.turn_active {
            return Vec::new();
        }
        self.turn_active = false;
        vec![SessionEvent::TurnEnded { stop: TurnStop::Failed, message: Some(reason.to_string()) }]
    }

    /// Close every open permission request: the turn that asked is over.
    fn withdraw_permissions(&mut self) -> Vec<SessionEvent> {
        let mut ids: Vec<String> = self.permissions.drain().map(|(id, _)| id).collect();
        ids.sort();
        ids.into_iter().map(|request_id| SessionEvent::PermissionResolved { request_id }).collect()
    }

    fn on_session_ready(&mut self, result: &Value) -> Step {
        let Some(session_id) = str_at(result, "sessionId").map(str::to_string).or_else(|| self.start.resume.clone()) else {
            let message = "Cursor started a session without an id";
            let mut events = vec![SessionEvent::Error { message: message.into() }];
            events.extend(self.block(message));
            return Step { events, send: Vec::new() };
        };
        self.loading = false;
        // Anything the replay left behind belongs to the old run.
        self.tools.clear();
        self.session_id = Some(session_id.clone());
        self.cursor_mode = result.pointer("/modes/currentModeId").and_then(Value::as_str).map(str::to_string);
        self.take_config_options(result);
        self.session_model = cursor_current_model(&self.config_options).or_else(|| {
            let id = result.pointer("/models/currentModelId").and_then(Value::as_str)?;
            Some(super::choice::cursor_bare_model(id).to_string())
        });
        self.running_model = self.session_model.clone();
        let mut step = Step::event(SessionEvent::Started { agent_session_id: session_id.clone(), model: self.session_model.clone() });
        if let Some(wanted) = self.mode.cursor() {
            if self.cursor_mode.as_deref() != Some(wanted) {
                let mode = self.mode;
                self.mode_requested = Some(mode);
                step.send.push(self.request(Pending::SetMode(mode), "session/set_mode", json!({ "sessionId": session_id, "modeId": wanted })));
            }
        }
        let choice = self.choice.clone();
        let chosen = self.apply_choice(&session_id, choice);
        step.events.extend(chosen.events);
        step.send.extend(chosen.send);
        if let Some((text, attachments)) = self.queued_prompt.take() {
            step.send.push(self.send_prompt(&session_id, &text, &attachments));
        }
        step
    }

    /// The model Cursor runs now.
    fn current_model(&self) -> Option<String> {
        self.running_model.clone()
    }

    fn set_config_option(&mut self, kind: Pending, session_id: &str, config_id: &str, value: &str) -> Value {
        self.request(kind, "session/set_config_option", json!({ "sessionId": session_id, "configId": config_id, "value": value }))
    }

    /// Ask Cursor for `choice`: its model, or "Default" the model the
    /// session started with, when Cursor runs another, else its effort.
    fn apply_choice(&mut self, session_id: &str, choice: ModelChoice) -> Step {
        let wanted = choice.model.clone().or_else(|| self.session_model.clone());
        match wanted {
            Some(model) if Some(&model) != self.current_model().as_ref() => {
                let message = self.set_config_option(Pending::SetModel(choice, model.clone()), session_id, "model", &model);
                Step::send(message)
            }
            _ => self.apply_effort(session_id, choice),
        }
    }

    /// Ask Cursor for `choice`'s effort, on the model it runs now. No effort
    /// returns to the effort the model started at, when Automatic saw it. A
    /// model with no effort setting, or one that does not list the chosen
    /// effort (such as an effort carried over from an old bracketed id),
    /// clears the chosen effort.
    fn apply_effort(&mut self, session_id: &str, choice: ModelChoice) -> Step {
        let Some(option) = cursor_effort_option(&self.config_options) else {
            return self.choice_taken(ModelChoice { effort: None, ..choice });
        };
        let unlisted = choice.effort.as_ref().is_some_and(|e| !option.values.is_empty() && !option.values.contains(e));
        if unlisted {
            return self.choice_taken(ModelChoice { effort: None, ..choice });
        }
        let wanted = match &choice.effort {
            Some(effort) => Some(effort.clone()),
            None => self.current_model().and_then(|model| self.default_efforts.get(&model).cloned()),
        };
        match wanted {
            Some(effort) if option.current.as_deref() != Some(effort.as_str()) => {
                Step::send(self.set_config_option(Pending::SetEffort(choice), session_id, &option.id, &effort))
            }
            _ => self.choice_taken(choice),
        }
    }

    /// The session now runs `choice`. Reported once.
    fn choice_taken(&mut self, choice: ModelChoice) -> Step {
        if choice == self.choice {
            return Step::default();
        }
        self.choice = choice;
        Step::event(SessionEvent::ChoiceChanged { model: self.choice.model.clone(), effort: self.choice.effort.clone(), next_turn: false })
    }

    /// Keep the settings a session or `session/set_config_option` reply
    /// returns, and the effort of a model seen for the first time. A reply
    /// without them leaves them unknown, so no effort setting of the model
    /// before is used for the next.
    fn take_config_options(&mut self, result: &Value) {
        self.config_options = result.get("configOptions").cloned().unwrap_or(Value::Null);
        let model = cursor_current_model(&self.config_options);
        if model.is_some() {
            self.running_model = model.clone();
        }
        let effort = cursor_effort_option(&self.config_options).and_then(|o| o.current);
        if let (Some(model), Some(effort)) = (model, effort) {
            self.default_efforts.entry(model).or_insert(effort);
        }
    }

    /// The reply to a `session/prompt`. A turn interrupted by a newer
    /// prompt ends quietly: the newer prompt carries the turn on.
    fn on_prompt_reply(&mut self, id: u64, message: &Value) -> Step {
        self.prompts.retain(|p| *p != id);
        let superseded = !self.prompts.is_empty();
        let error = message.get("error").map(|e| str_at(e, "message").unwrap_or("unknown error").to_string());
        let stop_reason = message.pointer("/result/stopReason").and_then(Value::as_str);
        let why = match (superseded, stop_reason) {
            (true, _) => STOPPED_BY_MESSAGE,
            (false, Some("cancelled")) => STOPPED_BY_CANCEL,
            _ => STOPPED_BY_END,
        };
        let mut events = self.tools.close_open(why);
        events.extend(self.withdraw_permissions());
        if superseded {
            if let Some(error) = error {
                events.push(SessionEvent::Error { message: format!("Cursor refused the message: {}", error) });
            }
            return Step { events, send: Vec::new() };
        }
        self.turn_active = false;
        let (stop, text) = match error {
            Some(error) => (TurnStop::Failed, Some(error)),
            None => acp::turn_end(stop_reason),
        };
        events.push(SessionEvent::TurnEnded { stop, message: text });
        Step { events, send: Vec::new() }
    }

    fn on_response(&mut self, id: u64, message: &Value) -> Step {
        let Some(kind) = self.pending.remove(&id) else { return Step::default() };
        let error = message.get("error");
        let error_text = error.map(|e| str_at(e, "message").unwrap_or("unknown error").to_string());
        let result = message.get("result").unwrap_or(&Value::Null);
        match kind {
            Pending::Initialize => match error_text {
                Some(text) => self.fail_start(format!("Cursor refused to start: {}", text)),
                None => {
                    self.loading = self.start.resume.is_some();
                    let method = if self.loading { "session/load" } else { "session/new" };
                    let params = self.session_params();
                    Step::send(self.request(Pending::Session, method, params))
                }
            },
            Pending::Session => match error {
                Some(error) if error.get("code").and_then(Value::as_i64) == Some(acp::AUTH_REQUIRED) => {
                    self.loading = false;
                    let mut events = vec![SessionEvent::AuthRequired { hint: AgentKind::Cursor.login_hint().to_string() }];
                    events.extend(self.block("Cursor is not signed in"));
                    Step { events, send: Vec::new() }
                }
                Some(_) => {
                    self.loading = false;
                    let what = if self.start.resume.is_some() { "continue the session" } else { "start a session" };
                    self.fail_start(format!("Cursor could not {}: {}", what, error_text.unwrap_or_default()))
                }
                None => self.on_session_ready(result),
            },
            Pending::Prompt => self.on_prompt_reply(id, message),
            Pending::SetMode(mode) => {
                // A later change may still be waiting; it keeps its claim.
                if self.mode_requested == Some(mode) {
                    self.mode_requested = None;
                }
                match error_text {
                    Some(text) => {
                        let refused = format!("Cursor refused the {} mode: {}", mode.label(), text);
                        if self.mode == PermissionMode::AllowAll && mode != PermissionMode::AllowAll {
                            // The user left Allow all. Automatic stops answering
                            // for them even though Cursor kept its mode, so
                            // Cursor's own `agent` mode asks again.
                            self.mode = PermissionMode::AcceptEdits;
                            let message = format!("{} Automatic no longer allows actions without asking, so the session is in Accept edits.", refused);
                            return Step {
                                events: vec![
                                    SessionEvent::Error { message },
                                    SessionEvent::ModeChanged { mode: PermissionMode::AcceptEdits, next_turn: false },
                                ],
                                send: Vec::new(),
                            };
                        }
                        let mut events = vec![SessionEvent::Error { message: refused }];
                        // The session stays in the mode Cursor last reported.
                        let actual = self.cursor_mode.as_deref().and_then(|id| PermissionMode::from_cursor(id, self.mode));
                        if let Some(actual) = actual.filter(|a| *a != self.mode) {
                            self.mode = actual;
                            events.push(SessionEvent::ModeChanged { mode: actual, next_turn: false });
                        }
                        Step { events, send: Vec::new() }
                    }
                    None => {
                        self.cursor_mode = mode.cursor().map(str::to_string);
                        self.mode_changed(mode)
                    }
                }
            }
            Pending::SetModel(choice, model) => match error_text {
                Some(text) => Step::event(SessionEvent::Error { message: format!("Cursor refused the model: {}", text) }),
                None => {
                    self.take_config_options(result);
                    // A reply without settings still means Cursor took the model.
                    if cursor_current_model(&self.config_options).is_none() {
                        self.running_model = Some(model);
                    }
                    match self.session_id.clone() {
                        Some(session_id) => self.apply_effort(&session_id, choice),
                        None => Step::default(),
                    }
                }
            },
            Pending::SetEffort(choice) => match error_text {
                Some(text) => {
                    let mut step = Step::event(SessionEvent::Error { message: format!("Cursor refused the effort: {}", text) });
                    // The model changed on the way, and runs at its own effort.
                    if choice.model != self.choice.model {
                        let taken = self.choice_taken(ModelChoice { effort: None, ..choice });
                        step.events.extend(taken.events);
                    }
                    step
                }
                None => {
                    self.take_config_options(result);
                    self.choice_taken(choice)
                }
            },
        }
    }

    fn fail_start(&mut self, message: String) -> Step {
        let mut events = vec![SessionEvent::Error { message: message.clone() }];
        events.extend(self.block(&message));
        Step { events, send: Vec::new() }
    }

    /// Answer every open permission request as cancelled, as ACP asks of a
    /// client that stops a turn, and close each card.
    fn cancel_open_permissions(&mut self) -> Step {
        let mut ids: Vec<String> = self.permissions.keys().cloned().collect();
        ids.sort();
        let mut step = Step::default();
        for id in ids {
            let open = self.permissions.remove(&id).expect("listed above");
            step.send.push(acp::reply(&open.rpc_id, acp::permission_cancelled()));
            step.events.push(SessionEvent::PermissionResolved { request_id: id });
        }
        step
    }

    /// Whether Automatic answers permission requests for the user. Automatic
    /// itself enforces Allow all, so this takes the stricter of the mode now
    /// and a mode change Cursor has not confirmed: leaving Allow all stops
    /// the answers at once, and entering it starts them only once Cursor
    /// has taken the change.
    fn allows_all(&self) -> bool {
        self.mode == PermissionMode::AllowAll && self.mode_requested.is_none_or(|m| m == PermissionMode::AllowAll)
    }

    /// The session is now in `mode`. Reported once.
    fn mode_changed(&mut self, mode: PermissionMode) -> Step {
        if mode == self.mode {
            return Step::default();
        }
        self.mode = mode;
        Step::event(SessionEvent::ModeChanged { mode, next_turn: false })
    }

    fn on_permission_request(&mut self, rpc_id: &Value, params: &Value) -> Step {
        let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
        self.tools.absorb_request(tool_call);
        let tool_call_id = str_at(tool_call, "toolCallId").map(str::to_string);
        let mut events = tool_call_id.as_deref().map(|id| self.tools.show(id)).unwrap_or_default();
        let options = acp::permission_options(params);
        let kind = tool_call_id.as_deref().and_then(|id| self.tools.kind(id)).unwrap_or("other").to_string();
        let server = tool_call_id.as_deref().and_then(|id| self.tools.mcp_server(id)).map(str::to_string);
        let action = tool_call_id.as_deref().and_then(|id| self.tools.action(id));
        let title = match (kind.as_str(), &server) {
            ("execute", _) => "Run this command?",
            ("edit" | "delete" | "move", _) => "Allow this file change?",
            (_, Some(_)) => "Allow this MCP tool?",
            _ => "Allow this action?",
        };
        let detail = action.clone().unwrap_or_else(|| "Cursor did not say exactly what this will do. Deny it unless you expected it.".to_string());

        // Allow all, or a server whose tools run without asking: answer for
        // the user with "allow once", which Cursor does not remember.
        // A server's tools run without asking only for an MCP call: a shell
        // command or file change that names a server never does.
        let mcp_call = !matches!(kind.as_str(), "execute" | "edit" | "delete" | "move" | "read" | "search" | "fetch");
        let auto = self.allows_all()
            || (mcp_call && server.as_ref().is_some_and(|s| self.start.auto_allow_servers.contains(s)));
        let allow_once = options.iter().find(|o| o.allows && o.id == "allow-once").or_else(|| options.iter().find(|o| o.allows && !o.label.contains("always")));
        if let (true, Some(allow), Some(action)) = (auto, allow_once, action) {
            if let Some(id) = &tool_call_id {
                self.tools.record_answer(id, true);
            }
            let shown_title = tool_call_id.as_deref().and_then(|id| self.tools.title(id)).unwrap_or_else(|| action.clone());
            events.push(SessionEvent::PermissionAutoAllowed { title: shown_title, detail: capped_detail(action).0 });
            return Step { events, send: vec![acp::reply(rpc_id, acp::permission_selected(&allow.id))] };
        }

        if options.is_empty() {
            // Nothing the user could pick: refuse rather than leave Cursor waiting.
            events.push(SessionEvent::Error { message: "Cursor asked for permission with no answer Automatic knows, so it was refused.".into() });
            return Step { events, send: vec![acp::reply(rpc_id, acp::permission_cancelled())] };
        }
        let request_id = request_key(rpc_id);
        let reason: Vec<&str> = tool_call
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|c| c.get("content").and_then(acp::block_text))
            // A code block repeats the arguments the detail shows.
            .filter(|t| !t.trim_start().starts_with("```"))
            .collect();
        let (detail, complete) = capped_detail(detail);
        events.push(SessionEvent::PermissionRequested {
            request_id: request_id.clone(),
            title: title.to_string(),
            detail,
            reason: (!reason.is_empty()).then(|| reason.join("\n")),
            options: options.iter().map(OfferedOption::to_event_option).collect(),
            complete,
            subagent_id: None,
        });
        self.permissions.insert(request_id, OpenPermission { rpc_id: rpc_id.clone(), tool_call_id, options });
        Step { events, send: Vec::new() }
    }

    fn on_update(&mut self, update: &Value) -> Step {
        let events = match str_at(update, "sessionUpdate") {
            Some("agent_message_chunk") => chunk(update).map(|text| SessionEvent::MessageChunk { text, subagent_id: None }).into_iter().collect(),
            Some("agent_thought_chunk") => chunk(update).map(|text| SessionEvent::ThoughtChunk { text, subagent_id: None }).into_iter().collect(),
            Some("tool_call") => self.tools.on_tool_call(update),
            Some("tool_call_update") => self.tools.on_tool_call_update(update),
            Some("current_mode_update") => {
                let Some(id) = str_at(update, "currentModeId") else { return Step::default() };
                self.cursor_mode = Some(id.to_string());
                let basis = self.mode_requested.unwrap_or(self.mode);
                return match PermissionMode::from_cursor(id, basis) {
                    Some(mode) => self.mode_changed(mode),
                    None => Step::default(),
                };
            }
            // Titles, commands, plans and replayed user messages: Automatic
            // names sessions and keeps the user's messages itself.
            _ => Vec::new(),
        };
        Step { events, send: Vec::new() }
    }
}

impl AgentProtocol for CursorProtocol {
    fn start(&mut self) -> Step {
        Step::send(self.request(Pending::Initialize, "initialize", acp::cursor_initialize_params()))
    }

    fn prompt(&mut self, text: &str, attachments: &[Attachment]) -> Result<Step, String> {
        if text.trim().is_empty() && attachments.is_empty() {
            return Err("The message is empty".into());
        }
        if self.blocked {
            return Err("This Cursor session cannot take messages. Start a new one.".into());
        }
        let Some(session_id) = self.session_id.clone() else {
            if self.queued_prompt.is_some() {
                return Err("Cursor is still starting. Send again in a moment.".into());
            }
            self.queued_prompt = Some((text.to_string(), attachments.to_vec()));
            self.turn_active = true;
            return Ok(Step::event(SessionEvent::TurnStarted));
        };
        // A message during a turn stops that turn and starts the next. The
        // stopped turn's open requests are answered first, as for a cancel.
        let mut step = Step::default();
        if self.turn_active {
            step = self.cancel_open_permissions();
        } else {
            self.turn_active = true;
            step.events.push(SessionEvent::TurnStarted);
        }
        step.send.push(self.send_prompt(&session_id, text, attachments));
        Ok(step)
    }

    fn cancel(&mut self) -> Step {
        if !self.turn_active {
            return Step::default();
        }
        let Some(session_id) = self.session_id.clone() else {
            self.queued_prompt = None;
            self.turn_active = false;
            return Step::event(SessionEvent::TurnEnded { stop: TurnStop::Cancelled, message: None });
        };
        let mut step = self.cancel_open_permissions();
        step.send.push(acp::notification("session/cancel", json!({ "sessionId": session_id })));
        step
    }

    fn respond_permission(&mut self, request_id: &str, option_id: &str) -> Result<Step, String> {
        let open = self.permissions.get(request_id).ok_or_else(|| format!("No open permission request '{}'", request_id))?;
        let option = open
            .options
            .iter()
            .find(|o| o.id == option_id)
            .cloned()
            .ok_or_else(|| format!("Unknown permission option '{}'", option_id))?;
        let open = self.permissions.remove(request_id).expect("checked above");
        if let Some(id) = &open.tool_call_id {
            self.tools.record_answer(id, option.allows);
        }
        Ok(Step {
            events: vec![SessionEvent::PermissionResolved { request_id: request_id.to_string() }],
            send: vec![acp::reply(&open.rpc_id, acp::permission_selected(option_id))],
        })
    }

    fn answer_question(&mut self, request_id: &str, _answers: Option<Answers>) -> Result<Step, String> {
        Err(format!("No open question '{}'", request_id))
    }

    /// A mode Cursor does not offer is refused with an error event. Accept
    /// edits and Allow all share Cursor's `agent` mode, so a change between
    /// them takes effect at once.
    fn set_mode(&mut self, mode: PermissionMode) -> Step {
        let Some(wanted) = mode.cursor() else {
            let message = mode.check(AgentKind::Cursor).err().unwrap_or_default();
            return Step::event(SessionEvent::Error { message });
        };
        let Some(session_id) = self.session_id.clone() else {
            // Sent once the session exists.
            return self.mode_changed(mode);
        };
        if self.cursor_mode.as_deref() == Some(wanted) && self.mode_requested.is_none() {
            return self.mode_changed(mode);
        }
        self.mode_requested = Some(mode);
        Step::send(self.request(Pending::SetMode(mode), "session/set_mode", json!({ "sessionId": session_id, "modeId": wanted })))
    }

    fn set_choice(&mut self, choice: ModelChoice) -> Result<Step, String> {
        choice.check(AgentKind::Cursor)?;
        let choice = choice.for_cursor();
        if choice == self.choice {
            return Ok(Step::default());
        }
        let Some(session_id) = self.session_id.clone() else {
            // Sent once the session exists.
            return Ok(self.choice_taken(choice));
        };
        Ok(self.apply_choice(&session_id, choice))
    }

    fn compact(&mut self) -> Result<Step, String> {
        Err("Cursor cannot compact the conversation.".into())
    }

    fn on_message(&mut self, message: &Value) -> Step {
        let method = str_at(message, "method");
        match (method, message.get("id")) {
            (Some("session/request_permission"), Some(id)) => {
                let params = message.get("params").unwrap_or(&Value::Null);
                self.on_permission_request(id, params)
            }
            (Some(other), Some(id)) => Step::send(acp::method_not_found(id, other)),
            (Some("session/update"), None) => {
                // The replay `session/load` sends before it replies.
                if self.loading {
                    return Step::default();
                }
                match message.pointer("/params/update") {
                    Some(update) => self.on_update(update),
                    None => Step::default(),
                }
            }
            (Some(_), None) => Step::default(),
            (None, Some(id)) => id.as_u64().map(|id| self.on_response(id, message)).unwrap_or_default(),
            (None, None) => Step::default(),
        }
    }
}

/// The text of a message or thought chunk. `None` when it is empty or not
/// text.
fn chunk(update: &Value) -> Option<String> {
    update.get("content").and_then(acp::block_text).filter(|t| !t.is_empty()).map(str::to_string)
}

/// A JSON-RPC id as a string key. Cursor uses numbers.
fn request_key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
#[path = "cursor_tests.rs"]
mod tests;
