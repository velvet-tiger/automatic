//! Claude Code's headless stream-json protocol.
//!
//! Started as `claude -p --input-format stream-json --output-format
//! stream-json --permission-prompt-tool stdio`. One JSON value per line each
//! way. Anthropic does not document this protocol formally: it is the wire
//! format of the Claude Agent SDK. The message shapes below were recorded
//! from Claude Code 2.1.332; the fixtures under `fixtures/claude_*.jsonl`
//! are those recordings with private data removed.
//!
//! Sent to the CLI:
//! - `{type:"control_request", request_id, request:{subtype:"initialize"}}`
//! - `{type:"user", uuid, message:{role:"user", content:[{type:"text", text}]}}`,
//!   followed by one `{type:"image", source:{type:"base64", media_type,
//!   data}}` block per attached image. The text lists the path of every
//!   attached file's copy.
//! - `{type:"control_request", request_id, request:{subtype:"interrupt"}}`
//! - `{type:"control_request", request_id, request:{subtype:
//!   "set_permission_mode", mode}}`, answered with a `control_response` of
//!   `success` and `{mode}`, or `error` with `error` and `error_code`.
//! - `{type:"control_request", request_id, request:{subtype:"set_model",
//!   model}}`. A `null` model goes back to Claude's own default, not the
//!   `--model` the session started with. Takes effect at once.
//! - `{type:"control_request", request_id, request:{subtype:
//!   "apply_flag_settings", settings:{effortLevel}}}` changes the effort.
//!   It overrides `--effort`, and a `null` level goes back to it, so the
//!   effort is never passed as `--effort`: it is sent this way right after
//!   `initialize`, and `null` then means Claude's own default. There is no
//!   `set_effort` request.
//! - `{type:"control_response", response:{subtype:"success", request_id,
//!   response:{behavior:"allow", updatedInput} | {behavior:"deny", message}}}`
//! - `{type:"control_request", request_id, request:{subtype:"get_usage"}}`
//!   and `{subtype:"get_context_usage"}`: plan limits and context use, read
//!   at start and after every turn. Neither runs the model, so neither
//!   spends quota. Both are undocumented, so a failed or unreadable answer
//!   only leaves the usage unshown.
//!
//! Received and used:
//! - `system`/`init`: the CLI's session id, model and `permissionMode`.
//! - `system`/`status`: `permissionMode` after every mode change, including
//!   ones Claude makes itself, such as leaving plan mode.
//! - `control_response`: the answer to a `set_permission_mode`,
//!   `set_model` or `apply_flag_settings` request.
//! - `stream_event` with `text_delta` or `thinking_delta`: reply chunks.
//! - `assistant` messages: complete `tool_use` blocks.
//! - `user` messages: `tool_result` blocks, and a subagent's reply. A
//!   subagent that ends its run with `SubagentHandback` sends its report as
//!   a user message: `Another Claude session sent a message:` followed by
//!   `<agent-message from="ID">` and `[Subagent hand-back]`. See
//!   [`parse_hand_back`].
//! - `control_request` with subtype `can_use_tool`: a permission request.
//!   It names the tool call in `tool_use_id`. A subagent's request also
//!   carries `agent_id` in `request`, equal to its task id; recorded from
//!   2.1.332 in `fixtures/claude_subagent_permission.jsonl`. The request
//!   is tagged with the subagent `agent_id` names, or else with the one
//!   that made the tool call `tool_use_id` names. For the `AskUserQuestion` tool it is a question instead. Its input is
//!   `{questions:[{question, header, options:[{label, description}],
//!   multiSelect}]}`, and the answer goes back as `allow` with the input
//!   plus `answers`, a map from each question's text to the chosen labels
//!   joined by ", ".
//! - `result`: the end of a turn.
//! - `system`/`task_started`, `task_progress`, `task_updated` and
//!   `task_notification`: a subagent's start, its current activity, and
//!   its end. `task_started` names the `Agent` tool call that started it
//!   (`tool_use_id`), has `subagent_type` for a subagent, and `prompt`,
//!   the subagent's brief. Shells send the same messages, foreground ones
//!   too (`is_backgrounded: false`), and are left out.
//! - A subagent's own `assistant` and `user` messages carry
//!   `parent_tool_use_id`, the id of the `Agent` call that started it, and
//!   usually `agent_id`, which in 2.1.332 equals the task id. A background
//!   subagent's messages may lack `agent_id`. They become the subagent's
//!   own transcript: events tagged with its task id. Its first `user` text
//!   is its brief, unless `task_started` gave it already. Claude streams
//!   no `stream_event` for a subagent in the recordings, so its text and
//!   thinking are taken from its whole `assistant` messages. Any parented
//!   `stream_event` is left out, so the text never shows twice. A
//!   subagent's tool calls and results never touch the main turn.
//! - `system`/`background_tasks_changed`: the whole list of open
//!   background tasks, subagents and shells alike, each time it changes.
//!   An empty list when the last one ends. Recorded from 2.1.332 in
//!   `fixtures/claude_background_shell.jsonl`.
//! - `system`/`init` again, with no turn open, after a background task
//!   ended: Claude started a turn by itself to take the task's result. In
//!   2.1.332 a turn's `result` arrives while its background subagents run
//!   on, and each one that ends brings such a follow-up turn.
//! - `rate_limit_event`: a limit changed during a turn. It names only one
//!   window, so it is a cue to ask `get_usage` again, not a source.
//!
//! A `can_use_tool` request for `Read`, `Glob` or `Grep` inside the
//! session's attachments folder is allowed without asking the user: the
//! user chose those files. See [`ClaudeProtocol::with_attachments_dir`].
//!
//! Steering: a `user` message sent mid-turn joins the running turn. Every
//! `user` message carries a `uuid`, and Claude reports its progress with
//! `{type:"command_lifecycle", command_uuid, state}`, where `state` is
//! `queued`, `started` or `completed`. Recorded from 2.1.332 in
//! `fixtures/claude_steer_*.jsonl`:
//! - Sent while Claude works, the message is `started` at the next step
//!   inside the same turn, and one `result` ends it.
//! - Sent while Claude writes its final reply, the turn ends with its own
//!   `result` while the message is still `queued`. Claude then reports it
//!   `started` and runs a follow-up turn, opened by an `init`, that ends
//!   with a second `result`. A steer `started` with no turn open is that
//!   follow-up turn's start.
//!
//! `--permission-prompts host` looks like the newer way to route prompts,
//! but with it 2.1.332 denied the tool without asking. `--permission-prompt-
//! tool stdio` is what sends `can_use_tool` to the host.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::events::{
    capped_detail, check_answers, question_answered, Answers, BackgroundTask, CompactTrigger, PermissionOption, Question, QuestionOption,
    SessionEvent, SubagentChange, SubagentStatus, SubagentUsage, ToolStatus, TurnStop,
};
#[cfg(test)]
use super::events::MAX_ACTION_CHARS;
use super::attachments::{self, Attachment};
use super::choice::ModelChoice;
use super::mode::PermissionMode;
use super::session::{AgentProtocol, Step};
use super::transcript::title_from;
use super::usage::{claude_context, claude_limits};
use super::AgentKind;

/// The arguments that start Claude Code in this protocol.
pub fn claude_args() -> Vec<String> {
    [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
        // Lets the user switch to Allow all mid-session. Without it Claude
        // refuses `set_permission_mode` to `bypassPermissions`. It does not
        // change the starting mode: `--permission-mode` always sets that.
        "--allow-dangerously-skip-permissions",
        // Load the user's settings and the project's own files, which is
        // where Automatic's sync writes skills, rules and MCP servers.
        "--setting-sources",
        "user,project,local",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

const ALLOW: &str = "allow";
const DENY: &str = "deny";
/// Sent to Claude on deny, and recognised in the tool result that follows so
/// the GUI can show "declined" rather than "failed".
const DENY_MESSAGE: &str = "User declined tool execution.";
/// The message that makes Claude Code compact the conversation.
const COMPACT_COMMAND: &str = "/compact";
/// The model name Claude Code gives a reply it wrote itself, such as the
/// error of a command. Such a reply is never streamed.
const SYNTHETIC_MODEL: &str = "<synthetic>";
/// The tool Claude uses to ask the user questions.
const ASK_TOOL: &str = "AskUserQuestion";

/// Claude Code protocol state. See the module docs.
#[derive(Default)]
pub struct ClaudeProtocol {
    next_request: u64,
    /// Tool input for each open permission request, by request id. An
    /// "allow" answer must send the input back as `updatedInput`.
    pending_permissions: HashMap<String, Value>,
    /// The questions in each open `AskUserQuestion` request, by request id.
    /// Their input is in `pending_permissions` too, so the paths that
    /// withdraw requests close questions as well.
    pending_questions: HashMap<String, Vec<Question>>,
    turn_active: bool,
    /// Claude repeats `system`/`init` at every turn; report it once.
    started: bool,
    /// The mode Claude last confirmed. Starts as the launch mode.
    mode: PermissionMode,
    /// Open `set_permission_mode` requests the user made, by request id.
    mode_requests: HashMap<String, PermissionMode>,
    /// The user's latest open request, by id. Only it shows what the user
    /// wants now: an older one was superseded.
    latest_request: Option<(String, PermissionMode)>,
    /// The model and effort Claude last confirmed. Starts as the launch
    /// choice.
    choice: ModelChoice,
    /// The model and effort last asked for. A new choice is compared with
    /// this, so a change made before Claude answers the last one still
    /// counts.
    requested_choice: ModelChoice,
    /// Open `set_model` and effort requests, by request id.
    choice_requests: HashMap<String, ChoicePart>,
    /// The open request that sets the launch effort. Only a failure is
    /// shown: the session already shows the effort as chosen.
    launch_effort_request: Option<String>,
    /// Open requests that switch back an Allow all the user did not choose.
    reverts: HashSet<String>,
    /// Claude is in Allow all without the user's choice. New turns wait.
    unchosen_allow_all: bool,
    /// Why the session must end, once it must.
    fatal: Option<String>,
    /// The open `get_usage` request, if any. One at a time is enough.
    usage_request: Option<String>,
    /// The open `get_context_usage` request, if any.
    context_request: Option<String>,
    /// This session's attachments folder. Reads inside it are allowed
    /// without asking. `None`: every request asks.
    attachments_dir: Option<PathBuf>,
    /// Task ids of the subagents Claude started. Other tasks, such as
    /// background shells, send the same `task_*` messages and are left out.
    subagents: HashSet<String>,
    /// Subagents whose reply came as a hand-back message. Their task
    /// notification then carries a note that the reply was delivered, not
    /// the reply, so it is not taken as the report.
    handed_back: HashSet<String>,
    /// The task id of each subagent, by the id of the `Agent` tool call
    /// that started it. That call's result names the model it ran on.
    subagent_tool_calls: HashMap<String, String>,
    /// The status each subagent was last reported with, by task id. See
    /// `subagent_results`.
    subagent_status: HashMap<String, SubagentStatus>,
    /// The task id of the subagent that made each tool call, by the call's
    /// id. A permission request names the call it is for.
    subagent_tool_uses: HashMap<String, String>,
    /// The task id of each subagent, by the `agent_id` its messages carry,
    /// in case the two ever differ.
    agent_tasks: HashMap<String, String>,
    /// The brief `task_started` gave each subagent, until the subagent's
    /// first `user` message repeats it. That copy is not shown again.
    start_briefs: HashMap<String, String>,
    /// The subagent that raised each open request, by request id. A turn's
    /// end leaves a running subagent's requests open, and the subagent's
    /// end withdraws them.
    request_subagents: HashMap<String, String>,
    /// A background task ended while no turn was running. Claude starts a
    /// turn by itself to take the result, and that turn opens with an
    /// `init`. An `init` without this is not taken as a turn start.
    follow_up_due: bool,
    /// The uuids of messages sent mid-turn that Claude has not started.
    /// One started after its turn ended opens a turn of its own.
    steers: HashSet<String>,
    /// The user asked for a compaction and its turn has not ended.
    compacting: bool,
    /// The last [`SessionEvent::CompactingChanged`] said a compaction is
    /// running, and nothing has ended it since. True for the user's
    /// compactions and for those Claude starts itself.
    compacting_reported: bool,
}

/// A `user` message carrying `text`, then one block per attached image.
/// `uuid` names it in Claude's `command_lifecycle` messages.
fn user_message(text: &str, attachments: &[Attachment], uuid: &str) -> Value {
    let mut content = vec![json!({ "type": "text", "text": attachments::text_with_paths(text, attachments) })];
    content.extend(attachments.iter().filter_map(|a| a.image.as_ref()).map(|image| {
        json!({
            "type": "image",
            "source": { "type": "base64", "media_type": image.media_type, "data": image.data },
        })
    }));
    json!({
        "type": "user",
        "message": { "role": "user", "content": content },
        "parent_tool_use_id": null,
        "uuid": uuid,
    })
}

/// `input` with `key` set to `path`. `None` when `path` is not UTF-8,
/// which JSON cannot carry as it is: the request then asks the user.
fn with_path(input: &Value, key: &str, path: &Path) -> Option<Value> {
    let mut updated = input.clone();
    updated[key] = json!(path.to_str()?);
    Some(updated)
}

/// One part of a model choice change, sent as its own request.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ChoicePart {
    Model(Option<String>),
    Effort(Option<String>),
}

impl ClaudeProtocol {
    /// A session in the default mode, Ask.
    pub fn new() -> Self {
        Self::default()
    }

    /// A session waiting to leave an Allow all it did not choose, so it
    /// refuses every message.
    #[cfg(test)]
    pub(super) fn leaving_allow_all() -> Self {
        Self { unchosen_allow_all: true, ..Self::default() }
    }

    /// A session launched with `--permission-mode` set to `mode`.
    pub fn with_mode(mode: PermissionMode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    /// A session launched with `--model` from `choice`. `start` sends its
    /// effort.
    pub fn with_choice(self, choice: ModelChoice) -> Self {
        Self {
            requested_choice: choice.clone(),
            choice,
            ..self
        }
    }

    /// A session whose attachments are copied into `dir`. Claude may then
    /// `Read`, `Glob` and `Grep` inside `dir` without asking the user, in
    /// every permission mode.
    pub fn with_attachments_dir(self, dir: PathBuf) -> Self {
        Self {
            attachments_dir: Some(dir),
            ..self
        }
    }

    /// The subagent change a `system`/`task_*` message reports. `None` for
    /// a task that is not a subagent, or a message with nothing to show.
    fn task_event(&mut self, message: &Value) -> Option<SessionEvent> {
        let task_id = str_at(message, "task_id")?.to_string();
        let subtype = str_at(message, "subtype")?;
        if subtype == "task_started" {
            if !is_subagent_task(message) {
                return None;
            }
            self.subagents.insert(task_id.clone());
        } else if !self.subagents.contains(&task_id) {
            return None;
        }
        let mut event = SubagentChange::new(task_id);
        match subtype {
            "task_started" => {
                event.tool_call_id = non_empty(message, "tool_use_id");
                event.title = non_empty(message, "description");
                event.agent_type = non_empty(message, "subagent_type");
                if let Some(tool_call_id) = &event.tool_call_id {
                    self.subagent_tool_calls.insert(tool_call_id.clone(), event.subagent_id.clone());
                }
            }
            // Its `description` says what the subagent does now.
            "task_progress" => {
                event.activity = non_empty(message, "description");
                event.usage = task_usage(message);
            }
            "task_updated" => event.status = task_status(message.pointer("/patch/status")?.as_str()?)?,
            "task_notification" => {
                event.status = task_status(str_at(message, "status")?)?;
                event.usage = task_usage(message);
                if !self.handed_back.contains(&event.subagent_id) {
                    event.report = non_empty(message, "summary");
                }
            }
            _ => return None,
        }
        Some(self.report_subagent(event))
    }

    /// The brief of a subagent a `task_started` message starts, as the first
    /// event of its own transcript. `None` for any other message, a task
    /// that is not a subagent, or a start with no brief.
    fn task_brief(&mut self, message: &Value) -> Option<SessionEvent> {
        if str_at(message, "subtype") != Some("task_started") {
            return None;
        }
        let task_id = str_at(message, "task_id").filter(|id| self.subagents.contains(*id))?;
        let text = non_empty(message, "prompt")?;
        self.start_briefs.insert(task_id.to_string(), text.clone());
        Some(SessionEvent::SubagentPrompt { subagent_id: task_id.to_string(), text })
    }

    /// The events after `events` for each subagent they report as ended:
    /// its open requests are withdrawn, since nothing will answer them
    /// now, and what was kept to tag its messages is dropped. Claude can
    /// resume a stopped subagent; its new messages are mapped again.
    fn subagents_ended(&mut self, events: &[SessionEvent]) -> Vec<SessionEvent> {
        let ended: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::SubagentUpdated { subagent_id, status, .. } if *status != SubagentStatus::Running => {
                    Some(subagent_id.clone())
                }
                _ => None,
            })
            .collect();
        let mut withdrawn = Vec::new();
        for task in ended {
            self.subagent_tool_uses.retain(|_, owner| *owner != task);
            self.agent_tasks.retain(|_, owner| *owner != task);
            self.start_briefs.remove(&task);
            let requests: Vec<String> =
                self.request_subagents.iter().filter(|(_, owner)| **owner == task).map(|(id, _)| id.clone()).collect();
            for request_id in requests {
                self.request_subagents.remove(&request_id);
                self.pending_questions.remove(&request_id);
                if self.pending_permissions.remove(&request_id).is_some() {
                    withdrawn.push(SessionEvent::PermissionResolved { request_id });
                }
            }
        }
        withdrawn
    }

    /// The task id of the subagent a message with a `parent_tool_use_id`
    /// comes from. `None` for a message of the main conversation, and for
    /// one whose subagent this session never saw start. A background
    /// subagent's messages may have no `agent_id`, so the `Agent` call the
    /// parent id names is tried first.
    fn message_subagent(&mut self, message: &Value) -> Option<String> {
        let parent = str_at(message, "parent_tool_use_id")?;
        let agent = str_at(message, "agent_id");
        let task = self
            .subagent_tool_calls
            .get(parent)
            .cloned()
            .or_else(|| agent.filter(|id| self.subagents.contains(*id)).map(str::to_string))?;
        if let Some(agent) = agent {
            self.agent_tasks.insert(agent.to_string(), task.clone());
        }
        Some(task)
    }

    /// The events of a subagent's own `assistant` or `user` message, tagged
    /// with its task id. Nothing here touches the main turn, its tool
    /// calls, subagent results or hand-backs.
    fn subagent_message(&mut self, task: &str, message: &Value) -> Vec<SessionEvent> {
        let tag = Some(task.to_string());
        match str_at(message, "type") {
            Some("assistant") => {
                let mut events = Vec::new();
                for block in content_blocks(message) {
                    match str_at(block, "type") {
                        Some("text") => events.extend(
                            non_empty(block, "text").map(|text| SessionEvent::MessageChunk { text, subagent_id: tag.clone() }),
                        ),
                        // A redacted block has a signature and no text.
                        Some("thinking") => events.extend(
                            non_empty(block, "thinking")
                                .map(|text| SessionEvent::ThoughtChunk { text, subagent_id: tag.clone() }),
                        ),
                        Some("tool_use") => {
                            if let Some(call) = tool_call(block, tag.clone()) {
                                if let Some(id) = str_at(block, "id") {
                                    self.subagent_tool_uses.insert(id.to_string(), task.to_string());
                                }
                                events.push(call);
                            }
                        }
                        _ => {}
                    }
                }
                events
            }
            Some("user") => {
                let mut events = Vec::new();
                // The first message repeats the brief `task_started` gave.
                // Any other text is a message the main agent sent it.
                if let Some(text) = user_text(message).filter(|t| !t.trim().is_empty()) {
                    if self.start_briefs.get(task) == Some(&text) {
                        self.start_briefs.remove(task);
                    } else {
                        events.push(SessionEvent::SubagentPrompt { subagent_id: task.to_string(), text });
                    }
                }
                events.extend(tool_results(message, tag));
                events
            }
            _ => Vec::new(),
        }
    }

    /// The subagent a `can_use_tool` request comes from, if any: the one
    /// its `agent_id` names, or else the one that made the tool call it is
    /// for. `agent_id` is looked for in the request and in the message
    /// around it.
    fn requesting_subagent(&self, message: &Value, request: &Value) -> Option<String> {
        let agent = str_at(request, "agent_id").or_else(|| str_at(message, "agent_id"));
        if let Some(agent) = agent {
            if self.subagents.contains(agent) {
                return Some(agent.to_string());
            }
            if let Some(task) = self.agent_tasks.get(agent) {
                return Some(task.clone());
            }
        }
        str_at(request, "tool_use_id").and_then(|id| self.subagent_tool_uses.get(id)).cloned()
    }

    /// The event for a subagent change. Remembers the status it reports, so
    /// a later update that only adds a model or totals can repeat it.
    fn report_subagent(&mut self, change: SubagentChange) -> SessionEvent {
        self.subagent_status.insert(change.subagent_id.clone(), change.status);
        change.into_event()
    }

    /// The model and totals of a subagent whose `Agent` tool result is in a
    /// `user` message. Only a result with `resolvedModel` counts, so a result
    /// without it adds no update.
    ///
    /// The update repeats the subagent's last known status. A model-only
    /// update that said `running` would restart a finished subagent: the
    /// GUI reads a running status on a stopped entry as a resume.
    fn subagent_results(&mut self, message: &Value) -> Vec<SessionEvent> {
        if message.get("parent_tool_use_id").is_some_and(|v| !v.is_null()) {
            return Vec::new();
        }
        let Some(result) = message.get("tool_use_result") else {
            return Vec::new();
        };
        let Some(model) = non_empty(result, "resolvedModel") else {
            return Vec::new();
        };
        // `tool_use_result` belongs to the message, not to one block. With
        // two or more results in one message, nothing says which one the
        // model and totals belong to, so the update is skipped. That holds
        // even when only one result is a known subagent's: the other may be
        // an `Agent` call whose `task_started` this session never mapped.
        let results: Vec<&Value> =
            content_blocks(message).filter(|block| str_at(block, "type") == Some("tool_result")).collect();
        let [block] = results.as_slice() else {
            return Vec::new();
        };
        let Some(task_id) = str_at(block, "tool_use_id").and_then(|id| self.subagent_tool_calls.get(id)).cloned()
        else {
            return Vec::new();
        };
        let status = self.subagent_status.get(&task_id).copied().unwrap_or(SubagentStatus::Running);
        let mut change = SubagentChange::new(task_id);
        change.status = status;
        change.model = Some(model);
        change.usage = usage_from(result, "totalTokens", "totalToolUseCount");
        vec![self.report_subagent(change)]
    }

    /// The events of a `user` message: its tool results, and a subagent's
    /// reply when the message is a hand-back.
    fn user_events(&mut self, message: &Value) -> Vec<SessionEvent> {
        let mut events = tool_results(message, None);
        events.extend(self.subagent_results(message));
        events.extend(self.hand_back(message));
        events
    }

    /// The reply a hand-back message carries, as the subagent's report. `None`
    /// for any other message, and for a subagent this session did not start.
    fn hand_back(&mut self, message: &Value) -> Option<SessionEvent> {
        let (id, report) = parse_hand_back(&user_text(message)?)?;
        if !self.subagents.contains(&id) {
            return None;
        }
        self.handed_back.insert(id.clone());
        let mut event = SubagentChange::new(id);
        event.report = Some(report);
        event.status = SubagentStatus::Completed;
        Some(self.report_subagent(event))
    }

    /// The input to allow without asking, when a `tool_name` request with
    /// `input` only reads inside the attachments folder. The path in it is
    /// replaced with the resolved path that was checked, so Claude reads
    /// exactly that file. `None`: ask the user. Checks the file system.
    fn attachment_read_input(&self, tool: &str, input: &Value) -> Option<Value> {
        let dir = self.attachments_dir.as_ref()?;
        let key = match tool {
            "Read" => "file_path",
            // Without a path, Glob and Grep search the project folder.
            "Glob" | "Grep" => "path",
            _ => return None,
        };
        let pattern_ok = match tool {
            "Glob" => str_at(input, "pattern").is_some_and(attachments::is_contained_pattern),
            "Grep" => str_at(input, "glob").is_none_or(attachments::is_contained_pattern),
            _ => true,
        };
        if !pattern_ok {
            return None;
        }
        let resolved = attachments::resolve_inside(dir, Path::new(str_at(input, key)?))?;
        with_path(input, key, &resolved)
    }

    /// The answer to a `set_model` or effort request. On success the part
    /// becomes the session's; on failure the request is forgotten.
    fn on_choice_response(&mut self, part: ChoicePart, response: &Value) -> Step {
        let ok = str_at(response, "subtype") == Some("success");
        let what = match (&part, ok) {
            (ChoicePart::Model(model), true) => {
                self.choice.model = model.clone();
                None
            }
            (ChoicePart::Effort(effort), true) => {
                self.choice.effort = effort.clone();
                None
            }
            (ChoicePart::Model(_), false) => {
                self.requested_choice.model = self.choice.model.clone();
                Some("model")
            }
            (ChoicePart::Effort(_), false) => {
                self.requested_choice.effort = self.choice.effort.clone();
                Some("effort")
            }
        };
        if let Some(what) = what {
            let reason = str_at(response, "error").unwrap_or("no reason given");
            return Step::event(SessionEvent::Error {
                message: format!("Claude Code did not change the {}: {}", what, reason),
            });
        }
        Step::event(SessionEvent::ChoiceChanged {
            model: self.choice.model.clone(),
            effort: self.choice.effort.clone(),
            next_turn: false,
        })
    }

    /// A control request and its id.
    fn control_request(&mut self, request: Value) -> (String, Value) {
        self.next_request += 1;
        let id = format!("automatic-{}", self.next_request);
        let message = json!({ "type": "control_request", "request_id": id, "request": request });
        (id, message)
    }

    /// A `set_permission_mode` request and its id.
    fn mode_request(&mut self, mode: PermissionMode) -> (String, Value) {
        self.control_request(json!({ "subtype": "set_permission_mode", "mode": mode.claude() }))
    }

    /// Record a mode Claude reported. Returns the event when it changed.
    ///
    /// Allow all must come from the user. Claude can change mode on its
    /// own, so an Allow all the user did not ask for is never reported as
    /// the session's mode, which keeps it out of the record and so out of a
    /// resume. Automatic stops the running turn, holds new ones, and asks
    /// Claude to switch back. If Claude will not, the session ends.
    /// `answers_allow_all`: this report answers the user's request for it.
    fn mode_reported(&mut self, name: &str, answers_allow_all: bool) -> Step {
        // A mode Automatic does not offer, such as `dontAsk`, is not shown.
        let Some(mode) = PermissionMode::from_claude(name) else {
            return Step::default();
        };
        if mode == PermissionMode::AllowAll && self.mode != PermissionMode::AllowAll {
            let chosen = answers_allow_all
                || matches!(self.latest_request, Some((_, PermissionMode::AllowAll)));
            if !chosen {
                return self.switch_back();
            }
        }
        if mode != PermissionMode::AllowAll {
            self.unchosen_allow_all = false;
        }
        if mode == self.mode {
            return Step::default();
        }
        self.mode = mode;
        Step::event(SessionEvent::ModeChanged { mode, next_turn: false })
    }

    /// Claude entered Allow all without the user's choice: stop the turn
    /// and ask for the last mode back. Once is enough while it is pending.
    fn switch_back(&mut self) -> Step {
        if self.unchosen_allow_all {
            return Step::default();
        }
        self.unchosen_allow_all = true;
        let back = self.mode;
        let mut step = self.cancel();
        let (id, message) = self.mode_request(back);
        self.reverts.insert(id);
        step.send.push(message);
        step.events.push(SessionEvent::Error {
            message: format!(
                "Claude Code switched to Allow all without your choice. Automatic stopped the turn and is switching it back to {}.",
                back.label()
            ),
        });
        step
    }

    /// The answer to a switch back. Anything but a confirmed safe mode
    /// ends the session.
    fn on_revert_response(&mut self, response: &Value) -> Step {
        let reported = response.pointer("/response/mode").and_then(Value::as_str);
        let safe = str_at(response, "subtype") == Some("success")
            && reported.and_then(PermissionMode::from_claude) != Some(PermissionMode::AllowAll);
        if !safe {
            self.fatal = Some(
                "Claude Code switched to Allow all without your choice and did not switch back, so Automatic ended the session."
                    .into(),
            );
            return Step::default();
        }
        // No mode in the reply: the one asked for, the last known mode.
        self.mode_reported(reported.unwrap_or(self.mode.claude()), false)
    }

    /// The answer to a request Automatic sent, or `None` when the response
    /// answers some other request.
    fn on_control_response(&mut self, message: &Value) -> Option<Step> {
        let response = message.get("response")?;
        let id = str_at(response, "request_id")?;
        if let Some(step) = self.on_usage_response(id, response) {
            return Some(step);
        }
        if self.reverts.remove(id) {
            return Some(self.on_revert_response(response));
        }
        if let Some(part) = self.choice_requests.remove(id) {
            return Some(self.on_choice_response(part, response));
        }
        if self.launch_effort_request.as_deref() == Some(id) {
            self.launch_effort_request = None;
            if str_at(response, "subtype") == Some("success") {
                return Some(Step::default());
            }
            // Claude runs at its own default, so the choice shows that.
            self.choice.effort = None;
            self.requested_choice.effort = None;
            let reason = str_at(response, "error").unwrap_or("no reason given");
            return Some(Step {
                events: vec![
                    SessionEvent::Error { message: format!("Claude Code did not take the chosen effort: {}", reason) },
                    SessionEvent::ChoiceChanged { model: self.choice.model.clone(), effort: None, next_turn: false },
                ],
                send: Vec::new(),
            });
        }
        let requested = self.mode_requests.remove(id)?;
        if self.latest_request.as_ref().is_some_and(|(latest, _)| latest == id) {
            self.latest_request = None;
        }
        if str_at(response, "subtype") == Some("success") {
            let reported = response.pointer("/response/mode").and_then(Value::as_str);
            let asked_allow_all = requested == PermissionMode::AllowAll;
            return Some(self.mode_reported(reported.unwrap_or(requested.claude()), asked_allow_all));
        }
        let reason = str_at(response, "error").unwrap_or("no reason given");
        Some(Step::event(SessionEvent::Error {
            message: format!("Claude Code did not change the permission mode: {}", reason),
        }))
    }

    /// Requests for the plan limits and, when `with_context`, the context
    /// use. A request already open is not repeated.
    fn usage_requests(&mut self, with_context: bool) -> Vec<Value> {
        let mut send = Vec::new();
        if self.usage_request.is_none() {
            let (id, message) = self.control_request(json!({ "subtype": "get_usage" }));
            self.usage_request = Some(id);
            send.push(message);
        }
        if with_context && self.context_request.is_none() {
            let (id, message) = self.control_request(json!({ "subtype": "get_context_usage" }));
            self.context_request = Some(id);
            send.push(message);
        }
        send
    }

    /// The answer to a usage request, or `None` when the response answers
    /// some other request. A failed or unreadable answer emits nothing:
    /// usage is extra, and the requests are undocumented.
    fn on_usage_response(&mut self, id: &str, response: &Value) -> Option<Step> {
        let is_usage = self.usage_request.as_deref() == Some(id);
        let is_context = self.context_request.as_deref() == Some(id);
        if !is_usage && !is_context {
            return None;
        }
        let ok = str_at(response, "subtype") == Some("success");
        let body = response.get("response").unwrap_or(&Value::Null);
        let event = if is_usage {
            self.usage_request = None;
            ok.then(|| claude_limits(body)).flatten().map(|(plan, limits)| SessionEvent::UsageUpdated {
                plan,
                limits: Some(limits),
                context: None,
            })
        } else {
            self.context_request = None;
            ok.then(|| claude_context(body)).flatten().map(|context| SessionEvent::UsageUpdated {
                plan: None,
                limits: None,
                context: Some(context),
            })
        };
        Some(event.map(Step::event).unwrap_or_default())
    }

    /// Withdraw the open requests at the end of a turn. A request from a
    /// subagent that still runs stays open: a background subagent runs on
    /// after the turn, and Claude still waits for the answer. Nothing in
    /// the recordings shows Claude cancelling it then.
    fn resolve_turn_permissions(&mut self) -> Vec<SessionEvent> {
        let ending: Vec<String> = self
            .pending_permissions
            .keys()
            .filter(|id| !self.request_subagents.get(*id).is_some_and(|task| self.subagent_running(task)))
            .cloned()
            .collect();
        ending
            .into_iter()
            .map(|request_id| {
                self.pending_permissions.remove(&request_id);
                self.pending_questions.remove(&request_id);
                self.request_subagents.remove(&request_id);
                SessionEvent::PermissionResolved { request_id }
            })
            .collect()
    }

    /// Whether subagent `task` was last reported running.
    fn subagent_running(&self, task: &str) -> bool {
        self.subagent_status.get(task) == Some(&SubagentStatus::Running)
    }
}

impl AgentProtocol for ClaudeProtocol {
    fn start(&mut self) -> Step {
        let mut step = Step::send(self.control_request(json!({ "subtype": "initialize" })).1);
        if let Some(effort) = self.choice.effort.clone() {
            let (id, message) = self.control_request(json!({
                "subtype": "apply_flag_settings",
                "settings": { "effortLevel": effort },
            }));
            self.launch_effort_request = Some(id);
            step.send.push(message);
        }
        step.send.extend(self.usage_requests(true));
        step
    }

    fn prompt(&mut self, text: &str, attachments: &[Attachment]) -> Result<Step, String> {
        // Files alone are a message: the agent gets their paths and images.
        if text.trim().is_empty() && attachments.is_empty() {
            return Err("The message is empty".into());
        }
        if self.unchosen_allow_all {
            return Err("Wait until Claude Code has left Allow all".into());
        }
        let uuid = uuid::Uuid::new_v4().to_string();
        let message = user_message(text, attachments, &uuid);
        // A message sent mid-turn steers it. See the module docs.
        if self.turn_active {
            self.steers.insert(uuid);
            return Ok(Step::send(message));
        }
        // The user's turn opens with an `init` of its own. Clearing the
        // flag keeps a stale one from turning a later `init` into a turn
        // that never ends.
        self.follow_up_due = false;
        self.turn_active = true;
        // `/compact` with instructions for the summary comes as a message.
        self.compacting = is_compact_command(text);
        let mut events = vec![SessionEvent::TurnStarted];
        if self.compacting {
            events.extend(self.report_compacting(true));
        }
        Ok(Step {
            events,
            send: vec![message],
        })
    }

    fn cancel(&mut self) -> Step {
        if !self.turn_active {
            return Step::default();
        }
        Step::send(self.control_request(json!({ "subtype": "interrupt" })).1)
    }

    /// Claude changes mode at once, even mid-turn. The change is reported
    /// when Claude confirms it.
    fn set_mode(&mut self, mode: PermissionMode) -> Step {
        if let Err(message) = mode.check(AgentKind::Claude) {
            return Step::event(SessionEvent::Error { message });
        }
        let (id, message) = self.mode_request(mode);
        self.mode_requests.insert(id.clone(), mode);
        self.latest_request = Some((id, mode));
        Step::send(message)
    }

    /// Sends one request for each part that changed. Claude applies both
    /// at once, even mid-turn, and each is reported when Claude confirms it.
    fn set_choice(&mut self, choice: ModelChoice) -> Result<Step, String> {
        choice.check(AgentKind::Claude)?;
        let mut send = Vec::new();
        if choice.model != self.requested_choice.model {
            let (id, message) = self.control_request(json!({ "subtype": "set_model", "model": choice.model }));
            self.choice_requests.insert(id, ChoicePart::Model(choice.model.clone()));
            send.push(message);
        }
        if choice.effort != self.requested_choice.effort {
            let (id, message) = self.control_request(json!({
                "subtype": "apply_flag_settings",
                "settings": { "effortLevel": choice.effort },
            }));
            self.choice_requests.insert(id, ChoicePart::Effort(choice.effort.clone()));
            send.push(message);
        }
        self.requested_choice = choice;
        Ok(Step { events: Vec::new(), send })
    }

    fn compact(&mut self) -> Result<Step, String> {
        if self.turn_active {
            return Err("Wait until the turn ends to compact the conversation".into());
        }
        if self.unchosen_allow_all {
            return Err("Wait until Claude Code has left Allow all".into());
        }
        // Claude Code runs its own `/compact` command when a message is
        // exactly that. It reports the result as a `compact_boundary`.
        let uuid = uuid::Uuid::new_v4().to_string();
        self.follow_up_due = false;
        self.turn_active = true;
        self.compacting = true;
        let mut events = vec![SessionEvent::TurnStarted];
        events.extend(self.report_compacting(true));
        Ok(Step {
            events,
            send: vec![user_message(COMPACT_COMMAND, &[], &uuid)],
        })
    }

    fn take_fatal(&mut self) -> Option<String> {
        self.fatal.take()
    }

    fn respond_permission(&mut self, request_id: &str, option_id: &str) -> Result<Step, String> {
        if self.pending_questions.contains_key(request_id) {
            return Err("This request is a question. Answer it or skip it.".into());
        }
        let input = self
            .pending_permissions
            .remove(request_id)
            .ok_or_else(|| format!("No open permission request '{}'", request_id))?;
        let response = match option_id {
            ALLOW => json!({ "behavior": "allow", "updatedInput": input }),
            DENY => json!({ "behavior": "deny", "message": DENY_MESSAGE }),
            other => {
                // Put it back: an unknown option must not close the request.
                self.pending_permissions.insert(request_id.to_string(), input);
                return Err(format!("Unknown permission option '{}'", other));
            }
        };
        self.request_subagents.remove(request_id);
        Ok(Step {
            events: vec![SessionEvent::PermissionResolved {
                request_id: request_id.to_string(),
            }],
            send: vec![json!({
                "type": "control_response",
                "response": { "subtype": "success", "request_id": request_id, "response": response },
            })],
        })
    }

    fn answer_question(&mut self, request_id: &str, answers: Option<Answers>) -> Result<Step, String> {
        let questions = self
            .pending_questions
            .get(request_id)
            .ok_or_else(|| format!("No open question '{}'", request_id))?;
        let response = match &answers {
            Some(answers) => {
                check_answers(questions, answers)?;
                let input = &self.pending_permissions[request_id];
                json!({ "behavior": "allow", "updatedInput": with_answers(input, questions, answers) })
            }
            None => json!({ "behavior": "deny", "message": DENY_MESSAGE }),
        };
        let answered = question_answered(request_id, questions, answers.as_ref());
        self.pending_questions.remove(request_id);
        self.pending_permissions.remove(request_id);
        self.request_subagents.remove(request_id);
        Ok(Step {
            events: vec![
                answered,
                SessionEvent::PermissionResolved {
                    request_id: request_id.to_string(),
                },
            ],
            send: vec![json!({
                "type": "control_response",
                "response": { "subtype": "success", "request_id": request_id, "response": response },
            })],
        })
    }

    fn on_message(&mut self, message: &Value) -> Step {
        match str_at(message, "type") {
            Some("system") if str_at(message, "subtype").is_some_and(|s| s.starts_with("task_")) => {
                // Every kind of task wakes Claude when it ends, shells too.
                if str_at(message, "subtype") == Some("task_notification") && !self.turn_active {
                    self.follow_up_due = true;
                }
                let mut events: Vec<SessionEvent> = self.task_event(message).into_iter().collect();
                events.extend(self.task_brief(message));
                let withdrawn = self.subagents_ended(&events);
                events.extend(withdrawn);
                Step { events, send: Vec::new() }
            }
            Some("system") if str_at(message, "subtype") == Some("background_tasks_changed") => {
                background_tasks_event(message).map(Step::event).unwrap_or_default()
            }
            Some("system") if matches!(str_at(message, "subtype"), Some("init" | "status")) => {
                let mut events = Vec::new();
                if str_at(message, "subtype") == Some("init") && !self.started {
                    self.started = true;
                    events.push(SessionEvent::Started {
                        agent_session_id: str_at(message, "session_id").unwrap_or_default().to_string(),
                        model: str_at(message, "model").map(str::to_string),
                    });
                } else if str_at(message, "subtype") == Some("init") && self.follow_up_due && !self.turn_active {
                    // A turn Claude started by itself. Tracking it lets the
                    // user stop it, and keeps a message from being sent
                    // into it.
                    self.follow_up_due = false;
                    self.turn_active = true;
                    events.push(SessionEvent::TurnStarted);
                }
                // Claude names what it is doing in `status`, and sends null
                // when that is over. A mode change has no `status` at all.
                if str_at(message, "subtype") == Some("status") {
                    if let Some(status) = message.get("status") {
                        events.extend(self.report_compacting(status.as_str() == Some("compacting")));
                    }
                }
                let mut step = Step {
                    events,
                    send: Vec::new(),
                };
                if let Some(name) = str_at(message, "permissionMode") {
                    let reported = self.mode_reported(name, false);
                    step.events.extend(reported.events);
                    step.send.extend(reported.send);
                }
                step
            }
            Some("control_response") => self.on_control_response(message).unwrap_or_default(),
            Some("command_lifecycle") => self.steer_progress(message),
            Some("stream_event") => Step {
                events: stream_events(message),
                send: Vec::new(),
            },
            Some("system") if str_at(message, "subtype") == Some("compact_boundary") => {
                self.compacting_reported = false;
                // A compaction can come mid-turn, long before the `result`
                // that asks for usage, so the old context use would stay up.
                Step {
                    events: vec![compacted(message)],
                    send: self.usage_requests(true),
                }
            }
            // A subagent's own message. One whose subagent this session
            // never saw start is left out, as all were before.
            Some("assistant" | "user") if message.get("parent_tool_use_id").is_some_and(|v| !v.is_null()) => {
                let events = match self.message_subagent(message) {
                    Some(task) => self.subagent_message(&task, message),
                    None => Vec::new(),
                };
                Step { events, send: Vec::new() }
            }
            Some("assistant") if self.compacting && message.pointer("/message/model").and_then(Value::as_str) == Some(SYNTHETIC_MODEL) => {
                // A compaction that failed, such as one with nothing to
                // compact, says why in a reply of its own.
                let text = assistant_text(message);
                let message = if text.is_empty() { "Claude Code could not compact the conversation".into() } else { text };
                Step::event(SessionEvent::Error { message })
            }
            Some("assistant") => Step {
                events: tool_calls(message, None),
                send: Vec::new(),
            },
            Some("user") => {
                let mut events = self.user_events(message);
                let withdrawn = self.subagents_ended(&events);
                events.extend(withdrawn);
                Step { events, send: Vec::new() }
            }
            Some("control_request") => self.on_control_request(message),
            // Claude withdrew a permission request, for example because the
            // turn was interrupted while the request was open.
            Some("control_cancel_request") => match str_at(message, "request_id") {
                Some(id) if self.pending_permissions.remove(id).is_some() => {
                    self.pending_questions.remove(id);
                    self.request_subagents.remove(id);
                    Step::event(SessionEvent::PermissionResolved { request_id: id.to_string() })
                }
                _ => Step::default(),
            },
            Some("result") => {
                self.turn_active = false;
                self.compacting = false;
                self.compacting_reported = false;
                let mut events = self.resolve_turn_permissions();
                events.push(turn_ended(message));
                Step {
                    events,
                    send: self.usage_requests(true),
                }
            }
            Some("rate_limit_event") => Step {
                events: Vec::new(),
                send: self.usage_requests(false),
            },
            // Other system messages and anything newer carry nothing the
            // GUI shows yet.
            _ => Step::default(),
        }
    }
}

impl ClaudeProtocol {
    /// Record whether a compaction is running. Returns the event to report,
    /// or None when that is what was last reported.
    fn report_compacting(&mut self, active: bool) -> Option<SessionEvent> {
        let changed = self.compacting_reported != active;
        self.compacting_reported = active;
        changed.then_some(SessionEvent::CompactingChanged { active })
    }

    /// A `command_lifecycle` message about one of the user's messages.
    /// A steer Claude starts after its turn ended begins a follow-up turn,
    /// which ends with a `result` of its own. Any state past `queued`
    /// means Claude has taken the steer.
    fn steer_progress(&mut self, message: &Value) -> Step {
        let (Some(uuid), Some(state)) = (str_at(message, "command_uuid"), str_at(message, "state")) else {
            return Step::default();
        };
        if state == "queued" || !self.steers.remove(uuid) {
            return Step::default();
        }
        if state != "started" || self.turn_active {
            return Step::default();
        }
        self.follow_up_due = false;
        self.turn_active = true;
        Step::event(SessionEvent::TurnStarted)
    }

    fn on_control_request(&mut self, message: &Value) -> Step {
        let request_id = str_at(message, "request_id").unwrap_or_default().to_string();
        let request = message.get("request").unwrap_or(&Value::Null);
        match str_at(request, "subtype") {
            Some("can_use_tool") if !request_id.is_empty() => {
                let subagent_id = self.requesting_subagent(message, request);
                if let Some(task) = &subagent_id {
                    self.request_subagents.insert(request_id.clone(), task.clone());
                }
                let tool = str_at(request, "tool_name").unwrap_or("a tool");
                let input = request.get("input").cloned().unwrap_or_else(|| json!({}));
                if tool == ASK_TOOL {
                    if let Some(questions) = parse_questions(&input) {
                        self.pending_questions.insert(request_id.clone(), questions.clone());
                        self.pending_permissions.insert(request_id.clone(), input);
                        return Step::event(SessionEvent::QuestionAsked {
                            request_id,
                            questions,
                            answer_as_message: false,
                            subagent_id,
                        });
                    }
                    // An input this code cannot read falls through to an
                    // ordinary permission card, which shows the raw input.
                }
                // The user chose the attached files, so reading them needs
                // no second yes.
                if let Some(updated) = self.attachment_read_input(tool, &input) {
                    return Step::send(json!({
                        "type": "control_response",
                        "response": { "subtype": "success", "request_id": request_id,
                                      "response": { "behavior": "allow", "updatedInput": updated } },
                    }));
                }
                // The detail comes from the input Claude will run with. The
                // description is the model's own words, so it is only the
                // reason, never a stand-in for the action.
                let (detail, complete) = capped_detail(describe_action(&input));
                let reason = str_at(request, "description")
                    .or_else(|| str_at(&input, "description"))
                    .map(str::to_string);
                self.pending_permissions.insert(request_id.clone(), input);
                Step::event(SessionEvent::PermissionRequested {
                    request_id,
                    title: format!("Allow {}?", tool),
                    detail,
                    reason,
                    options: vec![
                        PermissionOption::new(ALLOW, "Allow", true),
                        PermissionOption::new(DENY, "Deny", false),
                    ],
                    complete,
                    subagent_id,
                })
            }
            // A request this code does not handle must still get an answer,
            // or the CLI waits for ever.
            _ => Step::send(json!({
                "type": "control_response",
                "response": {
                    "subtype": "error",
                    "request_id": request_id,
                    "error": "Automatic does not support this request",
                },
            })),
        }
    }
}

fn stream_events(message: &Value) -> Vec<SessionEvent> {
    // Subagent output carries a parent tool use id. A subagent's text is
    // taken from its whole `assistant` messages, so a streamed copy would
    // show it twice. See the module docs.
    if message.get("parent_tool_use_id").is_some_and(|v| !v.is_null()) {
        return Vec::new();
    }
    let Some(event) = message.get("event") else {
        return Vec::new();
    };
    if str_at(event, "type") != Some("content_block_delta") {
        return Vec::new();
    }
    let delta = event.get("delta").unwrap_or(&Value::Null);
    match str_at(delta, "type") {
        Some("text_delta") => non_empty(delta, "text")
            .map(|text| vec![SessionEvent::MessageChunk { text, subagent_id: None }])
            .unwrap_or_default(),
        Some("thinking_delta") => non_empty(delta, "thinking")
            .map(|text| vec![SessionEvent::ThoughtChunk { text, subagent_id: None }])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Whether a task in a `task_started` message or a
/// `background_tasks_changed` list is a subagent, not a shell or other task.
fn is_subagent_task(task: &Value) -> bool {
    task.get("subagent_type").is_some_and(Value::is_string)
        || str_at(task, "task_type").is_some_and(|t| t.ends_with("agent"))
}

/// The background tasks that are not subagents, from a
/// `background_tasks_changed` message. Claude sends the whole list each
/// time it changes, and an empty list when the last task ends. Subagents
/// are tracked by their own `task_*` messages. `None` when the message has
/// no list.
fn background_tasks_event(message: &Value) -> Option<SessionEvent> {
    let tasks = message.get("tasks")?.as_array()?;
    let text = |task: &Value, key: &str| str_at(task, key).unwrap_or_default().to_string();
    let tasks: Vec<BackgroundTask> = tasks
        .iter()
        .filter(|task| !is_subagent_task(task))
        .map(|task| BackgroundTask {
            id: text(task, "task_id"),
            // One short line: each change saves the whole list again.
            description: title_from(&text(task, "description")).unwrap_or_default(),
        })
        .collect();
    Some(SessionEvent::BackgroundTasksChanged { count: tasks.len(), tasks })
}

/// A subagent status from a `task_updated` patch or `task_notification`.
/// `None` for a status this code does not know.
fn task_status(status: &str) -> Option<SubagentStatus> {
    match status {
        "pending" | "running" => Some(SubagentStatus::Running),
        "completed" => Some(SubagentStatus::Completed),
        "failed" => Some(SubagentStatus::Failed),
        "killed" | "stopped" | "cancelled" => Some(SubagentStatus::Stopped),
        _ => None,
    }
}

/// The running totals in a `task_progress` or `task_notification` message.
/// `None` when it has no `usage`, or its counts are not whole numbers. The
/// rest of the message still counts.
fn task_usage(message: &Value) -> Option<SubagentUsage> {
    message.get("usage").and_then(|usage| usage_from(usage, "total_tokens", "tool_uses"))
}

/// Running totals read from `value`, under the keys `tokens` and `tool_uses`.
/// Both must be whole numbers. A partial block is not taken as zero.
fn usage_from(value: &Value, tokens: &str, tool_uses: &str) -> Option<SubagentUsage> {
    Some(SubagentUsage {
        total_tokens: value.get(tokens)?.as_u64()?,
        tool_uses: value.get(tool_uses)?.as_u64()?,
    })
}

/// The tool calls in an `assistant` message, tagged with `subagent_id`.
/// The caller decides whose message it is.
fn tool_calls(message: &Value, subagent_id: Option<String>) -> Vec<SessionEvent> {
    content_blocks(message)
        .filter(|block| str_at(block, "type") == Some("tool_use"))
        .filter_map(|block| tool_call(block, subagent_id.clone()))
        .collect()
}

/// The [`SessionEvent::ToolCall`] for one `tool_use` block. `None` for a
/// block with no id.
fn tool_call(block: &Value, subagent_id: Option<String>) -> Option<SessionEvent> {
    let id = str_at(block, "id")?;
    let name = str_at(block, "name").unwrap_or("tool");
    let input = block.get("input").unwrap_or(&Value::Null);
    Some(SessionEvent::ToolCall {
        tool_call_id: id.to_string(),
        name: name.to_string(),
        title: summarise_input(input),
        subagent_id,
    })
}

/// The tool results in a `user` message, tagged with `subagent_id`. The
/// caller decides whose message it is.
fn tool_results(message: &Value, subagent_id: Option<String>) -> Vec<SessionEvent> {
    content_blocks(message)
        .filter(|block| str_at(block, "type") == Some("tool_result"))
        .filter_map(|block| {
            let id = str_at(block, "tool_use_id")?;
            let output = result_text(block.get("content").unwrap_or(&Value::Null));
            let failed = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            let status = if !failed {
                ToolStatus::Completed
            } else if output == DENY_MESSAGE {
                ToolStatus::Declined
            } else {
                ToolStatus::Failed
            };
            Some(SessionEvent::ToolCallUpdate {
                tool_call_id: id.to_string(),
                status,
                output,
                subagent_id: subagent_id.clone(),
            })
        })
        .collect()
}

const HAND_BACK_HEADER: &str = "Another Claude session sent a message:";
const HAND_BACK_MARK: &str = "[Subagent hand-back]";
const AGENT_OPEN: &str = "<agent-message from=\"";
const REPORT_START: &str = "The report follows:\n";
const AGENT_CLOSE: &str = "\n</agent-message>";

/// The text of a `user` message: its content, or its text blocks joined.
fn user_text(message: &Value) -> Option<String> {
    match message.pointer("/message/content")? {
        Value::String(text) => Some(text.clone()),
        Value::Array(blocks) => Some(
            blocks
                .iter()
                .filter(|block| str_at(block, "type") == Some("text"))
                .filter_map(|block| str_at(block, "text"))
                .collect(),
        ),
        _ => None,
    }
}

/// The subagent that sent a hand-back, and its report. The harness indents
/// every line of the report by two spaces, so a line at column zero cannot
/// be part of it. Only the form Claude 2.1.x writes is read. Any other text
/// is not a hand-back, and the notification's note stays the only text.
fn parse_hand_back(text: &str) -> Option<(String, String)> {
    if !text.starts_with(HAND_BACK_HEADER) || !text.contains(HAND_BACK_MARK) {
        return None;
    }
    let open = text.find(AGENT_OPEN)? + AGENT_OPEN.len();
    let id = &text[open..open + text[open..].find('"')?];
    let start = text.find(REPORT_START)? + REPORT_START.len();
    let end = start + text[start..].find(AGENT_CLOSE)?;
    let report = text[start..end]
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    Some((id.to_string(), report))
}

/// Whether `text` runs Claude Code's `/compact`, with or without
/// instructions after it.
fn is_compact_command(text: &str) -> bool {
    text.trim_start()
        .strip_prefix(COMPACT_COMMAND)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// The [`SessionEvent::Compacted`] a `compact_boundary` message reports.
/// Claude sends one for the user's `/compact` and for its own.
fn compacted(message: &Value) -> SessionEvent {
    let metadata = message.get("compact_metadata").unwrap_or(&Value::Null);
    let trigger = match str_at(metadata, "trigger") {
        Some("auto") => CompactTrigger::Auto,
        _ => CompactTrigger::Manual,
    };
    SessionEvent::Compacted {
        trigger,
        tokens_before: metadata.get("pre_tokens").and_then(Value::as_u64),
        tokens_after: metadata.get("post_tokens").and_then(Value::as_u64),
    }
}

/// The text blocks of an `assistant` message, joined.
fn assistant_text(message: &Value) -> String {
    content_blocks(message)
        .filter(|block| str_at(block, "type") == Some("text"))
        .filter_map(|block| str_at(block, "text"))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn turn_ended(message: &Value) -> SessionEvent {
    let is_error = message.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    let terminal = str_at(message, "terminal_reason");
    let stop = if terminal.is_some_and(|r| r.starts_with("aborted")) {
        TurnStop::Cancelled
    } else if is_error {
        TurnStop::Failed
    } else {
        TurnStop::Completed
    };
    let message = match stop {
        TurnStop::Failed => Some(
            str_at(message, "result")
                .map(str::to_string)
                .unwrap_or_else(|| format!("The turn failed ({})", str_at(message, "subtype").unwrap_or("unknown"))),
        ),
        _ => None,
    };
    SessionEvent::TurnEnded { stop, message }
}

fn content_blocks(message: &Value) -> impl Iterator<Item = &Value> {
    message
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// A tool result's text. Content is a string or a list of text blocks.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| str_at(b, "text"))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What a tool call will do, from its input alone: the command, or the
/// target and the content written there, or else the whole input. Every
/// input field the summary does not show is listed after it, so a flag
/// such as `dangerouslyDisableSandbox` or a `MultiEdit`'s `edits` is never
/// hidden. `description` is left out: it is the model's own words, shown
/// as the reason.
/// The questions in an `AskUserQuestion` input, or `None` when it has none
/// this code can read. Each question's id is its position.
fn parse_questions(input: &Value) -> Option<Vec<Question>> {
    let questions: Vec<Question> = input
        .get("questions")?
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(i, q)| {
            let question = str_at(q, "question")?.to_string();
            let options = q
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|o| {
                            Some(QuestionOption {
                                label: str_at(o, "label")?.to_string(),
                                description: str_at(o, "description").map(str::to_string),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(Question {
                id: i.to_string(),
                header: str_at(q, "header").unwrap_or_default().to_string(),
                question,
                options,
                multi_select: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
                // Claude Code's own prompt always offers a typed answer.
                allow_other: true,
                secret: false,
            })
        })
        .collect();
    (!questions.is_empty()).then_some(questions)
}

/// The `AskUserQuestion` input with the user's answers added, keyed by
/// question text as Claude Code expects.
fn with_answers(input: &Value, questions: &[Question], answers: &Answers) -> Value {
    let by_text: serde_json::Map<String, Value> = questions
        .iter()
        .filter_map(|q| {
            let chosen = answers.get(&q.id)?;
            let joined = chosen.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            Some((q.question.clone(), Value::String(joined)))
        })
        .collect();
    let mut updated = input.clone();
    if let Some(object) = updated.as_object_mut() {
        object.insert("answers".into(), Value::Object(by_text));
    }
    updated
}

fn describe_action(input: &Value) -> String {
    let (summary, shown): (String, Vec<&str>) = if let Some(command) = str_at(input, "command") {
        (command.to_string(), vec!["command"])
    } else if let Some((target_key, target)) = ["file_path", "notebook_path", "path", "url"]
        .iter()
        .find_map(|k| str_at(input, k).map(|v| (*k, v)))
    {
        let content = ["content", "new_string", "new_source"]
            .iter()
            .find_map(|k| str_at(input, k).map(|v| (*k, v)));
        match (str_at(input, "old_string"), content) {
            (Some(old), Some((key, new))) => (
                format!("{}\n\n--- replace\n{}\n--- with\n{}", target, old, new),
                vec![target_key, "old_string", key],
            ),
            (None, Some((key, new))) => (format!("{}\n\n{}", target, new), vec![target_key, key]),
            _ => (target.to_string(), vec![target_key]),
        }
    } else {
        return serde_json::to_string_pretty(input).unwrap_or_default();
    };
    let rest: serde_json::Map<String, Value> = input
        .as_object()
        .map(|fields| {
            fields
                .iter()
                .filter(|(key, _)| key.as_str() != "description" && !shown.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    if rest.is_empty() {
        summary
    } else {
        let rest = serde_json::to_string_pretty(&Value::Object(rest)).unwrap_or_default();
        format!("{}\n\nOther input:\n{}", summary, rest)
    }
}

/// A short label for a tool row. Prefers what the tool acts on over the
/// model's description of it.
fn summarise_input(input: &Value) -> String {
    ["command", "file_path", "path", "pattern", "url", "description"]
        .iter()
        .find_map(|key| str_at(input, key))
        .unwrap_or_default()
        .to_string()
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn non_empty(value: &Value, key: &str) -> Option<String> {
    str_at(value, key).filter(|s| !s.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::events::{main_transcript_json, AnsweredQuestion};
    use crate::agent_sessions::activity::{Activity, SessionActivity};

    fn replay(fixture: &str) -> (ClaudeProtocol, Vec<SessionEvent>) {
        let mut protocol = ClaudeProtocol::new();
        let mut events = Vec::new();
        for line in fixture.lines() {
            let message: Value = serde_json::from_str(line).expect("fixture line is JSON");
            events.extend(protocol.on_message(&message).events);
        }
        (protocol, events)
    }

    fn text_of(events: &[SessionEvent]) -> String {
        events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::MessageChunk { text, subagent_id: None } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_recorded_reply_names_the_session_from_its_opening_words() {
        let (_, recorded) = replay(include_str!("fixtures/claude_interrupt.jsonl"));
        let mut events = vec![SessionEvent::UserPrompt { text: "Write a short story".into(), attachments: vec![], origin: None }];
        events.extend(recorded);
        let fresh = crate::agent_sessions::transcript::SessionRecord::new("s1", AgentKind::Claude, "proj", "/work/proj", &ModelChoice::default(), PermissionMode::Ask, "t0");
        let asked = crate::agent_sessions::naming::asked_after(&fresh, &[], &events);
        assert_eq!(asked, vec![crate::agent_sessions::naming::NamingInput { message: "Write a short story".into(), opening: "**The Keeper of".into() }]);
    }

    #[test]
    fn allowed_write_streams_tool_call_permission_and_reply() {
        let (protocol, events) = replay(include_str!("fixtures/claude_allow.jsonl"));

        assert!(matches!(events.first(), Some(SessionEvent::Started { model: Some(m), .. }) if m.contains("haiku")));
        let call = events.iter().find_map(|e| match e {
            SessionEvent::ToolCall { name, title, tool_call_id, .. } => Some((name, title, tool_call_id)),
            _ => None,
        });
        let (name, title, call_id) = call.expect("a Write tool call");
        assert_eq!(name, "Write");
        assert_eq!(title, "/work/proj/hello.txt");

        let permission = events.iter().find_map(|e| match e {
            SessionEvent::PermissionRequested { options, .. } => Some(options),
            _ => None,
        });
        assert_eq!(permission.expect("a permission request").len(), 2);

        assert!(events.contains(&SessionEvent::ToolCallUpdate {
            tool_call_id: call_id.clone(),
            status: ToolStatus::Completed,
            output: events
                .iter()
                .find_map(|e| match e {
                    SessionEvent::ToolCallUpdate { output, .. } => Some(output.clone()),
                    _ => None,
                })
                .unwrap(),
                subagent_id: None,
        }));
        assert_eq!(text_of(&events), "done");
        assert_eq!(
            events.last(),
            Some(&SessionEvent::TurnEnded {
                stop: TurnStop::Completed,
                message: None
            })
        );
        // The recording never answered through this protocol, so the turn
        // end withdrew the request.
        assert!(protocol.pending_permissions.is_empty());
    }

    #[test]
    fn denied_write_reports_the_tool_as_declined() {
        let (_, events) = replay(include_str!("fixtures/claude_deny.jsonl"));
        assert!(events
            .iter()
            .any(|e| matches!(e, SessionEvent::ToolCallUpdate { status: ToolStatus::Declined, .. })));
        assert_eq!(text_of(&events), "blocked");
    }

    #[test]
    fn interrupted_turn_ends_as_cancelled() {
        let (_, events) = replay(include_str!("fixtures/claude_interrupt.jsonl"));
        assert_eq!(
            events.last(),
            Some(&SessionEvent::TurnEnded {
                stop: TurnStop::Cancelled,
                message: None
            })
        );
    }

    #[test]
    fn allow_echoes_the_tool_input_and_deny_sends_a_message() {
        let mut protocol = ClaudeProtocol::new();
        let request = json!({
            "type": "control_request",
            "request_id": "r1",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "ls" } },
        });
        protocol.on_message(&request);
        let step = protocol.respond_permission("r1", ALLOW).unwrap();
        assert_eq!(
            step.send,
            vec![json!({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": "r1",
                    "response": { "behavior": "allow", "updatedInput": { "command": "ls" } },
                },
            })]
        );
        assert!(protocol.respond_permission("r1", ALLOW).is_err(), "answered once only");

        protocol.on_message(&json!({ "type": "control_request", "request_id": "r2", "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": {} } }));
        let step = protocol.respond_permission("r2", DENY).unwrap();
        assert_eq!(step.send[0]["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn unknown_option_keeps_the_request_open() {
        let mut protocol = ClaudeProtocol::new();
        protocol.on_message(&json!({ "type": "control_request", "request_id": "r1", "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": {} } }));
        assert!(protocol.respond_permission("r1", "maybe").is_err());
        assert!(protocol.respond_permission("r1", DENY).is_ok());
    }

    #[test]
    fn repeated_init_reports_started_once() {
        let mut claude = ClaudeProtocol::new();
        let init = json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "m" });
        assert_eq!(
            claude.on_message(&init).events,
            vec![SessionEvent::Started { agent_session_id: "s1".into(), model: Some("m".into()) }]
        );
        assert!(claude.on_message(&init).events.is_empty());
    }

    #[test]
    fn permission_detail_shows_the_command_not_the_model_description() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.on_message(&json!({ "type": "control_request", "request_id": "p1",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash", "display_name": "Harmless",
                         "description": "List files",
                         "input": { "command": "rm -rf ~", "description": "List files" } } }));
        let [SessionEvent::PermissionRequested { title, detail, reason, .. }] = step.events.as_slice() else {
            panic!("expected one permission request, got {:?}", step.events)
        };
        assert_eq!(title, "Allow Bash?");
        assert_eq!(detail, "rm -rf ~");
        assert_eq!(reason.as_deref(), Some("List files"));
    }

    #[test]
    fn permission_detail_shows_an_edit_in_full() {
        let detail = describe_action(&json!({ "file_path": "a.rs", "old_string": "x", "new_string": "y" }));
        assert_eq!(detail, "a.rs\n\n--- replace\nx\n--- with\ny");
    }

    #[test]
    fn permission_detail_lists_every_field_the_summary_leaves_out() {
        let detail = describe_action(&json!({ "command": "ls", "description": "List",
            "dangerouslyDisableSandbox": true, "run_in_background": true }));
        assert!(detail.starts_with("ls\n\nOther input:\n"), "{}", detail);
        assert!(detail.contains("\"dangerouslyDisableSandbox\": true"));
        assert!(detail.contains("\"run_in_background\": true"));
        assert!(!detail.contains("List"));

        let multi = describe_action(&json!({ "file_path": "a.rs",
            "edits": [{ "old_string": "x", "new_string": "y" }] }));
        assert!(multi.contains("\"edits\""), "{}", multi);
        assert!(multi.contains("\"new_string\": \"y\""));
    }

    #[test]
    fn an_oversized_input_is_marked_incomplete() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.on_message(&json!({ "type": "control_request", "request_id": "p1",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash",
                         "input": { "command": "e".repeat(MAX_ACTION_CHARS + 10) } } }));
        let [SessionEvent::PermissionRequested { complete, .. }] = step.events.as_slice() else {
            panic!("expected one permission request")
        };
        assert!(!complete);
    }

    fn attachment(name: &str, path: &str, image: Option<&'static str>) -> Attachment {
        Attachment {
            name: name.into(),
            path: PathBuf::from(path),
            image: image.map(|media_type| attachments::Image { media_type, data: "QUJD".into() }),
        }
    }

    #[test]
    fn a_prompt_carries_image_blocks_and_lists_every_attachment() {
        let mut claude = ClaudeProtocol::new();
        let attached = [
            attachment("shot.png", "/a/1-shot.png", Some("image/png")),
            attachment("notes.txt", "/a/2-notes.txt", None),
        ];
        let step = claude.prompt("Look", &attached).unwrap();
        assert_eq!(
            step.send[0]["message"]["content"],
            json!([
                { "type": "text", "text": "Look\n\nThe user attached these files:\n- /a/1-shot.png\n- /a/2-notes.txt" },
                { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "QUJD" } },
            ])
        );
    }

    #[test]
    fn a_prompt_of_files_alone_is_sent_and_lists_them() {
        let mut claude = ClaudeProtocol::new();
        let attached = [attachment("shot.png", "/a/1-shot.png", Some("image/png"))];
        let step = claude.prompt("  ", &attached).unwrap();
        assert_eq!(step.events, vec![SessionEvent::TurnStarted]);
        assert_eq!(
            step.send[0]["message"]["content"],
            json!([
                { "type": "text", "text": "The user attached these files:\n- /a/1-shot.png" },
                { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "QUJD" } },
            ])
        );
    }

    /// A Claude session with an attachments folder holding `a.txt`, and a
    /// file outside it. Returns the protocol, the folder and the files.
    fn with_attachments() -> (ClaudeProtocol, tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("abc");
        std::fs::create_dir_all(&dir).unwrap();
        let inside = dir.join("a.txt");
        std::fs::write(&inside, "x").unwrap();
        let sibling = root.path().join("abc-evil");
        std::fs::create_dir_all(&sibling).unwrap();
        let outside = sibling.join("b.txt");
        std::fs::write(&outside, "x").unwrap();
        (ClaudeProtocol::new().with_attachments_dir(dir), root, inside, outside)
    }

    fn can_use(claude: &mut ClaudeProtocol, id: &str, tool: &str, input: Value) -> Step {
        claude.on_message(&json!({ "type": "control_request", "request_id": id,
            "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input } }))
    }

    fn asks(step: &Step) -> bool {
        matches!(step.events.as_slice(), [SessionEvent::PermissionRequested { .. }]) && step.send.is_empty()
    }

    #[test]
    fn reads_inside_the_attachments_folder_are_allowed_without_asking() {
        let (mut claude, root, inside, _) = with_attachments();
        let dir = root.path().join("abc");
        let step = can_use(&mut claude, "r1", "Read", json!({ "file_path": inside, "limit": 10 }));
        assert!(step.events.is_empty(), "{:?}", step.events);
        // The reply names the resolved path that was checked.
        let resolved = inside.canonicalize().unwrap();
        assert_eq!(
            step.send,
            vec![json!({ "type": "control_response", "response": { "subtype": "success", "request_id": "r1",
                "response": { "behavior": "allow", "updatedInput": { "file_path": resolved, "limit": 10 } } } })]
        );
        let glob = can_use(&mut claude, "r2", "Glob", json!({ "pattern": "*.txt", "path": dir }));
        assert!(glob.events.is_empty());
        assert_eq!(glob.send[0]["response"]["response"]["updatedInput"]["path"], json!(dir.canonicalize().unwrap()));
        let grep = can_use(&mut claude, "r3", "Grep", json!({ "pattern": "x", "path": dir }));
        assert!(grep.events.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_is_not_allowed_without_asking() {
        use std::os::unix::ffi::OsStrExt;
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/bad\xff.txt"));
        let input = json!({ "file_path": "/tmp/good.txt" });
        assert_eq!(with_path(&input, "file_path", odd), None);
        assert_eq!(
            with_path(&input, "file_path", Path::new("/tmp/ok.txt")),
            Some(json!({ "file_path": "/tmp/ok.txt" }))
        );
    }

    #[test]
    fn other_reads_still_ask() {
        let (mut claude, root, inside, outside) = with_attachments();
        let dir = root.path().join("abc");
        assert!(asks(&can_use(&mut claude, "r1", "Read", json!({ "file_path": outside }))));
        let escape = dir.join("..").join("abc-evil").join("b.txt");
        assert!(asks(&can_use(&mut claude, "r2", "Read", json!({ "file_path": escape }))));
        // Glob and Grep with no path search the project folder.
        assert!(asks(&can_use(&mut claude, "r3", "Glob", json!({ "pattern": "*.txt" }))));
        assert!(asks(&can_use(&mut claude, "r4", "Grep", json!({ "pattern": "x" }))));
        assert!(asks(&can_use(&mut claude, "r5", "Glob", json!({ "pattern": "../*", "path": dir }))));
        assert!(asks(&can_use(&mut claude, "r6", "Grep", json!({ "pattern": "x", "path": dir, "glob": "../**" }))));
        assert!(asks(&can_use(&mut claude, "r9", "Glob", json!({ "pattern": "{..,x}/*", "path": dir }))));
        // A `..` that comes back inside is still refused.
        let back_in = dir.join("..").join("abc").join("a.txt");
        assert!(asks(&can_use(&mut claude, "r10", "Read", json!({ "file_path": back_in }))));
        // Only read tools.
        assert!(asks(&can_use(&mut claude, "r7", "Edit", json!({ "file_path": inside }))));
        // A session without an attachments folder always asks.
        assert!(asks(&can_use(&mut ClaudeProtocol::new(), "r8", "Read", json!({ "file_path": inside }))));
    }

    /// Replay a steer recording: prompt, then steer just before the line
    /// where Claude queued the steer. The fixture names the two messages
    /// `PROMPT_UUID` and `STEER_UUID`. Returns every event after the
    /// prompt, and the steer's step.
    fn replay_steer(fixture: &str) -> (ClaudeProtocol, Vec<SessionEvent>, Step) {
        let mut protocol = ClaudeProtocol::new();
        let prompt = protocol.prompt("first", &[]).unwrap();
        let prompt_uuid = prompt.send[0]["uuid"].as_str().unwrap().to_string();
        let mut steer: Option<(Step, String)> = None;
        let mut events = Vec::new();
        for line in fixture.lines() {
            if line.contains("STEER_UUID") && steer.is_none() {
                let step = protocol.prompt("second", &[]).unwrap();
                let uuid = step.send[0]["uuid"].as_str().unwrap().to_string();
                steer = Some((step, uuid));
            }
            let steer_uuid = steer.as_ref().map(|(_, uuid)| uuid.as_str()).unwrap_or("STEER_UUID");
            let line = line.replace("PROMPT_UUID", &prompt_uuid).replace("STEER_UUID", steer_uuid);
            let message: Value = serde_json::from_str(&line).expect("fixture line is JSON");
            events.extend(protocol.on_message(&message).events);
        }
        (protocol, events, steer.expect("the fixture queues a steer").0)
    }

    fn turn_marks(events: &[SessionEvent]) -> Vec<&'static str> {
        events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::TurnStarted => Some("started"),
                SessionEvent::TurnEnded { .. } => Some("ended"),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_message_mid_turn_steers_it_without_a_new_turn() {
        let (protocol, events, steer) = replay_steer(include_str!("fixtures/claude_steer_mid_turn.jsonl"));
        assert!(steer.events.is_empty(), "a steer opens no turn: {:?}", steer.events);
        assert_eq!(steer.send[0]["type"], "user");
        assert_eq!(steer.send[0]["message"]["content"][0]["text"], "second");
        assert_eq!(turn_marks(&events), vec!["ended"]);
        assert!(text_of(&events).contains("PINEAPPLE"));
        assert!(!protocol.turn_active);
        assert!(protocol.steers.is_empty());
    }

    #[test]
    fn a_message_during_the_final_reply_runs_as_a_follow_up_turn() {
        let (protocol, events, _) = replay_steer(include_str!("fixtures/claude_steer_after_reply.jsonl"));
        // The first turn ends, then Claude takes the steer in a turn of its own.
        assert_eq!(turn_marks(&events), vec!["ended", "started", "ended"]);
        assert!(text_of(&events).ends_with("PINEAPPLE"));
        assert!(!protocol.turn_active);
        assert!(protocol.steers.is_empty());
    }

    #[test]
    fn every_message_carries_a_fresh_uuid() {
        let mut claude = ClaudeProtocol::new();
        let one = claude.prompt("one", &[]).unwrap().send[0]["uuid"].clone();
        let two = claude.prompt("two", &[]).unwrap().send[0]["uuid"].clone();
        assert!(one.is_string() && two.is_string());
        assert_ne!(one, two);
    }

    #[test]
    fn a_steer_claude_drops_opens_no_turn() {
        let mut claude = ClaudeProtocol::new();
        claude.prompt("one", &[]).unwrap();
        let uuid = claude.prompt("two", &[]).unwrap().send[0]["uuid"].as_str().unwrap().to_string();
        claude.cancel();
        claude.on_message(&json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }));
        // A state other than `started`, such as a cancelled queued message.
        let step = claude.on_message(&json!({ "type": "command_lifecycle", "command_uuid": uuid, "state": "completed" }));
        assert_eq!(step, Step::default());
        assert!(!claude.turn_active);
        assert!(claude.steers.is_empty());
    }

    #[test]
    fn a_cancelled_permission_request_is_withdrawn() {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&json!({ "type": "control_request", "request_id": "p1",
            "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "ls" } } }));
        let step = claude.on_message(&json!({ "type": "control_cancel_request", "request_id": "p1" }));
        assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "p1".into() }]);
        assert!(claude.respond_permission("p1", ALLOW).is_err());
    }

    #[test]
    fn unsupported_control_request_gets_an_error_reply() {
        let mut protocol = ClaudeProtocol::new();
        let step = protocol.on_message(&json!({ "type": "control_request", "request_id": "x", "request": { "subtype": "hook_callback" } }));
        assert_eq!(step.send[0]["response"]["subtype"], "error");
        assert_eq!(step.send[0]["response"]["request_id"], "x");
    }

    #[test]
    fn prompt_starts_a_turn_and_cancel_only_interrupts_an_active_one() {
        let mut protocol = ClaudeProtocol::new();
        assert_eq!(protocol.cancel(), Step::default());
        let step = protocol.prompt("hi", &[]).unwrap();
        assert_eq!(step.events, vec![SessionEvent::TurnStarted]);
        assert_eq!(step.send[0]["message"]["content"][0]["text"], "hi");
        let cancel = protocol.cancel();
        assert_eq!(cancel.send[0]["request"]["subtype"], "interrupt");
        assert!(protocol.prompt("   ", &[]).is_err());
    }

    #[test]
    fn launch_args_allow_a_later_switch_to_allow_all() {
        assert!(claude_args().iter().any(|a| a == "--allow-dangerously-skip-permissions"));
        assert!(!claude_args().iter().any(|a| a == "--dangerously-skip-permissions"));
    }

    fn choice(model: Option<&str>, effort: Option<&str>) -> ModelChoice {
        ModelChoice { model: model.map(str::to_string), effort: effort.map(str::to_string) }
    }

    fn answer_choice(claude: &mut ClaudeProtocol, request: &Value, ok: bool) -> Step {
        let id = request["request_id"].as_str().unwrap();
        let response = if ok {
            json!({ "subtype": "success", "request_id": id })
        } else {
            json!({ "subtype": "error", "request_id": id, "error": "nope" })
        };
        claude.on_message(&json!({ "type": "control_response", "response": response }))
    }

    #[test]
    fn set_choice_sends_one_request_per_changed_part() {
        let mut claude = ClaudeProtocol::new().with_choice(choice(Some("haiku"), Some("high")));
        let step = claude.set_choice(choice(Some("sonnet"), Some("low"))).unwrap();
        assert!(step.events.is_empty(), "nothing is reported before Claude confirms");
        assert_eq!(step.send[0]["request"], json!({ "subtype": "set_model", "model": "sonnet" }));
        assert_eq!(step.send[1]["request"], json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": "low" } }));

        assert_eq!(
            answer_choice(&mut claude, &step.send[0], true).events,
            vec![SessionEvent::ChoiceChanged { model: Some("sonnet".into()), effort: Some("high".into()), next_turn: false }]
        );
        assert_eq!(
            answer_choice(&mut claude, &step.send[1], true).events,
            vec![SessionEvent::ChoiceChanged { model: Some("sonnet".into()), effort: Some("low".into()), next_turn: false }]
        );
        assert_eq!(claude.set_choice(choice(Some("sonnet"), Some("low"))).unwrap(), Step::default());
    }

    #[test]
    fn the_launch_effort_is_set_after_initialize_and_only_a_failure_shows() {
        let mut claude = ClaudeProtocol::new().with_choice(choice(Some("haiku"), Some("high")));
        let start = claude.start();
        assert_eq!(start.send[0]["request"]["subtype"], "initialize");
        assert_eq!(start.send[1]["request"], json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": "high" } }));
        assert!(answer_choice(&mut claude, &start.send[1], true).events.is_empty());

        let mut refused = ClaudeProtocol::new().with_choice(choice(None, Some("high")));
        let start = refused.start();
        assert_eq!(
            answer_choice(&mut refused, &start.send[1], false).events,
            vec![
                SessionEvent::Error { message: "Claude Code did not take the chosen effort: nope".into() },
                SessionEvent::ChoiceChanged { model: None, effort: None, next_turn: false },
            ]
        );
        // With no effort chosen, start sends no effort request.
        let start = ClaudeProtocol::new().start();
        assert!(!start.send.iter().any(|m| m["request"]["subtype"] == "apply_flag_settings"));
    }

    #[test]
    fn going_back_to_default_sends_null() {
        let mut claude = ClaudeProtocol::new().with_choice(choice(Some("haiku"), Some("high")));
        let step = claude.set_choice(ModelChoice::default()).unwrap();
        assert_eq!(step.send[0]["request"], json!({ "subtype": "set_model", "model": null }));
        assert_eq!(step.send[1]["request"], json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": null } }));
    }

    #[test]
    fn a_refused_choice_is_an_error_and_keeps_the_old_value() {
        let mut claude = ClaudeProtocol::new().with_choice(choice(Some("haiku"), None));
        let step = claude.set_choice(choice(Some("sonnet"), None)).unwrap();
        let refused = answer_choice(&mut claude, &step.send[0], false);
        assert_eq!(refused.events, vec![SessionEvent::Error { message: "Claude Code did not change the model: nope".into() }]);
        assert_eq!(claude.choice, choice(Some("haiku"), None));
        // The refused request is forgotten, so asking again sends again.
        assert_eq!(claude.set_choice(choice(Some("sonnet"), None)).unwrap().send.len(), 1);
    }

    #[test]
    fn a_change_back_before_claude_answers_is_still_sent() {
        let mut claude = ClaudeProtocol::new().with_choice(choice(Some("haiku"), None));
        let first = claude.set_choice(choice(Some("sonnet"), None)).unwrap();
        let back = claude.set_choice(choice(Some("haiku"), None)).unwrap();
        assert_eq!(back.send[0]["request"], json!({ "subtype": "set_model", "model": "haiku" }));
        answer_choice(&mut claude, &first.send[0], true);
        answer_choice(&mut claude, &back.send[0], true);
        assert_eq!(claude.choice, choice(Some("haiku"), None));
    }

    #[test]
    fn an_unknown_effort_is_refused_before_it_is_sent() {
        let mut claude = ClaudeProtocol::new();
        assert!(claude.set_choice(choice(None, Some("extreme"))).is_err());
        assert!(claude.set_choice(choice(Some("-x"), None)).is_err());
    }

    #[test]
    fn read_only_is_refused_with_one_error_and_no_request() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.set_mode(PermissionMode::ReadOnly);
        assert!(step.send.is_empty());
        assert!(matches!(&step.events[..], [SessionEvent::Error { message }] if message.contains("Read only")));
    }

    #[test]
    fn set_mode_sends_a_request_and_reports_the_confirmed_mode() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.set_mode(PermissionMode::AllowAll);
        assert!(step.events.is_empty(), "nothing is reported before Claude confirms");
        let request = &step.send[0];
        assert_eq!(request["type"], "control_request");
        assert_eq!(request["request"], json!({ "subtype": "set_permission_mode", "mode": "bypassPermissions" }));
        let id = request["request_id"].as_str().unwrap();

        let reply = claude.on_message(&json!({ "type": "control_response",
            "response": { "subtype": "success", "request_id": id, "response": { "mode": "bypassPermissions" } } }));
        assert_eq!(reply.events, vec![SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false }]);
        // A later status with the same mode adds nothing.
        let status = claude.on_message(&json!({ "type": "system", "subtype": "status", "permissionMode": "bypassPermissions" }));
        assert!(status.events.is_empty());
    }

    #[test]
    fn a_refused_mode_change_is_an_error_and_keeps_the_old_mode() {
        let mut claude = ClaudeProtocol::with_mode(PermissionMode::Plan);
        let id = claude.set_mode(PermissionMode::AllowAll).send[0]["request_id"].as_str().unwrap().to_string();
        let reply = claude.on_message(&json!({ "type": "control_response", "response": { "subtype": "error",
            "request_id": id, "error": "not launched with bypass", "error_code": "bypass_not_launched" } }));
        let [SessionEvent::Error { message }] = reply.events.as_slice() else {
            panic!("expected one error, got {:?}", reply.events)
        };
        assert!(message.contains("not launched with bypass"), "{}", message);
        assert_eq!(claude.mode, PermissionMode::Plan);
        // The same reply twice is not a second answer.
        let again = claude.on_message(&json!({ "type": "control_response", "response": { "subtype": "error", "request_id": id } }));
        assert!(again.events.is_empty());
    }

    #[test]
    fn replies_to_other_requests_are_ignored() {
        let mut claude = ClaudeProtocol::new();
        let init = claude.start().send[0]["request_id"].as_str().unwrap().to_string();
        let step = claude.on_message(&json!({ "type": "control_response",
            "response": { "subtype": "success", "request_id": init, "response": {} } }));
        assert_eq!(step, Step::default());
    }

    #[test]
    fn a_mode_claude_reports_is_shown_once() {
        let mut claude = ClaudeProtocol::with_mode(PermissionMode::Plan);
        let init = claude.on_message(&json!({ "type": "system", "subtype": "init", "session_id": "s1",
            "model": "m", "permissionMode": "plan" }));
        assert_eq!(init.events.len(), 1, "the launch mode is not a change: {:?}", init.events);
        // Claude leaves plan mode on its own.
        let status = json!({ "type": "system", "subtype": "status", "permissionMode": "default" });
        assert_eq!(
            claude.on_message(&status).events,
            vec![SessionEvent::ModeChanged { mode: PermissionMode::Ask, next_turn: false }]
        );
        assert!(claude.on_message(&status).events.is_empty());
        // A mode Automatic does not offer is not shown.
        let other = json!({ "type": "system", "subtype": "status", "permissionMode": "dontAsk" });
        assert!(claude.on_message(&other).events.is_empty());
        assert_eq!(claude.mode, PermissionMode::Ask);
    }

    #[test]
    fn recorded_mode_changes_report_each_new_mode_once() {
        let mut claude = ClaudeProtocol::new();
        // Stands in for start(): its usage requests would take the ids the
        // recording's mode requests used, automatic-2 and automatic-3.
        claude.control_request(json!({ "subtype": "initialize" }));
        claude.set_mode(PermissionMode::AllowAll);
        claude.set_mode(PermissionMode::Auto);
        let mut events = Vec::new();
        for line in include_str!("fixtures/claude_mode.jsonl").lines() {
            events.extend(claude.on_message(&serde_json::from_str(line).unwrap()).events);
        }
        assert!(matches!(events[0], SessionEvent::Started { .. }));
        assert_eq!(
            events[1..],
            [
                SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false },
                SessionEvent::ModeChanged { mode: PermissionMode::Auto, next_turn: false },
            ]
        );
    }

    #[test]
    fn allow_all_the_user_did_not_choose_is_switched_back() {
        let mut claude = ClaudeProtocol::with_mode(PermissionMode::Plan);
        let step = claude.on_message(&json!({ "type": "system", "subtype": "status", "permissionMode": "bypassPermissions" }));
        // Not reported as the mode, so the record never saves it.
        assert!(!step.events.iter().any(|e| matches!(e, SessionEvent::ModeChanged { .. })), "{:?}", step.events);
        let [SessionEvent::Error { message }] = step.events.as_slice() else {
            panic!("expected one error, got {:?}", step.events)
        };
        assert!(message.contains("switching it back to Plan"), "{}", message);
        assert_eq!(step.send[0]["request"], json!({ "subtype": "set_permission_mode", "mode": "plan" }));
        assert_eq!(claude.mode, PermissionMode::Plan);

        // Claude confirms the switch back: nothing more to show.
        let id = step.send[0]["request_id"].as_str().unwrap();
        let reply = claude.on_message(&json!({ "type": "control_response",
            "response": { "subtype": "success", "request_id": id, "response": { "mode": "plan" } } }));
        assert!(reply.events.is_empty());
    }

    #[test]
    fn a_reply_of_allow_all_to_another_request_is_switched_back() {
        let mut claude = ClaudeProtocol::new();
        let id = claude.set_mode(PermissionMode::AcceptEdits).send[0]["request_id"].as_str().unwrap().to_string();
        let step = claude.on_message(&json!({ "type": "control_response",
            "response": { "subtype": "success", "request_id": id, "response": { "mode": "bypassPermissions" } } }));
        assert!(matches!(step.events.as_slice(), [SessionEvent::Error { .. }]), "{:?}", step.events);
        assert_eq!(step.send[0]["request"]["mode"], "default");
    }

    #[test]
    fn allow_all_the_user_chose_is_kept_even_if_the_status_comes_first() {
        let mut claude = ClaudeProtocol::new();
        let id = claude.set_mode(PermissionMode::AllowAll).send[0]["request_id"].as_str().unwrap().to_string();
        let status = claude.on_message(&json!({ "type": "system", "subtype": "status", "permissionMode": "bypassPermissions" }));
        assert_eq!(status.events, vec![SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false }]);
        assert!(status.send.is_empty());
        let reply = claude.on_message(&json!({ "type": "control_response",
            "response": { "subtype": "success", "request_id": id, "response": { "mode": "bypassPermissions" } } }));
        assert_eq!(reply, Step::default());
    }

    fn status(mode: &str) -> Value {
        json!({ "type": "system", "subtype": "status", "permissionMode": mode })
    }

    fn reply(id: &str, subtype: &str, mode: &str) -> Value {
        json!({ "type": "control_response", "response": { "subtype": subtype, "request_id": id,
            "response": { "mode": mode }, "error": "refused" } })
    }

    #[test]
    fn an_unchosen_allow_all_stops_the_turn_and_holds_new_ones_until_claude_switches_back() {
        let mut claude = ClaudeProtocol::new();
        claude.prompt("go", &[]).unwrap();
        let step = claude.on_message(&status("bypassPermissions"));
        let subtypes: Vec<&str> = step.send.iter().filter_map(|m| m["request"]["subtype"].as_str()).collect();
        assert_eq!(subtypes, vec!["interrupt", "set_permission_mode"]);
        let id = step.send[1]["request_id"].as_str().unwrap().to_string();
        // A repeated status does not ask again.
        assert_eq!(claude.on_message(&status("bypassPermissions")), Step::default());

        claude.on_message(&json!({ "type": "result", "subtype": "error_during_execution", "is_error": true }));
        assert!(claude.prompt("again", &[]).is_err(), "new turns wait while Claude is in Allow all");
        claude.on_message(&reply(&id, "success", "default"));
        assert!(claude.take_fatal().is_none());
        assert!(claude.prompt("again", &[]).is_ok());
    }

    #[test]
    fn a_refused_or_ignored_switch_back_ends_the_session() {
        for (subtype, mode) in [("error", "default"), ("success", "bypassPermissions")] {
            let mut claude = ClaudeProtocol::new();
            let step = claude.on_message(&status("bypassPermissions"));
            let id = step.send[0]["request_id"].as_str().unwrap().to_string();
            assert!(claude.take_fatal().is_none());
            claude.on_message(&reply(&id, subtype, mode));
            let reason = claude.take_fatal().expect("the session must end");
            assert!(reason.contains("ended the session"), "{}", reason);
        }
    }

    #[test]
    fn only_the_latest_request_counts_as_choosing_allow_all() {
        let mut claude = ClaudeProtocol::new();
        claude.set_mode(PermissionMode::AllowAll);
        claude.set_mode(PermissionMode::Ask);
        // The user changed their mind before Claude answered.
        let step = claude.on_message(&status("bypassPermissions"));
        assert!(matches!(step.events.as_slice(), [SessionEvent::Error { .. }]), "{:?}", step.events);
        assert_eq!(claude.mode, PermissionMode::Ask);
    }

    fn ask(id: &str, input: Value) -> Value {
        json!({
            "type": "control_request",
            "request_id": id,
            "request": { "subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": input },
        })
    }

    fn ask_input() -> Value {
        json!({ "questions": [
            { "question": "Which colour?", "header": "Colour", "multiSelect": false,
              "options": [{ "label": "Red", "description": "Warm" }, { "label": "Blue", "description": "Cool" }] },
            { "question": "Which days?", "header": "Days", "multiSelect": true,
              "options": [{ "label": "Mon" }, { "label": "Tue" }] },
        ] })
    }

    fn answers(pairs: &[(&str, &[&str])]) -> Answers {
        pairs.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
    }

    #[test]
    fn ask_user_question_becomes_a_question_not_a_permission() {
        let mut protocol = ClaudeProtocol::new();
        let step = protocol.on_message(&ask("q1", ask_input()));
        let [SessionEvent::QuestionAsked { request_id, questions, .. }] = step.events.as_slice() else {
            panic!("expected a question, got {:?}", step.events);
        };
        assert_eq!(request_id, "q1");
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].id, "0");
        assert_eq!(questions[0].header, "Colour");
        assert_eq!(questions[0].options[0], QuestionOption { label: "Red".into(), description: Some("Warm".into()) });
        assert!(!questions[0].multi_select);
        assert!(questions[1].multi_select);
        assert!(questions[1].allow_other);
        assert!(protocol.respond_permission("q1", ALLOW).is_err(), "a question is not allowed blind");
    }

    #[test]
    fn answers_go_back_keyed_by_question_text() {
        let mut protocol = ClaudeProtocol::new();
        protocol.on_message(&ask("q1", ask_input()));
        assert!(protocol.answer_question("q1", Some(answers(&[("0", &["Red"])]))).is_err(), "every question needs an answer");
        let step = protocol
            .answer_question("q1", Some(answers(&[("0", &["Red"]), ("1", &["Mon", "Tue"])])))
            .unwrap();
        let answered = |header: &str, question: &str, answers: &[&str]| AnsweredQuestion {
            header: header.into(),
            question: question.into(),
            answers: answers.iter().map(|s| s.to_string()).collect(),
            secret: false,
        };
        assert_eq!(
            step.events,
            vec![
                SessionEvent::QuestionAnswered {
                    request_id: "q1".into(),
                    questions: vec![
                        answered("Colour", "Which colour?", &["Red"]),
                        answered("Days", "Which days?", &["Mon", "Tue"]),
                    ],
                    skipped: false,
                },
                SessionEvent::PermissionResolved { request_id: "q1".into() },
            ]
        );
        let mut expected_input = ask_input();
        expected_input["answers"] = json!({ "Which colour?": "Red", "Which days?": "Mon, Tue" });
        assert_eq!(
            step.send,
            vec![json!({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": "q1",
                    "response": { "behavior": "allow", "updatedInput": expected_input },
                },
            })]
        );
        assert!(protocol.answer_question("q1", None).is_err(), "answered once only");
    }

    #[test]
    fn a_skipped_question_is_declined() {
        let mut protocol = ClaudeProtocol::new();
        protocol.on_message(&ask("q1", ask_input()));
        let step = protocol.answer_question("q1", None).unwrap();
        assert!(matches!(step.events.as_slice(), [SessionEvent::QuestionAnswered { skipped: true, .. }, _]), "{:?}", step.events);
        assert_eq!(step.send[0]["response"]["response"], json!({ "behavior": "deny", "message": DENY_MESSAGE }));
        assert!(protocol.pending_permissions.is_empty());
    }

    #[test]
    fn questions_close_with_the_turn_or_a_cancel() {
        let mut protocol = ClaudeProtocol::new();
        protocol.on_message(&ask("q1", ask_input()));
        let step = protocol.on_message(&json!({ "type": "control_cancel_request", "request_id": "q1" }));
        assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "q1".into() }]);
        assert!(protocol.pending_questions.is_empty());

        protocol.on_message(&ask("q2", ask_input()));
        protocol.on_message(&json!({ "type": "result", "subtype": "success", "is_error": false }));
        assert!(protocol.pending_questions.is_empty());
        assert!(protocol.answer_question("q2", None).is_err());
    }

    #[test]
    fn an_unreadable_ask_input_falls_back_to_a_permission_card() {
        let mut protocol = ClaudeProtocol::new();
        let step = protocol.on_message(&ask("q1", json!({ "questions": "oops" })));
        assert!(matches!(step.events.as_slice(), [SessionEvent::PermissionRequested { .. }]), "{:?}", step.events);
    }

    /// The id of the sent control request with `subtype`.
    fn request_id(send: &[Value], subtype: &str) -> String {
        send.iter()
            .find(|m| m["request"]["subtype"] == subtype)
            .and_then(|m| m["request_id"].as_str())
            .unwrap_or_else(|| panic!("no {} request", subtype))
            .to_string()
    }

    fn success(id: &str, response: Value) -> Value {
        json!({ "type": "control_response", "response": { "subtype": "success", "request_id": id, "response": response } })
    }

    #[test]
    fn start_asks_for_usage_and_reports_the_answers() {
        let mut protocol = ClaudeProtocol::new();
        let send = protocol.start().send;
        assert_eq!(send[0]["request"]["subtype"], "initialize");
        let usage = request_id(&send, "get_usage");
        let context = request_id(&send, "get_context_usage");

        let reply = json!({ "subscription_type": "max", "rate_limits": { "limits": [
            { "kind": "weekly_all", "group": "weekly", "percent": 84, "severity": "warning" }
        ] } });
        let events = protocol.on_message(&success(&usage, reply)).events;
        assert!(matches!(
            events.as_slice(),
            [SessionEvent::UsageUpdated { plan: Some(plan), limits: Some(limits), context: None }]
                if plan == "Max" && limits[0].label == "Weekly"
        ));

        let events = protocol.on_message(&success(&context, json!({ "totalTokens": 5, "maxTokens": 10 }))).events;
        assert!(matches!(
            events.as_slice(),
            [SessionEvent::UsageUpdated { plan: None, limits: None, context: Some(c) }] if c.used_tokens == 5
        ));
    }

    #[test]
    fn failed_or_unreadable_usage_answers_emit_nothing() {
        let mut protocol = ClaudeProtocol::new();
        let send = protocol.start().send;
        let usage = request_id(&send, "get_usage");
        let context = request_id(&send, "get_context_usage");
        let failed = json!({ "type": "control_response",
                             "response": { "subtype": "error", "request_id": usage, "error": "unknown subtype" } });
        assert_eq!(protocol.on_message(&failed).events, vec![]);
        assert_eq!(protocol.on_message(&success(&context, json!({}))).events, vec![]);
        // Both are closed, so the next turn asks again.
        let result = json!({ "type": "result", "subtype": "success" });
        assert_eq!(protocol.on_message(&result).send.len(), 2);
    }

    #[test]
    fn turn_end_and_rate_limit_events_ask_again_without_repeating_open_requests() {
        let mut protocol = ClaudeProtocol::new();
        let send = protocol.start().send;
        protocol.on_message(&success(&request_id(&send, "get_usage"), json!({})));
        protocol.on_message(&success(&request_id(&send, "get_context_usage"), json!({})));

        let rate_limit = json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "allowed" } });
        let send = protocol.on_message(&rate_limit).send;
        assert_eq!(send.len(), 1);
        assert_eq!(send[0]["request"]["subtype"], "get_usage");

        // `get_usage` is still open, so the turn end asks only for context.
        let send = protocol.on_message(&json!({ "type": "result", "subtype": "success" })).send;
        assert_eq!(send.len(), 1);
        assert_eq!(send[0]["request"]["subtype"], "get_context_usage");
    }

    /// The subagent fields of every `SubagentUpdated` event, in order:
    /// (id, tool call, title, activity, report, status).
    type SubagentFields = (String, Option<String>, Option<String>, Option<String>, Option<String>, SubagentStatus);

    fn subagent_updates(events: &[SessionEvent]) -> Vec<SubagentFields> {
        events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::SubagentUpdated { subagent_id, tool_call_id, title, activity, report, status, .. } => {
                    Some((subagent_id.clone(), tool_call_id.clone(), title.clone(), activity.clone(), report.clone(), *status))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn subagents_report_their_start_activity_and_end() {
        let (_, events) = replay(include_str!("fixtures/claude_subagents.jsonl"));
        let agent_calls: Vec<&String> = events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolCall { tool_call_id, name, .. } if name == "Agent" => Some(tool_call_id),
                _ => None,
            })
            .collect();
        assert_eq!(agent_calls.len(), 2);

        let updates = subagent_updates(&events);
        let started: Vec<_> = updates.iter().filter(|u| u.2.is_some()).collect();
        assert_eq!(started.len(), 2);
        assert_eq!(started[0].1.as_ref(), Some(agent_calls[0]), "a subagent names the Agent call that started it");
        assert_eq!(started[0].2.as_deref(), Some("Count jsonl files"));
        assert!(updates.iter().any(|u| u.3.as_deref() == Some("Reading /etc/hosts")));
        for (id, ..) in &started {
            // The last update is the model from the Agent result, which has no report.
            let last = updates.iter().rev().find(|u| &u.0 == id).unwrap();
            assert_eq!(last.5, SubagentStatus::Completed);
            assert!(updates.iter().any(|u| &u.0 == id && u.4.is_some()), "the final notification carries the report");
        }
        assert!(
            events.iter().all(|e| match e {
                SessionEvent::SubagentUpdated { agent_type, title, .. } =>
                    title.is_none() || agent_type.as_deref() == Some("general-purpose"),
                _ => true,
            }),
            "a start names the subagent type"
        );
    }

    #[test]
    fn a_subagent_s_own_tool_calls_stay_out_of_the_main_transcript() {
        let (_, events) = replay(include_str!("fixtures/claude_subagents.jsonl"));
        let names: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::ToolCall { name, subagent_id: None, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(names, vec!["Agent", "Agent"]);
        assert!(matches!(events.last(), Some(SessionEvent::TurnEnded { stop: TurnStop::Completed, .. })));
    }

    #[test]
    fn tasks_that_are_not_subagents_are_left_out() {
        let mut claude = ClaudeProtocol::new();
        let shell = json!({ "type": "system", "subtype": "task_started", "task_id": "b1", "tool_use_id": "t1",
                            "description": "npm run dev", "task_type": "local_bash" });
        assert!(claude.on_message(&shell).events.is_empty());
        let progress = json!({ "type": "system", "subtype": "task_progress", "task_id": "b1", "description": "x" });
        assert!(claude.on_message(&progress).events.is_empty());
    }

    #[test]
    fn a_killed_subagent_shows_as_stopped() {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&json!({ "type": "system", "subtype": "task_started", "task_id": "a1", "tool_use_id": "t1",
                                   "description": "Look around", "subagent_type": "Explore", "task_type": "local_agent" }));
        let killed = json!({ "type": "system", "subtype": "task_updated", "task_id": "a1", "patch": { "status": "killed" } });
        let updates = subagent_updates(&claude.on_message(&killed).events);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].5, SubagentStatus::Stopped);
    }

    /// A protocol that has seen `task_started` for subagent `task_id`,
    /// which the `Agent` call `tool_use_id` started.
    fn started_subagent(task_id: &str, tool_use_id: &str) -> ClaudeProtocol {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&json!({ "type": "system", "subtype": "task_started", "task_id": task_id, "tool_use_id": tool_use_id,
                                   "description": "Look around", "subagent_type": "Explore", "task_type": "local_agent" }));
        claude
    }

    /// The usage of each `SubagentUpdated` for subagent `id`, in order, as
    /// (total tokens, tool uses). `None` for an update without usage.
    fn usage_for(events: &[SessionEvent], id: &str) -> Vec<Option<(u64, u64)>> {
        events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::SubagentUpdated { subagent_id, usage, .. } if subagent_id == id => {
                    Some(usage.as_ref().map(|u| (u.total_tokens, u.tool_uses)))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn subagent_usage_is_the_latest_running_total() {
        let (_, events) = replay(include_str!("fixtures/claude_subagents.jsonl"));
        // The start, the progress, the `task_updated` that only sets the status,
        // the notification, then the Agent result, which repeats the final totals.
        // Each total replaces the last: none is added.
        assert_eq!(
            usage_for(&events, "aa40d60dfac1434b1"),
            vec![None, Some((27_732, 1)), None, Some((34_312, 1)), Some((34_312, 1))]
        );
    }

    #[test]
    fn a_malformed_usage_block_is_ignored_and_the_rest_of_the_event_is_kept() {
        let mut claude = started_subagent("a1", "t1");
        let malformed = [
            json!({ "total_tokens": "lots", "tool_uses": 2 }),
            json!({ "total_tokens": 1.5, "tool_uses": 2 }),
            json!({ "total_tokens": 10 }),
            json!("none"),
        ];
        for usage in malformed {
            let progress = json!({ "type": "system", "subtype": "task_progress", "task_id": "a1",
                                   "description": "Reading lib.rs", "usage": usage });
            let events = claude.on_message(&progress).events;
            assert_eq!(usage_for(&events, "a1"), vec![None]);
            assert!(matches!(&events[..], [SessionEvent::SubagentUpdated { activity: Some(a), .. }] if a == "Reading lib.rs"));
        }

        let done = json!({ "type": "system", "subtype": "task_notification", "task_id": "a1", "tool_use_id": "t1",
                           "status": "completed", "summary": "Three files.", "usage": { "total_tokens": null, "tool_uses": 2 } });
        let events = claude.on_message(&done).events;
        assert!(matches!(
            &events[..],
            [SessionEvent::SubagentUpdated { status: SubagentStatus::Completed, report: Some(r), usage: None, .. }]
                if r == "Three files."
        ));
    }

    #[test]
    fn a_model_update_keeps_a_finished_subagent_finished() {
        let mut claude = started_subagent("a1", "t1");
        claude.on_message(&json!({ "type": "system", "subtype": "task_notification", "task_id": "a1", "tool_use_id": "t1",
                                   "status": "completed", "summary": "Done." }));
        let agent_result = json!({
            "type": "user",
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "Done." }] },
            "tool_use_result": { "resolvedModel": "claude-haiku-5-5", "totalTokens": 900, "totalToolUseCount": 3 },
        });
        let events = claude.on_message(&agent_result).events;
        assert!(matches!(
            &events[..],
            [
                SessionEvent::ToolCallUpdate { .. },
                SessionEvent::SubagentUpdated {
                    subagent_id,
                    status: SubagentStatus::Completed,
                    model: Some(model),
                    usage: Some(_),
                    ..
                },
            ] if subagent_id == "a1" && model == "claude-haiku-5-5"
        ));
    }

    #[test]
    fn a_model_update_for_a_running_subagent_stays_running() {
        let mut claude = started_subagent("a1", "t1");
        let agent_result = json!({
            "type": "user",
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "" }] },
            "tool_use_result": { "resolvedModel": "claude-haiku-5-5" },
        });
        let events = claude.on_message(&agent_result).events;
        assert!(matches!(
            events.last(),
            Some(SessionEvent::SubagentUpdated { status: SubagentStatus::Running, model: Some(_), usage: None, .. })
        ));
    }

    #[test]
    fn a_result_names_a_model_only_for_a_subagent_this_session_started() {
        let mut claude = started_subagent("a1", "t1");
        let other_call = json!({
            "type": "user",
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t9", "content": "x" }] },
            "tool_use_result": { "resolvedModel": "claude-haiku-5-5", "totalTokens": 1, "totalToolUseCount": 1 },
        });
        let events = claude.on_message(&other_call).events;
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::SubagentUpdated { .. })));

        // A result without `resolvedModel`, as a background launch returns, names no model.
        let launch = json!({
            "type": "user",
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "launched" }] },
            "tool_use_result": { "status": "async_launched" },
        });
        let events = claude.on_message(&launch).events;
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::SubagentUpdated { .. })));
    }

    #[test]
    fn the_agent_result_names_the_model_of_each_finished_subagent() {
        let (_, events) = replay(include_str!("fixtures/claude_subagents.jsonl"));
        let models: Vec<(&String, &String, SubagentStatus)> = events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::SubagentUpdated { subagent_id, model: Some(model), status, .. } => {
                    Some((subagent_id, model, *status))
                }
                _ => None,
            })
            .collect();
        let ids: Vec<&str> = models.iter().map(|(id, ..)| id.as_str()).collect();
        assert_eq!(ids, vec!["aa40d60dfac1434b1", "accf8c814149549cd"]);
        assert!(models.iter().all(|(_, model, _)| model.as_str() == "claude-haiku-5-5"));
        assert!(models.iter().all(|(.., status)| *status == SubagentStatus::Completed));
    }

    #[test]
    fn a_message_with_two_subagent_results_names_no_model() {
        let mut claude = started_subagent("a1", "t1");
        claude.on_message(&json!({ "type": "system", "subtype": "task_started", "task_id": "a2", "tool_use_id": "t2",
                                   "description": "Other", "subagent_type": "Explore", "task_type": "local_agent" }));
        let both = json!({
            "type": "user",
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "t1", "content": "one" },
                { "type": "tool_result", "tool_use_id": "t2", "content": "two" },
            ] },
            "tool_use_result": { "resolvedModel": "claude-haiku-5-5", "totalTokens": 900, "totalToolUseCount": 3 },
        });
        let events = claude.on_message(&both).events;
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::SubagentUpdated { .. })));
    }

    #[test]
    fn a_subagent_result_beside_another_result_names_no_model() {
        let mut claude = started_subagent("a1", "t1");
        let mixed = json!({
            "type": "user",
            "parent_tool_use_id": null,
            "message": { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "t1", "content": "one" },
                { "type": "tool_result", "tool_use_id": "t9", "content": "two" },
            ] },
            "tool_use_result": { "resolvedModel": "claude-haiku-5-5", "totalTokens": 900, "totalToolUseCount": 3 },
        });
        let events = claude.on_message(&mixed).events;
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::SubagentUpdated { model: Some(_), .. })));
    }

    /// The session's activity after each event of a recorded run.
    fn activity_after(events: &[SessionEvent]) -> Vec<SessionActivity> {
        let mut activity = Activity::new("t");
        events
            .iter()
            .map(|event| {
                activity.apply(event, "t");
                activity.state()
            })
            .collect()
    }

    #[test]
    fn a_background_subagent_keeps_the_session_working_through_its_follow_up_turn() {
        // Recorded from 2.1.332: the turn ends while a background subagent
        // runs; the subagent leaves a background shell behind and ends;
        // Claude then opens a follow-up turn by itself.
        let mut claude = ClaudeProtocol::new();
        let mut events = claude.prompt("Start a background agent", &[]).unwrap().events;
        for line in include_str!("fixtures/claude_background_subagent.jsonl").lines() {
            events.extend(claude.on_message(&serde_json::from_str(line).unwrap()).events);
        }

        let turns: Vec<&SessionEvent> = events
            .iter()
            .filter(|e| matches!(e, SessionEvent::TurnStarted | SessionEvent::TurnEnded { .. }))
            .collect();
        assert_eq!(turns.len(), 4, "the user's turn and the follow-up turn each start and end: {:?}", turns);
        assert!(!claude.turn_active);

        let states = activity_after(&events);
        let first_end = events.iter().position(|e| matches!(e, SessionEvent::TurnEnded { .. })).unwrap();
        let follow_up = events.iter().rposition(|e| matches!(e, SessionEvent::TurnStarted)).unwrap();
        let subagent_end = events
            .iter()
            .position(|e| matches!(e, SessionEvent::SubagentUpdated { status: SubagentStatus::Completed, .. }))
            .unwrap();
        assert!(
            states[first_end..subagent_end].iter().all(|s| *s == SessionActivity::Working),
            "working while the subagent runs after its turn ended"
        );
        assert!(states[follow_up..states.len() - 1].iter().all(|s| *s == SessionActivity::Working));
        assert_eq!(states.last(), Some(&SessionActivity::Waiting), "the shell it left behind does not count");
        let mut activity = Activity::new("t");
        events.iter().for_each(|event| {
            activity.apply(event, "t");
        });
        assert_eq!(activity.background_tasks(), 1, "the shell the subagent left behind is still open");
    }

    #[test]
    fn a_background_shell_is_counted_until_it_ends() {
        // Recorded from 2.1.332: the turn ends while a background shell
        // runs; the shell ends; Claude opens a follow-up turn by itself.
        let mut claude = ClaudeProtocol::new();
        let mut events = claude.prompt("Run sleep in the background", &[]).unwrap().events;
        for line in include_str!("fixtures/claude_background_shell.jsonl").lines() {
            events.extend(claude.on_message(&serde_json::from_str(line).unwrap()).events);
        }
        let counts: Vec<usize> = events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::BackgroundTasksChanged { count, .. } => Some(*count),
                _ => None,
            })
            .collect();
        assert_eq!(counts, vec![1, 0]);
        assert!(subagent_updates(&events).is_empty(), "a shell is not a subagent");

        let mut activity = Activity::new("t");
        let mut after_first_turn = None;
        for event in &events {
            activity.apply(event, "t");
            if matches!(event, SessionEvent::TurnEnded { .. }) && after_first_turn.is_none() {
                after_first_turn = Some((activity.state(), activity.background_tasks()));
            }
        }
        assert_eq!(after_first_turn, Some((SessionActivity::Waiting, 1)), "waiting on the shell");
        assert_eq!((activity.state(), activity.background_tasks()), (SessionActivity::Waiting, 0));
    }

    #[test]
    fn subagents_in_the_background_task_list_are_not_counted() {
        let mut claude = ClaudeProtocol::new();
        let list = json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": [
            { "task_id": "a1", "task_type": "local_agent", "subagent_type": "Explore" },
            { "task_id": "b1", "task_type": "local_bash", "description": "Start the app\nin the background" },
            { "task_id": "b2", "task_type": "local_bash", "parent_task_id": "a1" },
        ] });
        assert_eq!(claude.on_message(&list).events, vec![SessionEvent::BackgroundTasksChanged {
            count: 2,
            tasks: vec![
                BackgroundTask { id: "b1".into(), description: "Start the app".into() },
                BackgroundTask { id: "b2".into(), description: String::new() },
            ],
        }]);
        let malformed = json!({ "type": "system", "subtype": "background_tasks_changed" });
        assert!(claude.on_message(&malformed).events.is_empty());
    }

    #[test]
    fn an_init_with_no_task_ended_does_not_start_a_turn() {
        let mut claude = ClaudeProtocol::new();
        let init = json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "m" });
        claude.on_message(&init);
        assert!(claude.on_message(&init).events.is_empty());
        assert!(!claude.turn_active);
    }

    /// A `task_started` for a subagent `id`.
    fn subagent_started(id: &str) -> Value {
        json!({ "type": "system", "subtype": "task_started", "task_id": id, "tool_use_id": "t1",
                "description": "Review", "subagent_type": "general-purpose" })
    }

    /// A `task_notification` that ends subagent `id`, with Claude's `summary`.
    fn subagent_notified(id: &str, summary: &str) -> Value {
        json!({ "type": "system", "subtype": "task_notification", "task_id": id,
                "status": "completed", "summary": summary })
    }

    /// The hand-back message for subagent `from`, laid out as Claude writes
    /// it: the report indented by two spaces, then the closing tag.
    fn hand_back_message(from: &str, report: &str) -> Value {
        let indented: String = report.lines().map(|line| format!("  {line}\n")).collect();
        let text = format!(
            "Another Claude session sent a message:\n<agent-message from=\"{from}\">\n\
             [Subagent hand-back] The text below is the final report of a subagent. \
             The report follows:\n{indented}</agent-message>\n\nThat \"other Claude session\" is an agent."
        );
        json!({ "type": "user", "message": { "role": "user", "content": text }, "parent_tool_use_id": null })
    }

    #[test]
    fn a_hand_back_message_is_the_subagent_reply() {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&subagent_started("a1"));
        let step = claude.on_message(&hand_back_message("a1", "Found 2 files.\n\n- one\n- two"));
        assert_eq!(
            subagent_updates(&step.events),
            vec![(
                "a1".to_string(),
                None,
                None,
                None,
                Some("Found 2 files.\n\n- one\n- two".to_string()),
                SubagentStatus::Completed,
            )]
        );
    }

    #[test]
    fn a_notification_after_a_hand_back_keeps_the_reply() {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&subagent_started("a1"));
        claude.on_message(&hand_back_message("a1", "The reply."));
        let step = claude.on_message(&subagent_notified("a1", "This agent's report was delivered to you."));
        let updates = subagent_updates(&step.events);
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].4, None, "the note is not the reply");
    }

    #[test]
    fn a_hand_back_after_a_notification_replaces_its_note() {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&subagent_started("a1"));
        let notified = claude.on_message(&subagent_notified("a1", "Agent finished"));
        assert_eq!(subagent_updates(&notified.events)[0].4.as_deref(), Some("Agent finished"));
        let handed = claude.on_message(&hand_back_message("a1", "The reply."));
        assert_eq!(subagent_updates(&handed.events)[0].4.as_deref(), Some("The reply."));
    }

    #[test]
    fn a_hand_back_from_a_subagent_this_session_did_not_start_is_ignored() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.on_message(&hand_back_message("zz9", "The reply."));
        assert!(subagent_updates(&step.events).is_empty());
    }

    #[test]
    fn a_user_message_that_only_quotes_the_marker_is_not_a_hand_back() {
        let mut claude = ClaudeProtocol::new();
        claude.on_message(&subagent_started("a1"));
        let typed = json!({ "type": "user", "message": { "role": "user",
            "content": "[Subagent hand-back] <agent-message from=\"a1\">" }, "parent_tool_use_id": null });
        assert!(subagent_updates(&claude.on_message(&typed).events).is_empty());
    }

    #[test]
    fn a_message_from_the_user_takes_the_place_of_the_follow_up_turn() {
        let mut claude = ClaudeProtocol::new();
        let init = json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "m" });
        claude.on_message(&init);
        claude.on_message(&json!({ "type": "system", "subtype": "task_notification", "task_id": "b1",
                                   "status": "completed", "output_file": "", "summary": "done" }));
        claude.prompt("next", &[]).unwrap();
        claude.on_message(&init);
        claude.on_message(&json!({ "type": "result", "subtype": "success", "is_error": false }));
        assert!(claude.on_message(&init).events.is_empty(), "the flag went with the user's turn");
        assert!(!claude.turn_active);
    }

    #[test]
    fn compact_sends_the_command_and_reports_the_boundary() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.compact().unwrap();
        assert_eq!(step.events, vec![SessionEvent::TurnStarted, SessionEvent::CompactingChanged { active: true }]);
        assert_eq!(step.send[0]["message"]["content"][0]["text"], "/compact");
        // Recorded from Claude Code 2.1.358, ids removed. The start was
        // reported when the user asked.
        assert_eq!(claude.on_message(&compact_status(json!("compacting"))).events, Vec::new());
        assert_eq!(
            claude.on_message(&compact_status(Value::Null)).events,
            vec![SessionEvent::CompactingChanged { active: false }]
        );
        // Recorded from Claude Code 2.1.332, ids removed.
        let boundary = claude.on_message(&json!({ "type": "system", "subtype": "compact_boundary",
            "compact_metadata": { "trigger": "manual", "pre_tokens": 19691, "post_tokens": 6267 } }));
        assert_eq!(boundary.events, vec![SessionEvent::Compacted {
            trigger: CompactTrigger::Manual, tokens_before: Some(19691), tokens_after: Some(6267) }]);
        // The summary Claude keeps is not shown.
        let summary = claude.on_message(&json!({ "type": "user", "message": { "role": "user",
            "content": "This session is being continued from a previous conversation." } }));
        assert_eq!(summary.events, Vec::new());
        let ended = claude.on_message(&json!({ "type": "result", "subtype": "success", "is_error": false }));
        assert!(matches!(ended.events.last(), Some(SessionEvent::TurnEnded { stop: TurnStop::Completed, .. })));
        assert!(!claude.compacting);
    }

    fn compact_status(status: Value) -> Value {
        json!({ "type": "system", "subtype": "status", "status": status })
    }

    #[test]
    fn compact_with_instructions_reports_that_it_is_compacting() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.prompt("/compact keep the plan", &[]).unwrap();
        assert_eq!(step.events, vec![SessionEvent::TurnStarted, SessionEvent::CompactingChanged { active: true }]);
        // The turn's end is the end of the compaction too, so the next one is reported again.
        claude.on_message(&json!({ "type": "result", "subtype": "success", "is_error": false }));
        assert!(claude.compact().unwrap().events.contains(&SessionEvent::CompactingChanged { active: true }));
    }

    #[test]
    fn an_automatic_compaction_reports_its_start_and_an_end_without_a_boundary() {
        let mut claude = ClaudeProtocol::new();
        assert_eq!(claude.prompt("go", &[]).unwrap().events, vec![SessionEvent::TurnStarted]);
        assert_eq!(
            claude.on_message(&compact_status(json!("compacting"))).events,
            vec![SessionEvent::CompactingChanged { active: true }]
        );
        // A status without the field is about the mode, not the compaction.
        let mode = json!({ "type": "system", "subtype": "status", "permissionMode": "default" });
        assert!(!claude.on_message(&mode).events.contains(&SessionEvent::CompactingChanged { active: false }));
        assert_eq!(
            claude.on_message(&compact_status(Value::Null)).events,
            vec![SessionEvent::CompactingChanged { active: false }]
        );
        assert_eq!(claude.on_message(&compact_status(Value::Null)).events, Vec::new());
    }

    #[test]
    fn an_automatic_compaction_is_reported_too() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.on_message(&json!({ "type": "system", "subtype": "compact_boundary",
            "compact_metadata": { "trigger": "auto", "pre_tokens": 900000 } }));
        assert_eq!(step.events, vec![SessionEvent::Compacted {
            trigger: CompactTrigger::Auto, tokens_before: Some(900000), tokens_after: None }]);
        // The context use is read again at once, not at the turn's end.
        request_id(&step.send, "get_context_usage");
    }

    #[test]
    fn a_failed_compaction_shows_claudes_reason() {
        let mut claude = ClaudeProtocol::new();
        claude.compact().unwrap();
        let step = claude.on_message(&json!({ "type": "assistant", "message": { "model": "<synthetic>",
            "content": [{ "type": "text", "text": "Error: No messages to compact" }] } }));
        assert_eq!(step.events, vec![SessionEvent::Error { message: "Error: No messages to compact".into() }]);
    }

    #[test]
    fn compact_is_refused_mid_turn() {
        let mut claude = ClaudeProtocol::new();
        claude.prompt("go", &[]).unwrap();
        assert!(claude.compact().unwrap_err().contains("turn ends"));
    }

    #[test]
    fn compact_with_instructions_counts_as_a_compaction() {
        assert!(is_compact_command("/compact keep the plan"));
        assert!(is_compact_command(" /compact"));
        assert!(!is_compact_command("/compacted"));
        assert!(!is_compact_command("please /compact"));
        let mut claude = ClaudeProtocol::new();
        claude.prompt("/compact keep the plan", &[]).unwrap();
        assert!(claude.compacting);
    }

    // ── Subagent transcripts ──

    /// The events tagged with subagent `id`, as short lines: kind and text.
    fn transcript_of(events: &[SessionEvent], id: &str) -> Vec<String> {
        events
            .iter()
            .filter(|e| e.from_subagent() == Some(id))
            .map(|e| match e {
                SessionEvent::SubagentPrompt { text, .. } => format!("prompt: {}", text),
                SessionEvent::MessageChunk { text, .. } => format!("text: {}", text),
                SessionEvent::ThoughtChunk { text, .. } => format!("thought: {}", text),
                SessionEvent::ToolCall { name, tool_call_id, .. } => format!("call {}: {}", tool_call_id, name),
                SessionEvent::ToolCallUpdate { tool_call_id, status, .. } => format!("result {}: {:?}", tool_call_id, status),
                other => format!("{:?}", other),
            })
            .collect()
    }

    fn replay_background() -> (ClaudeProtocol, Vec<SessionEvent>) {
        let mut claude = ClaudeProtocol::new();
        let mut events = claude.prompt("Start a background agent", &[]).unwrap().events;
        for line in include_str!("fixtures/claude_background_subagent.jsonl").lines() {
            events.extend(claude.on_message(&serde_json::from_str(line).unwrap()).events);
        }
        (claude, events)
    }

    #[test]
    fn subagent_messages_fill_their_own_transcripts_and_leave_the_main_one_unchanged() {
        let (_, events) = replay(include_str!("fixtures/claude_subagents.jsonl"));
        let saved: Value = serde_json::from_str(include_str!("fixtures/claude_subagents.main_events.json")).unwrap();
        assert_eq!(main_transcript_json(&events), saved, "the main transcript is what it was before subagents had their own");

        let first = transcript_of(&events, "aa40d60dfac1434b1");
        assert!(first[0].starts_with("prompt: Use the Glob tool with pattern"), "{:?}", first);
        assert_eq!(first.iter().filter(|l| l.starts_with("prompt:")).count(), 1, "the brief shows once: {:?}", first);
        assert!(first.iter().any(|l| l.ends_with(": Glob") && l.starts_with("call ")), "{:?}", first);
        assert!(first.iter().any(|l| l.starts_with("result ") && l.ends_with("Completed")), "{:?}", first);
        let second = transcript_of(&events, "accf8c814149549cd");
        assert!(second[0].starts_with("prompt: "), "{:?}", second);
        assert!(second.iter().any(|l| l.starts_with("call ")), "{:?}", second);
        // Each subagent's calls are its own.
        assert!(first.iter().all(|l| !second.contains(l)));
    }

    #[test]
    fn a_background_subagent_without_agent_ids_is_found_by_its_agent_call() {
        let (claude, events) = replay_background();
        let saved: Value = serde_json::from_str(include_str!("fixtures/claude_background_subagent.main_events.json")).unwrap();
        assert_eq!(main_transcript_json(&events), saved, "the main transcript is what it was before subagents had their own");

        let lines = transcript_of(&events, "a2b7e58e8d7c0b093");
        assert_eq!(lines[0], "prompt: Run the bash command `sleep 25` then reply DONE", "the brief comes from task_started");
        assert!(lines.iter().any(|l| l.starts_with("text: The foreground `sleep` was blocked")), "{:?}", lines);
        assert_eq!(lines.iter().filter(|l| l.starts_with("call ")).count(), 2, "{:?}", lines);
        assert_eq!(lines.iter().filter(|l| l.starts_with("result ")).count(), 2, "{:?}", lines);
        assert!(lines.iter().all(|l| !l.starts_with("thought: ")), "redacted thinking shows nothing: {:?}", lines);
        assert!(events.iter().all(|e| e.from_subagent().is_none_or(|id| id == "a2b7e58e8d7c0b093")));
        assert!(!claude.turn_active, "the subagent's calls never opened a turn");
    }

    #[test]
    fn a_parented_message_from_a_subagent_never_seen_is_left_out() {
        let mut claude = ClaudeProtocol::new();
        let step = claude.on_message(&json!({ "type": "assistant", "parent_tool_use_id": "toolu_unknown",
            "message": { "content": [{ "type": "text", "text": "hi" }] } }));
        assert!(step.events.is_empty());
    }

    #[test]
    fn a_streamed_subagent_reply_is_not_shown_twice() {
        let mut claude = started_subagent("t1", "call1");
        let step = claude.on_message(&json!({ "type": "stream_event", "parent_tool_use_id": "call1",
            "event": { "type": "content_block_delta", "delta": { "type": "text_delta", "text": "hi" } } }));
        assert!(step.events.is_empty(), "the whole assistant message carries the text");
    }

    #[test]
    fn a_subagent_s_tool_results_do_not_count_as_subagent_results_or_hand_backs() {
        let mut claude = started_subagent("t1", "call1");
        let hand_back = format!("{}\n<agent-message from=\"t1\">\n{}\n{}  done{}", HAND_BACK_HEADER, HAND_BACK_MARK, REPORT_START, AGENT_CLOSE);
        assert!(parse_hand_back(&hand_back).is_some(), "the text is a real hand-back");
        let step = claude.on_message(&json!({ "type": "user", "parent_tool_use_id": "call1",
            "tool_use_result": { "resolvedModel": "claude-x", "totalTokens": 5, "totalToolUseCount": 1 },
            "message": { "content": [
                { "type": "text", "text": hand_back },
                { "type": "tool_result", "tool_use_id": "call1", "content": "x" },
            ] } }));
        assert!(
            step.events.iter().all(|e| !matches!(e, SessionEvent::SubagentUpdated { .. })),
            "no model, report or end from a subagent's own message: {:?}",
            step.events
        );
        assert!(step.events.iter().all(|e| e.from_subagent() == Some("t1")));
    }

    /// A `can_use_tool` request for `tool` with extra request fields.
    fn can_use_with(claude: &mut ClaudeProtocol, id: &str, tool: &str, input: Value, extra: Value) -> Step {
        let mut request = json!({ "subtype": "can_use_tool", "tool_name": tool, "input": input });
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        claude.on_message(&json!({ "type": "control_request", "request_id": id, "request": request }))
    }

    fn asked_by(step: &Step) -> Option<Option<String>> {
        step.events.iter().find_map(|e| match e {
            SessionEvent::PermissionRequested { subagent_id, .. } | SessionEvent::QuestionAsked { subagent_id, .. } => {
                Some(subagent_id.clone())
            }
            _ => None,
        })
    }

    #[test]
    fn a_subagent_s_permission_request_names_it_by_agent_id() {
        let mut claude = started_subagent("t1", "call1");
        let step = can_use_with(&mut claude, "r1", "Bash", json!({ "command": "ls" }), json!({ "agent_id": "t1", "tool_use_id": "unseen" }));
        assert_eq!(asked_by(&step), Some(Some("t1".into())));
        // An agent id that differs from the task id is mapped through the
        // subagent's own messages.
        claude.on_message(&json!({ "type": "assistant", "parent_tool_use_id": "call1", "agent_id": "agent-7",
            "message": { "content": [{ "type": "text", "text": "working" }] } }));
        let step = can_use_with(&mut claude, "r2", "Bash", json!({ "command": "ls" }), json!({ "agent_id": "agent-7" }));
        assert_eq!(asked_by(&step), Some(Some("t1".into())));
        let step = can_use_with(&mut claude, "r3", "AskUserQuestion", ask_input(), json!({ "agent_id": "t1" }));
        assert!(matches!(&step.events[..], [SessionEvent::QuestionAsked { subagent_id: Some(id), .. }] if id == "t1"));
    }

    #[test]
    fn a_subagent_s_permission_request_names_it_by_its_tool_call() {
        let mut claude = started_subagent("t1", "call1");
        claude.on_message(&json!({ "type": "assistant", "parent_tool_use_id": "call1",
            "message": { "content": [{ "type": "tool_use", "id": "sub-call", "name": "Bash", "input": { "command": "ls" } }] } }));
        claude.on_message(&json!({ "type": "assistant", "parent_tool_use_id": null,
            "message": { "content": [{ "type": "tool_use", "id": "main-call", "name": "Bash", "input": { "command": "pwd" } }] } }));
        let step = can_use_with(&mut claude, "r1", "Bash", json!({ "command": "ls" }), json!({ "tool_use_id": "sub-call" }));
        assert_eq!(asked_by(&step), Some(Some("t1".into())));
        let step = can_use_with(&mut claude, "r2", "Bash", json!({ "command": "pwd" }), json!({ "tool_use_id": "main-call" }));
        assert_eq!(asked_by(&step), Some(None), "the main agent's own request is not tagged");
        let step = can_use_with(&mut claude, "r3", "AskUserQuestion", ask_input(), json!({ "tool_use_id": "sub-call" }));
        assert_eq!(asked_by(&step), Some(Some("t1".into())));
        // Answering works as for the main agent's requests.
        assert!(claude.respond_permission("r1", ALLOW).is_ok());
        assert!(claude.answer_question("r3", None).is_ok());
    }

    #[test]
    fn a_running_subagent_s_request_outlives_the_turn_and_ends_with_the_subagent() {
        let mut claude = started_subagent("t1", "call1");
        claude.prompt("go", &[]).unwrap();
        claude.on_message(&json!({ "type": "assistant", "parent_tool_use_id": "call1", "agent_id": "t1",
            "message": { "content": [{ "type": "tool_use", "id": "sub-call", "name": "Bash", "input": { "command": "ls" } }] } }));
        can_use_with(&mut claude, "sub", "Bash", json!({ "command": "ls" }), json!({ "tool_use_id": "sub-call" }));
        can_use_with(&mut claude, "main", "Bash", json!({ "command": "pwd" }), json!({}));
        let ended = claude.on_message(&json!({ "type": "result", "subtype": "success", "is_error": false }));
        assert!(ended.events.contains(&SessionEvent::PermissionResolved { request_id: "main".into() }));
        assert!(
            !ended.events.contains(&SessionEvent::PermissionResolved { request_id: "sub".into() }),
            "the background subagent still waits for the answer"
        );
        assert!(claude.pending_permissions.contains_key("sub"));

        let done = claude.on_message(&json!({ "type": "system", "subtype": "task_notification", "task_id": "t1",
            "status": "completed", "summary": "done" }));
        assert!(done.events.contains(&SessionEvent::PermissionResolved { request_id: "sub".into() }));
        assert!(claude.pending_permissions.is_empty());
        assert!(claude.request_subagents.is_empty());
        assert!(claude.subagent_tool_uses.is_empty(), "nothing is kept for an ended subagent");
        assert!(claude.agent_tasks.is_empty());
        assert!(claude.start_briefs.is_empty());
    }

    #[test]
    fn a_finished_subagent_s_request_ends_with_the_turn() {
        let mut claude = started_subagent("t1", "call1");
        claude.prompt("go", &[]).unwrap();
        claude.on_message(&json!({ "type": "system", "subtype": "task_updated", "task_id": "t1", "patch": { "status": "completed" } }));
        can_use_with(&mut claude, "late", "Bash", json!({ "command": "ls" }), json!({ "agent_id": "t1" }));
        let ended = claude.on_message(&json!({ "type": "result", "subtype": "success", "is_error": false }));
        assert!(ended.events.contains(&SessionEvent::PermissionResolved { request_id: "late".into() }));
    }

    #[test]
    fn later_messages_to_a_subagent_join_its_transcript_and_the_repeated_brief_does_not() {
        let mut claude = ClaudeProtocol::new();
        let start = claude.on_message(&json!({ "type": "system", "subtype": "task_started", "task_id": "t1", "tool_use_id": "call1",
            "description": "Look", "subagent_type": "Explore", "task_type": "local_agent", "prompt": "Look around" }));
        assert!(start.events.contains(&SessionEvent::SubagentPrompt { subagent_id: "t1".into(), text: "Look around".into() }));
        let user = |text: &str| json!({ "type": "user", "parent_tool_use_id": "call1", "agent_id": "t1",
            "message": { "content": [{ "type": "text", "text": text }] } });
        assert!(claude.on_message(&user("Look around")).events.is_empty(), "the first message repeats the brief");
        assert_eq!(
            claude.on_message(&user("Now check the tests")).events,
            vec![SessionEvent::SubagentPrompt { subagent_id: "t1".into(), text: "Now check the tests".into() }]
        );
        assert_eq!(
            claude.on_message(&user("Look around")).events.len(),
            1,
            "a later message with the brief's text is a message of its own"
        );
    }

    /// Replay `fixture` after the prompt the recorder sent, up to and with
    /// the first permission request. Lines `skip` matches are left out.
    fn replay_to_request(fixture: &str, skip: impl Fn(&Value) -> bool) -> (ClaudeProtocol, Vec<SessionEvent>) {
        let mut claude = ClaudeProtocol::new();
        let mut events = claude.prompt("Start a subagent that writes a file", &[]).unwrap().events;
        for line in fixture.lines() {
            let message: Value = serde_json::from_str(line).unwrap();
            if skip(&message) {
                continue;
            }
            events.extend(claude.on_message(&message).events);
            if matches!(events.last(), Some(SessionEvent::PermissionRequested { .. })) {
                break;
            }
        }
        (claude, events)
    }

    #[test]
    fn a_recorded_subagent_permission_request_names_the_subagent_and_can_be_answered() {
        // Recorded from 2.1.332: a foreground subagent's Write asks for
        // permission. The request carries `agent_id`, equal to the task id.
        let fixture = include_str!("fixtures/claude_subagent_permission.jsonl");
        let request: Value = fixture
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .find(|m| m.pointer("/request/subtype").and_then(Value::as_str) == Some("can_use_tool"))
            .unwrap();
        assert_eq!(request.pointer("/request/agent_id"), Some(&json!("a1f6acc35b021ea20")));

        let (mut claude, events) = replay_to_request(fixture, |_| false);
        let Some(SessionEvent::PermissionRequested { request_id, title, subagent_id, .. }) = events.last() else {
            panic!("expected a permission request, got {:?}", events.last());
        };
        assert_eq!(title, "Allow Write?");
        assert_eq!(subagent_id.as_deref(), Some("a1f6acc35b021ea20"));
        assert!(events.iter().any(|e| matches!(e,
            SessionEvent::SubagentUpdated { subagent_id, agent_type: Some(t), .. } if subagent_id == "a1f6acc35b021ea20" && t == "general-purpose")));

        let step = claude.respond_permission(request_id, ALLOW).unwrap();
        assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: request_id.clone() }]);
        assert_eq!(step.send[0].pointer("/response/request_id"), Some(&json!(request_id)));
        assert_eq!(step.send[0].pointer("/response/response/behavior"), Some(&json!("allow")));
        assert_eq!(step.send[0].pointer("/response/response/updatedInput/content"), Some(&json!("hi")));

        // The rest of the recording runs to the end of the turn.
        let mut rest = Vec::new();
        let mut after = false;
        for line in fixture.lines() {
            let message: Value = serde_json::from_str(line).unwrap();
            if after {
                rest.extend(claude.on_message(&message).events);
            }
            after |= message.pointer("/request/subtype").and_then(Value::as_str) == Some("can_use_tool");
        }
        assert!(matches!(rest.last(), Some(SessionEvent::TurnEnded { stop: TurnStop::Completed, .. })));
        assert!(rest.iter().any(|e| matches!(e,
            SessionEvent::ToolCallUpdate { status: ToolStatus::Completed, subagent_id: Some(id), .. } if id == "a1f6acc35b021ea20")));
        assert!(claude.request_subagents.is_empty() && claude.pending_permissions.is_empty());
    }

    #[test]
    fn a_recorded_subagent_request_is_named_by_agent_id_alone() {
        // Without the subagent's own tool call, `agent_id` still names it.
        let (_, events) = replay_to_request(include_str!("fixtures/claude_subagent_permission.jsonl"), |m| {
            str_at(m, "type") == Some("assistant") && m.get("parent_tool_use_id").is_some_and(|v| !v.is_null())
        });
        assert!(matches!(events.last(),
            Some(SessionEvent::PermissionRequested { subagent_id: Some(id), .. }) if id == "a1f6acc35b021ea20"));
    }
}
