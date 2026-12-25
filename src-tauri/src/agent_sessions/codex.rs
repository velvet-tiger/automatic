//! Codex's app-server protocol.
//!
//! Started as `codex app-server`: JSON-RPC 2.0, one message per line. The
//! full protocol exports with `codex app-server generate-json-schema --out
//! DIR`; `codex --help` marks it experimental. The shapes used here were
//! recorded from Codex CLI 0.172.0. The fixtures under `fixtures/codex_*`
//! are those recordings with private data removed. Their `config/read`
//! reply is written by hand, because a real one holds the user's config.
//!
//! The session:
//! 1. `initialize`, then the `initialized` notification.
//! 2. `account/read`. A null `account` with `requiresOpenaiAuth` means the
//!    user is not signed in, and the session stops there.
//! 3. `config/read` for the project folder, for the user's own developer
//!    instructions.
//! 4. `thread/start` in the project folder, or `thread/resume` to continue
//!    a saved thread. A prompt sent before the thread exists waits for it.
//! 5. `turn/start` per prompt. A message sent while a turn runs goes with
//!    `turn/steer` and joins that turn. A steer that misses the turn starts
//!    the next one. `turn/interrupt` cancels. The `input` of `turn/start`
//!    and `turn/steer` is a `text` item, which lists the path of every
//!    attached file's copy, then one `{type:"localImage", path}` item per
//!    attached image.
//!    Codex reads the attachments under its own sandbox without asking,
//!    so nothing is approved for them here.
//!
//! The permission mode sets `approvalPolicy`, `sandbox` and
//! `approvalsReviewer` on the thread, and again on every `turn/start`, which
//! keeps them for later turns. A mode picked mid-turn applies from the next
//! turn. `sandboxPolicy` is sent only when the sandbox changes, because it
//! replaces the user's own sandbox settings, such as network access.
//!
//! Usage: `account/rateLimits/read` once the account is known, then the
//! `account/rateLimits/updated` and `thread/tokenUsage/updated`
//! notifications. Codex sends one rate limit snapshot per limit id, so the
//! protocol keeps the latest of each and reports them all together. A
//! failed read is not shown: usage is extra.
//!
//! Codex asks for approval with server requests
//! (`item/commandExecution/requestApproval`,
//! `item/fileChange/requestApproval`), answered with `{decision}`. It asks
//! the user questions with `item/tool/requestUserInput` (marked
//! EXPERIMENTAL in 0.172.0): `{questions:[{id, header, question, options?,
//! isOther, isSecret}]}`, answered with `{answers:{<id>:{answers:[..]}}}`.
//! Every other server request gets an error reply, so Codex never waits on
//! one.
//!
//! Instructions: after `account/read`, `config/read` for the project
//! folder gives the user's own `developer_instructions`. `thread/start`
//! and `thread/resume` then send them with Automatic's question
//! instructions as `developerInstructions`, which replaces the setting.
//! See [`super::instructions`]. If `config/read` fails, the thread starts
//! without them, so the user's own setting is never lost.
//!
//! Subagents: each runs in a thread of its own, and Codex sends that
//! thread's notifications on the same connection, with its `threadId`.
//! They become [`SessionEvent::SubagentUpdated`], and the subagent's own
//! transcript: its reply and reasoning chunks, tool calls and results, and
//! the main agent's messages to it, tagged with the thread id. None of it
//! is part of the main transcript, so a subagent's `turn/completed` does
//! not end the user's turn. Its approvals and `requestUserInput` questions
//! reach the user tagged the same way. A question a subagent asks in a
//! message is not shown as a question card: its answer would go to the
//! main thread as the user's message. On the main thread, a `subAgentActivity` item (`kind` `started`,
//! `interacted`, `interrupted` or `completed`, with `agentThreadId` and
//! `agentPath`) marks a subagent's start and end. The older multi-agent
//! tools send `collabAgentToolCall` items instead.
//!
//! In a normal session Codex 0.172.0 does not use `requestUserInput`. It
//! asks in an `agentMessage` item with `delivery: "async"` and `questions:
//! [{title, options:[..]}]`, sends no `item/agentMessage/delta` for it,
//! waits a while, then ends the turn. The answer is the user's next
//! message: sent with `turn/steer` while the turn runs, or as a new turn
//! after it ends.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use serde_json::{json, Value};

use super::attachments::{self, Attachment};
use super::choice::ModelChoice;
use super::instructions;
use super::events::{
    capped_detail, check_answers, question_answered, Answers, CompactTrigger, PermissionOption, Question, QuestionOption,
    SessionEvent, SubagentChange, SubagentStatus, ToolStatus, TurnStop,
};
use super::mode::PermissionMode;
use super::session::{AgentProtocol, Step};
use super::usage::{codex_context, codex_limits, codex_plan};
use super::AgentKind;

/// The arguments that start Codex in this protocol.
pub fn codex_args() -> Vec<String> {
    vec!["app-server".to_string()]
}

/// The `input` of a `turn/start` or `turn/steer`: a `text` item that
/// lists every attached file's copy, then one `localImage` per image.
fn user_input(text: &str, attachments: &[Attachment]) -> Value {
    let mut input = vec![json!({ "type": "text", "text": attachments::text_with_paths(text, attachments) })];
    input.extend(
        attachments
            .iter()
            .filter(|a| a.image.is_some())
            .map(|a| json!({ "type": "localImage", "path": a.path })),
    );
    Value::Array(input)
}

/// JSON-RPC "method not found".
const METHOD_NOT_FOUND: i64 = -32601;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Initialize,
    AccountRead,
    ThreadStart,
    TurnStart,
    TurnInterrupt,
    TurnSteer,
    Compact,
}

/// An approval Codex is waiting on.
struct OpenApproval {
    /// The JSON-RPC id to answer, exactly as Codex sent it.
    rpc_id: Value,
    decisions: &'static [&'static str],
    /// The subagent thread that asked. `None`: the main thread.
    subagent: Option<String>,
}

/// A question Codex is waiting on.
struct OpenQuestion {
    /// The JSON-RPC id to answer, exactly as Codex sent it.
    rpc_id: Value,
    questions: Vec<Question>,
    /// The subagent thread that asked. `None`: the main thread.
    subagent: Option<String>,
}

/// The id of the `config/read` request. A string, so it never shifts the
/// numbered requests' ids.
const CONFIG_REQUEST_ID: &str = "automatic-config-read";

const COMMAND_DECISIONS: &[&str] = &["accept", "acceptForSession", "decline"];
const FILE_DECISIONS: &[&str] = &["accept", "acceptForSession", "decline"];

/// Codex app-server protocol state. See the module docs.
pub struct CodexProtocol {
    cwd: PathBuf,
    next_id: u64,
    pending: HashMap<u64, Pending>,
    thread_id: Option<String>,
    /// Set from the `turn/start` reply or `turn/started`, cleared at
    /// `turn/completed`.
    turn_id: Option<String>,
    /// A turn was requested and has not completed.
    turn_active: bool,
    /// Cancel was pressed before the turn id was known.
    interrupt_when_known: bool,
    /// A prompt sent before the thread existed, with its attachments.
    queued_prompt: Option<(String, Vec<Attachment>)>,
    /// Open approvals, by the request id shown to the GUI.
    approvals: HashMap<String, OpenApproval>,
    /// Open questions, by the request id shown to the GUI.
    questions: HashMap<String, OpenQuestion>,
    /// Questions Codex asked in an async message, by item id. They stay
    /// open after the turn ends: the answer is the user's next message.
    message_questions: HashMap<String, Vec<Question>>,
    /// Agent messages that streamed deltas, so their completed text is
    /// not shown twice. Cleared at the end of each turn.
    streamed_messages: HashSet<String>,
    /// The same for subagents' messages, by thread. Kept apart because a
    /// subagent's message can outlive the main turn it started in. Cleared
    /// at the end of that thread's turn.
    subagent_streamed: HashMap<String, HashSet<String>>,
    /// The message sent with each open `turn/steer`, by request id, to
    /// send as a new turn if the turn ended first.
    steers: HashMap<u64, (String, Vec<Attachment>)>,
    /// What each started command or file change will do, by item id.
    /// Approval requests name the item but may not repeat its details.
    item_actions: HashMap<String, String>,
    /// The user is not signed in; nothing more will be sent.
    blocked: bool,
    /// The thread to continue, instead of starting one.
    resume_thread: Option<String>,
    /// The model and effort for every turn. `turn/start` keeps them for
    /// later turns too, but sending them each time keeps a resumed thread
    /// on the same choice.
    choice: ModelChoice,
    /// The model and effort Codex reported when the thread started or
    /// resumed. A part the user sets back to `None` sends this value,
    /// because `turn/start` keeps an override for later turns.
    thread_choice: ModelChoice,
    /// A `turn/start` has sent a model, so leaving it out no longer
    /// returns to the thread's own.
    model_sent: bool,
    /// A `turn/start` has sent an effort.
    effort_sent: bool,
    /// The permission mode for the thread and the next turn.
    mode: PermissionMode,
    /// The `sandboxPolicy` type the thread runs with, once known.
    sandbox_sent: Option<&'static str>,
    /// A sandbox change sent with a `turn/start` Codex has not answered.
    sandbox_offered: Option<&'static str>,
    /// The id of the open `account/rateLimits/read`. A string, apart from
    /// the numbered requests, so it never shifts their ids.
    rate_limits_request: Option<String>,
    /// The id of the open `config/read`. A string, for the same reason.
    config_request: Option<String>,
    /// The latest rate limit snapshot for each limit id. Sorted, so the
    /// limits keep their order between updates.
    rate_limits: BTreeMap<String, Value>,
    /// The user asked for a compaction and its turn has not ended. A
    /// compaction without it is one Codex started by itself.
    compact_requested: bool,
    /// Automatic's instructions, sent after the user's own developer
    /// instructions when the thread starts or resumes.
    instructions: String,
}

impl CodexProtocol {
    /// `resume_thread` continues that thread instead of starting one.
    /// `choice` sets the model and effort; `None` parts keep Codex's own.
    /// `mode` sets the approval policy, sandbox and reviewer.
    /// `instructions` is Automatic's text for the agent, from
    /// [`instructions::session_instructions`].
    pub fn new(
        cwd: PathBuf,
        resume_thread: Option<String>,
        choice: ModelChoice,
        mode: PermissionMode,
        instructions: String,
    ) -> Self {
        Self {
            cwd,
            next_id: 0,
            pending: HashMap::new(),
            thread_id: None,
            turn_id: None,
            turn_active: false,
            interrupt_when_known: false,
            queued_prompt: None,
            approvals: HashMap::new(),
            questions: HashMap::new(),
            message_questions: HashMap::new(),
            streamed_messages: HashSet::new(),
            subagent_streamed: HashMap::new(),
            steers: HashMap::new(),
            item_actions: HashMap::new(),
            blocked: false,
            resume_thread,
            choice,
            thread_choice: ModelChoice::default(),
            model_sent: false,
            effort_sent: false,
            mode,
            sandbox_sent: None,
            sandbox_offered: None,
            rate_limits_request: None,
            config_request: None,
            rate_limits: BTreeMap::new(),
            compact_requested: false,
            instructions,
        }
    }

    /// The protocol for a session launched from `spec`: its folder, thread
    /// to resume, model choice, mode and instructions.
    pub fn from_spec(spec: &super::launch::LaunchSpec) -> Self {
        Self::new(spec.cwd.clone(), spec.resume.clone(), spec.choice.clone(), spec.mode, spec.instructions.clone())
    }

    fn request(&mut self, kind: Pending, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.pending.insert(self.next_id, kind);
        json!({ "jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params })
    }

    fn turn_start(&mut self, thread_id: &str, text: &str, attachments: &[Attachment]) -> Value {
        let mut params = json!({ "threadId": thread_id, "input": user_input(text, attachments) });
        let model = turn_value(&self.choice.model, &self.thread_choice.model, self.model_sent);
        if let Some(model) = model {
            params["model"] = json!(model);
            self.model_sent = true;
        }
        let effort = turn_value(&self.choice.effort, &self.thread_choice.effort, self.effort_sent);
        if let Some(effort) = effort {
            params["effort"] = json!(effort);
            self.effort_sent = true;
        }
        let codex = self.mode.codex();
        params["approvalPolicy"] = json!(codex.approval_policy);
        params["approvalsReviewer"] = json!(codex.reviewer);
        if self.sandbox_sent != Some(codex.sandbox_policy) {
            params["sandboxPolicy"] = json!({ "type": codex.sandbox_policy });
            self.sandbox_offered = Some(codex.sandbox_policy);
        }
        self.request(Pending::TurnStart, "turn/start", params)
    }

    /// Add a message to the running turn with `turn/steer`. Refused until
    /// Codex has said which turn runs.
    fn steer(&mut self, text: &str, attachments: &[Attachment]) -> Result<Value, String> {
        let (Some(thread_id), Some(turn_id)) = (self.thread_id.clone(), self.turn_id.clone()) else {
            return Err("Codex is still starting the turn. Send again in a moment.".into());
        };
        let message = self.request(
            Pending::TurnSteer,
            "turn/steer",
            json!({ "threadId": thread_id, "expectedTurnId": turn_id, "input": user_input(text, attachments) }),
        );
        self.steers.insert(self.next_id, (text.to_string(), attachments.to_vec()));
        Ok(message)
    }

    /// Close every question Codex asked in a message. A message the user
    /// types answers them, or passes over them.
    fn close_message_questions(&mut self) -> Vec<SessionEvent> {
        self.message_questions
            .drain()
            .map(|(request_id, _)| SessionEvent::PermissionResolved { request_id })
            .collect()
    }

    fn interrupt(&mut self) -> Option<Value> {
        let thread_id = self.thread_id.clone()?;
        let turn_id = self.turn_id.clone()?;
        Some(self.request(
            Pending::TurnInterrupt,
            "turn/interrupt",
            json!({ "threadId": thread_id, "turnId": turn_id }),
        ))
    }

    /// The answer to `config/read`: start or resume the thread. With the
    /// config read, the thread gets the user's own developer instructions
    /// followed by Automatic's. Without it, the thread gets neither, so a
    /// failed read never replaces the user's own setting.
    fn on_config_response(&mut self, message: &Value) -> Step {
        self.config_request = None;
        let developer_instructions = message.get("result").map(|result| {
            let user = result.pointer("/config/developer_instructions").and_then(Value::as_str);
            instructions::codex_developer_instructions(user, &self.instructions)
        });
        let cwd = self.cwd.to_string_lossy().into_owned();
        // Resuming sets the mode again, so a resumed thread runs in the
        // mode the record holds. Its turns are left out: Automatic shows
        // its own saved transcript.
        let codex = self.mode.codex();
        let mut params = json!({ "cwd": cwd, "approvalPolicy": codex.approval_policy,
                                 "sandbox": codex.sandbox_mode, "approvalsReviewer": codex.reviewer });
        if let Some(text) = developer_instructions {
            params["developerInstructions"] = json!(text);
        }
        let method = match &self.resume_thread {
            Some(thread_id) => {
                params["threadId"] = json!(thread_id);
                params["excludeTurns"] = json!(true);
                "thread/resume"
            }
            None => "thread/start",
        };
        self.sandbox_sent = Some(codex.sandbox_policy);
        // No model here: the reply's model and effort are then Codex's own
        // defaults, which "Default" returns to. Every turn sends the
        // chosen model.
        let mut step = Step::send(self.request(Pending::ThreadStart, method, params));
        step.send.push(self.rate_limits_read());
        step
    }

    /// Ask for the plan limits now, rather than at the first turn's update.
    fn rate_limits_read(&mut self) -> Value {
        let id = format!("automatic-rate-limits-{}", self.next_id);
        self.rate_limits_request = Some(id.clone());
        json!({ "jsonrpc": "2.0", "id": id, "method": "account/rateLimits/read" })
    }

    /// The answer to `account/rateLimits/read`. An error is not shown:
    /// usage is extra, and the updates during turns still arrive.
    fn on_rate_limits_response(&mut self, message: &Value) -> Step {
        self.rate_limits_request = None;
        let Some(result) = message.get("result") else {
            return Step::default();
        };
        // Every limit id when Codex lists them, else the main one.
        let snapshots: Vec<Value> = match result.get("rateLimitsByLimitId").and_then(Value::as_object) {
            Some(by_id) => by_id.values().cloned().collect(),
            None => result.get("rateLimits").into_iter().cloned().collect(),
        };
        self.rate_limits_updated(&snapshots).map(Step::event).unwrap_or_default()
    }

    /// Keep `snapshots` as the latest for their limit ids, and report every
    /// limit known. `None` when there is nothing to report.
    fn rate_limits_updated<'a>(&mut self, snapshots: impl IntoIterator<Item = &'a Value>) -> Option<SessionEvent> {
        for snapshot in snapshots {
            let id = str_at(snapshot, "limitId").unwrap_or("codex").to_string();
            self.rate_limits.insert(id, snapshot.clone());
        }
        // The main limit first: it is the one most users run into.
        let ordered = self
            .rate_limits
            .get("codex")
            .into_iter()
            .chain(self.rate_limits.iter().filter(|(id, _)| *id != "codex").map(|(_, s)| s));
        let mut plan = None;
        let mut limits = Vec::new();
        for snapshot in ordered {
            plan = plan.or_else(|| codex_plan(snapshot));
            limits.extend(codex_limits(snapshot));
        }
        (!limits.is_empty()).then_some(SessionEvent::UsageUpdated {
            plan,
            limits: Some(limits),
            context: None,
        })
    }

    fn on_response(&mut self, id: u64, message: &Value) -> Step {
        let Some(kind) = self.pending.remove(&id) else {
            return Step::default();
        };
        let steer = self.steers.remove(&id);
        if let Some(error) = message.get("error") {
            let text = str_at(error, "message").unwrap_or("unknown error").to_string();
            return self.on_error_response(kind, text, steer);
        }
        let result = message.get("result").unwrap_or(&Value::Null);
        match kind {
            Pending::Initialize => {
                let mut step = Step::send(json!({ "jsonrpc": "2.0", "method": "initialized" }));
                step.send.push(self.request(Pending::AccountRead, "account/read", json!({})));
                step
            }
            Pending::AccountRead => {
                let signed_out = result.get("account").is_none_or(Value::is_null)
                    && result.get("requiresOpenaiAuth").and_then(Value::as_bool).unwrap_or(false);
                if signed_out {
                    let mut events = vec![SessionEvent::AuthRequired {
                        hint: AgentKind::Codex.login_hint().to_string(),
                    }];
                    events.extend(self.block("Codex is not signed in"));
                    return Step { events, send: Vec::new() };
                }
                let id = CONFIG_REQUEST_ID.to_string();
                self.config_request = Some(id.clone());
                let cwd = self.cwd.to_string_lossy().into_owned();
                Step::send(json!({ "jsonrpc": "2.0", "id": id, "method": "config/read", "params": { "cwd": cwd } }))
            }
            Pending::ThreadStart => {
                let Some(thread_id) = result.pointer("/thread/id").and_then(Value::as_str) else {
                    let message = "Codex started a thread without an id";
                    let mut events = vec![SessionEvent::Error { message: message.into() }];
                    events.extend(self.block(message));
                    return Step { events, send: Vec::new() };
                };
                self.thread_id = Some(thread_id.to_string());
                self.thread_choice = ModelChoice {
                    model: str_at(result, "model").map(str::to_string),
                    effort: str_at(result, "reasoningEffort").map(str::to_string),
                };
                let mut step = Step::event(SessionEvent::Started {
                    agent_session_id: thread_id.to_string(),
                    model: str_at(result, "model").map(str::to_string),
                });
                if let Some((text, attachments)) = self.queued_prompt.take() {
                    let thread_id = thread_id.to_string();
                    step.send.push(self.turn_start(&thread_id, &text, &attachments));
                }
                step
            }
            Pending::TurnStart => {
                if let Some(sandbox) = self.sandbox_offered.take() {
                    self.sandbox_sent = Some(sandbox);
                }
                if let Some(turn_id) = result.pointer("/turn/id").and_then(Value::as_str) {
                    self.turn_id = Some(turn_id.to_string());
                }
                if self.interrupt_when_known {
                    self.interrupt_when_known = false;
                    if let Some(message) = self.interrupt() {
                        return Step::send(message);
                    }
                }
                Step::default()
            }
            Pending::TurnInterrupt => Step::default(),
            Pending::TurnSteer => Step::default(),
            // The compaction runs as a turn of its own. `turn/started`
            // gives its id, so Cancel works as for any turn.
            Pending::Compact => Step::default(),
        }
    }

    /// A completed agent message: its text, when no deltas showed it, and
    /// a question card for any questions it asks.
    fn message_completed(&mut self, item: &Value) -> Step {
        let id = str_at(item, "id").unwrap_or_default().to_string();
        let mut events = Vec::new();
        if !self.streamed_messages.remove(&id) {
            if let Some(text) = str_at(item, "text").filter(|t| !t.trim().is_empty()) {
                events.push(SessionEvent::MessageChunk { text: text.to_string(), subagent_id: None });
            }
        }
        if let Some(questions) = message_questions(item) {
            if !id.is_empty() {
                self.message_questions.insert(id.clone(), questions.clone());
                events.push(SessionEvent::QuestionAsked {
                    request_id: id,
                    questions,
                    answer_as_message: true,
                    subagent_id: None,
                });
            }
        }
        Step {
            events,
            send: Vec::new(),
        }
    }

    /// Answer a question Codex asked in a message, as the user's reply. A
    /// skipped one just closes.
    fn answer_message_question(&mut self, request_id: &str, answers: Option<Answers>) -> Result<Step, String> {
        let questions = &self.message_questions[request_id];
        // An answer is sent as the user's message, which the transcript
        // shows. A skip sends nothing, so it is recorded here.
        let Some(answers) = answers else {
            let skipped = question_answered(request_id, questions, None);
            self.message_questions.remove(request_id);
            return Ok(Step {
                events: vec![
                    skipped,
                    SessionEvent::PermissionResolved {
                        request_id: request_id.to_string(),
                    },
                ],
                send: Vec::new(),
            });
        };
        check_answers(questions, &answers)?;
        let text = answer_text(questions, &answers);
        if !self.turn_active {
            // `prompt` closes every message question, this one included.
            let mut step = self.prompt(&text, &[])?;
            step.events.insert(0, SessionEvent::UserPrompt { text, attachments: Vec::new(), origin: None });
            return Ok(step);
        }
        let steer = self.steer(&text, &[])?;
        self.message_questions.remove(request_id);
        Ok(Step {
            events: vec![
                SessionEvent::PermissionResolved {
                    request_id: request_id.to_string(),
                },
                SessionEvent::UserPrompt { text, attachments: Vec::new(), origin: None },
            ],
            send: vec![steer],
        })
    }

    /// Without a thread there is nothing to prompt: refuse further prompts,
    /// drop a prompt waiting for the thread, and end the turn it started.
    fn block(&mut self, reason: &str) -> Vec<SessionEvent> {
        self.blocked = true;
        self.queued_prompt = None;
        self.interrupt_when_known = false;
        if !self.turn_active {
            return Vec::new();
        }
        self.turn_active = false;
        vec![SessionEvent::TurnEnded {
            stop: TurnStop::Failed,
            message: Some(reason.to_string()),
        }]
    }

    /// `steer` is the message a refused `turn/steer` carried.
    fn on_error_response(&mut self, kind: Pending, text: String, steer: Option<(String, Vec<Attachment>)>) -> Step {
        let mut events = vec![SessionEvent::Error {
            message: format!("Codex refused {}: {}", describe(kind), text),
        }];
        if kind == Pending::Compact {
            self.turn_active = false;
            self.compact_requested = false;
            events.push(SessionEvent::TurnEnded {
                stop: TurnStop::Failed,
                message: Some(text),
            });
        } else if kind == Pending::TurnStart {
            self.turn_active = false;
            // The refused turn's sandbox change did not take.
            self.sandbox_offered = None;
            // A cancel pressed before this reply belongs to the failed
            // turn, not to the next one.
            self.interrupt_when_known = false;
            self.turn_id = None;
            events.push(SessionEvent::TurnEnded {
                stop: TurnStop::Failed,
                message: Some(text),
            });
        } else if matches!(kind, Pending::Initialize | Pending::AccountRead | Pending::ThreadStart) {
            events.extend(self.block(&text));
        } else if kind == Pending::TurnSteer {
            // The turn usually ended between the message and the steer.
            // Then the message starts the next turn instead.
            if let (Some((message, attachments)), false) = (steer, self.turn_active) {
                if let Ok(step) = self.prompt(&message, &attachments) {
                    return step;
                }
            }
        }
        Step {
            events,
            send: Vec::new(),
        }
    }

    /// The subagent thread a server request or notification comes from.
    /// `None` for the main thread, and before the main thread is known.
    fn subagent_thread(&self, params: &Value) -> Option<String> {
        let main = self.thread_id.as_deref()?;
        str_at(params, "threadId").filter(|thread| *thread != main).map(str::to_string)
    }

    fn on_server_request(&mut self, rpc_id: &Value, method: &str, params: &Value) -> Step {
        let subagent_id = self.subagent_thread(params);
        // The detail is the concrete action, from the request or the item
        // it names. `reason` is the model's own words and only explains.
        let item_action = str_at(params, "itemId").and_then(|id| self.item_actions.get(id)).cloned();
        let (title, action, decisions) = match method {
            "item/commandExecution/requestApproval" => (
                "Run this command?".to_string(),
                str_at(params, "command")
                    .map(str::to_string)
                    .or(item_action)
                    .map(|command| match str_at(params, "cwd") {
                        Some(cwd) => format!("{}\n\nin {}", command, cwd),
                        None => command,
                    }),
                COMMAND_DECISIONS,
            ),
            "item/fileChange/requestApproval" => {
                let grant = str_at(params, "grantRoot")
                    .map(|root| format!("Write access to everything under {} for the rest of this session", root));
                let action = match (grant, item_action) {
                    (Some(grant), Some(changes)) => Some(format!("{}\n\n{}", grant, changes)),
                    (grant, changes) => grant.or(changes),
                };
                ("Allow these file changes?".to_string(), action, FILE_DECISIONS)
            }
            "item/tool/requestUserInput" => match parse_questions(params) {
                Some(questions) => {
                    let request_id = request_key(rpc_id);
                    self.questions.insert(
                        request_id.clone(),
                        OpenQuestion {
                            rpc_id: rpc_id.clone(),
                            questions: questions.clone(),
                            subagent: subagent_id.clone(),
                        },
                    );
                    return Step::event(SessionEvent::QuestionAsked {
                        request_id,
                        questions,
                        answer_as_message: false,
                        subagent_id,
                    });
                }
                // Nothing to ask: answer at once so Codex does not wait.
                None => return Step::send(json!({ "jsonrpc": "2.0", "id": rpc_id, "result": { "answers": {} } })),
            },
            other => {
                return Step::send(json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "error": {
                        "code": METHOD_NOT_FOUND,
                        "message": format!("Automatic does not support '{}'", other),
                    },
                }));
            }
        };
        let request_id = request_key(rpc_id);
        self.approvals.insert(
            request_id.clone(),
            OpenApproval {
                rpc_id: rpc_id.clone(),
                decisions,
                subagent: subagent_id.clone(),
            },
        );
        let detail = action.unwrap_or_else(|| {
            "Codex did not say exactly what this will do. Deny it unless you expected it.".to_string()
        });
        let detail = match other_params(params) {
            Some(rest) => format!("{}\n\nOther input:\n{}", detail, rest),
            None => detail,
        };
        let (detail, complete) = capped_detail(detail);
        Step::event(SessionEvent::PermissionRequested {
            request_id,
            title,
            detail,
            reason: str_at(params, "reason").map(str::to_string),
            options: decisions.iter().map(|d| decision_option(d)).collect(),
            complete,
            subagent_id,
        })
    }

    /// Keep what a started command or file change will do, for an
    /// approval request that names the item, and forget it once the item
    /// completes.
    fn track_item_action(&mut self, method: &str, params: &Value) {
        let Some(item) = params.get("item") else {
            return;
        };
        match method {
            "item/started" => {
                if let (Some(id), Some(action)) = (str_at(item, "id"), item_action(item)) {
                    self.item_actions.insert(id.to_string(), action);
                }
            }
            "item/completed" => {
                if let Some(id) = str_at(item, "id") {
                    self.item_actions.remove(id);
                }
            }
            _ => {}
        }
    }

    /// The events a subagent thread's notification adds to the subagent's
    /// own transcript, tagged with `thread`. The same items as the main
    /// thread's, read the same way.
    fn subagent_transcript(&mut self, thread: &str, method: &str, params: &Value) -> Vec<SessionEvent> {
        let tag = Some(thread.to_string());
        match method {
            "item/agentMessage/delta" => {
                if let Some(id) = str_at(params, "itemId") {
                    self.subagent_streamed.entry(thread.to_string()).or_default().insert(id.to_string());
                }
                delta_text(params).map(|text| SessionEvent::MessageChunk { text, subagent_id: tag }).into_iter().collect()
            }
            "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => {
                delta_text(params).map(|text| SessionEvent::ThoughtChunk { text, subagent_id: tag }).into_iter().collect()
            }
            "item/started" => params.get("item").and_then(|item| tool_call(item, tag)).into_iter().collect(),
            "item/completed" => {
                let Some(item) = params.get("item") else {
                    return Vec::new();
                };
                match str_at(item, "type") {
                    Some("agentMessage") => {
                        let streamed = str_at(item, "id")
                            .is_some_and(|id| self.subagent_streamed.get_mut(thread).is_some_and(|ids| ids.remove(id)));
                        str_at(item, "text")
                            .filter(|text| !streamed && !text.trim().is_empty())
                            .map(|text| SessionEvent::MessageChunk { text: text.to_string(), subagent_id: tag })
                            .into_iter()
                            .collect()
                    }
                    Some("userMessage") => user_message_text(item)
                        .map(|text| SessionEvent::SubagentPrompt { subagent_id: thread.to_string(), text })
                        .into_iter()
                        .collect(),
                    _ => tool_update(item, tag).into_iter().collect(),
                }
            }
            _ => Vec::new(),
        }
    }

    /// A notification's step, followed by the withdrawal of the open
    /// requests of every subagent it reports as ended. Nothing answers
    /// those any more, and the end of the subagent's turn is their end.
    fn on_notification(&mut self, method: &str, params: &Value) -> Step {
        let mut step = self.notification_step(method, params);
        let ended: Vec<String> = step
            .events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::SubagentUpdated { subagent_id, status, .. } if *status != SubagentStatus::Running => {
                    Some(subagent_id.clone())
                }
                _ => None,
            })
            .collect();
        for thread in ended {
            self.subagent_streamed.remove(&thread);
            step.events.extend(self.withdraw_requests(|asker| asker == Some(thread.as_str())));
        }
        step
    }

    /// Close the open approvals and questions whose asker `matches`, and
    /// report each as resolved.
    fn withdraw_requests(&mut self, matches: impl Fn(Option<&str>) -> bool) -> Vec<SessionEvent> {
        let approvals: Vec<String> =
            self.approvals.iter().filter(|(_, a)| matches(a.subagent.as_deref())).map(|(id, _)| id.clone()).collect();
        let questions: Vec<String> =
            self.questions.iter().filter(|(_, q)| matches(q.subagent.as_deref())).map(|(id, _)| id.clone()).collect();
        for id in &approvals {
            self.approvals.remove(id);
        }
        for id in &questions {
            self.questions.remove(id);
        }
        approvals
            .into_iter()
            .chain(questions)
            .map(|request_id| SessionEvent::PermissionResolved { request_id })
            .collect()
    }

    fn notification_step(&mut self, method: &str, params: &Value) -> Step {
        // A subagent runs in a thread of its own, and Codex sends its
        // notifications on the same connection. They describe the
        // subagent and fill its own transcript, never the user's
        // conversation. Its approvals still reach the user, so their
        // resolution and the details of its commands are handled as the
        // main thread's.
        if let Some(thread) = self.subagent_thread(params) {
            if method != "serverRequest/resolved" {
                self.track_item_action(method, params);
                let mut events: Vec<SessionEvent> = subagent_notification(&thread, method, params).into_iter().collect();
                events.extend(self.subagent_transcript(&thread, method, params));
                return Step { events, send: Vec::new() };
            }
        }
        match method {
            "turn/started" => {
                if let Some(turn_id) = params.pointer("/turn/id").and_then(Value::as_str) {
                    self.turn_id = Some(turn_id.to_string());
                }
                // A compaction's turn id comes only from here, so a cancel
                // pressed before it is sent now.
                if self.interrupt_when_known && self.turn_id.is_some() {
                    self.interrupt_when_known = false;
                    if let Some(message) = self.interrupt() {
                        return Step::send(message);
                    }
                }
                Step::default()
            }
            "item/agentMessage/delta" => {
                if let Some(id) = str_at(params, "itemId") {
                    self.streamed_messages.insert(id.to_string());
                }
                chunk(params, |text| SessionEvent::MessageChunk { text, subagent_id: None })
            }
            "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => {
                chunk(params, |text| SessionEvent::ThoughtChunk { text, subagent_id: None })
            }
            "item/started" => {
                let Some(item) = params.get("item") else {
                    return Step::default();
                };
                self.track_item_action(method, params);
                if str_at(item, "type") == Some("subAgentActivity") {
                    return subagent_activity(item).map(Step::event).unwrap_or_default();
                }
                if str_at(item, "type") == Some("contextCompaction") {
                    // The user's own was reported when they asked for it.
                    return if self.compact_requested {
                        Step::default()
                    } else {
                        Step::event(SessionEvent::CompactingChanged { active: true })
                    };
                }
                tool_call(item, None).map(Step::event).unwrap_or_default()
            }
            "item/completed" => {
                let Some(item) = params.get("item") else {
                    return Step::default();
                };
                self.track_item_action(method, params);
                if str_at(item, "type") == Some("agentMessage") {
                    return self.message_completed(item);
                }
                if str_at(item, "type") == Some("collabAgentToolCall") {
                    return Step {
                        events: collab_agents(item),
                        send: Vec::new(),
                    };
                }
                if str_at(item, "type") == Some("contextCompaction") {
                    let trigger = if self.compact_requested { CompactTrigger::Manual } else { CompactTrigger::Auto };
                    return Step::event(SessionEvent::Compacted {
                        trigger,
                        tokens_before: None,
                        tokens_after: None,
                    });
                }
                tool_update(item, None).map(Step::event).unwrap_or_default()
            }
            "serverRequest/resolved" => {
                let key = params.get("requestId").map(request_key).unwrap_or_default();
                let approval = self.approvals.remove(&key).is_some();
                let question = self.questions.remove(&key).is_some();
                if approval || question {
                    Step::event(SessionEvent::PermissionResolved { request_id: key })
                } else {
                    Step::default()
                }
            }
            "turn/completed" => {
                self.turn_active = false;
                self.compact_requested = false;
                self.turn_id = None;
                self.interrupt_when_known = false;
                self.item_actions.clear();
                self.streamed_messages.clear();
                // A subagent's requests stay open: it runs on after the
                // main turn, in a turn of its own, and its turn's end
                // withdraws them. Nothing in the recordings shows Codex
                // resolving them when the main turn ends.
                let mut events = self.withdraw_requests(|asker| asker.is_none());
                events.push(turn_ended(params.get("turn").unwrap_or(&Value::Null)));
                Step {
                    events,
                    send: Vec::new(),
                }
            }
            "account/rateLimits/updated" => self
                .rate_limits_updated(params.get("rateLimits"))
                .map(Step::event)
                .unwrap_or_default(),
            "thread/tokenUsage/updated" => codex_context(params)
                .map(|context| {
                    Step::event(SessionEvent::UsageUpdated {
                        plan: None,
                        limits: None,
                        context: Some(context),
                    })
                })
                .unwrap_or_default(),
            "error" => {
                let message = params
                    .pointer("/error/message")
                    .or_else(|| params.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("Codex reported an error")
                    .to_string();
                Step::event(SessionEvent::Error { message })
            }
            _ => Step::default(),
        }
    }
}

impl AgentProtocol for CodexProtocol {
    fn start(&mut self) -> Step {
        Step::send(self.request(
            Pending::Initialize,
            "initialize",
            json!({ "clientInfo": { "name": "automatic", "title": "Automatic", "version": env!("CARGO_PKG_VERSION") } }),
        ))
    }

    fn prompt(&mut self, text: &str, attachments: &[Attachment]) -> Result<Step, String> {
        // Files alone are a message: the agent gets their paths and images.
        if text.trim().is_empty() && attachments.is_empty() {
            return Err("The message is empty".into());
        }
        if self.blocked {
            return Err("This Codex session cannot take messages. Start a new one.".into());
        }
        if self.turn_active {
            let steer = self.steer(text, attachments)?;
            return Ok(Step {
                events: self.close_message_questions(),
                send: vec![steer],
            });
        }
        self.turn_active = true;
        let mut step = Step {
            events: self.close_message_questions(),
            send: Vec::new(),
        };
        step.events.push(SessionEvent::TurnStarted);
        match self.thread_id.clone() {
            Some(thread_id) => step.send.push(self.turn_start(&thread_id, text, attachments)),
            None => self.queued_prompt = Some((text.to_string(), attachments.to_vec())),
        }
        Ok(step)
    }

    fn cancel(&mut self) -> Step {
        if !self.turn_active {
            return Step::default();
        }
        if self.thread_id.is_none() {
            // The turn never reached Codex.
            self.queued_prompt = None;
            self.turn_active = false;
            return Step::event(SessionEvent::TurnEnded {
                stop: TurnStop::Cancelled,
                message: None,
            });
        }
        match self.interrupt() {
            Some(message) => Step::send(message),
            None => {
                self.interrupt_when_known = true;
                Step::default()
            }
        }
    }

    fn respond_permission(&mut self, request_id: &str, option_id: &str) -> Result<Step, String> {
        let approval = self
            .approvals
            .get(request_id)
            .ok_or_else(|| format!("No open permission request '{}'", request_id))?;
        if !approval.decisions.contains(&option_id) {
            return Err(format!("Unknown permission option '{}'", option_id));
        }
        let approval = self.approvals.remove(request_id).expect("checked above");
        Ok(Step {
            events: vec![SessionEvent::PermissionResolved {
                request_id: request_id.to_string(),
            }],
            send: vec![json!({
                "jsonrpc": "2.0",
                "id": approval.rpc_id,
                "result": { "decision": option_id },
            })],
        })
    }

    /// A skipped question goes back with no answers, which Codex reads as
    /// the user declining to answer.
    fn answer_question(&mut self, request_id: &str, answers: Option<Answers>) -> Result<Step, String> {
        if self.message_questions.contains_key(request_id) {
            return self.answer_message_question(request_id, answers);
        }
        let open = self
            .questions
            .get(request_id)
            .ok_or_else(|| format!("No open question '{}'", request_id))?;
        if let Some(answers) = &answers {
            check_answers(&open.questions, answers)?;
        }
        let open = self.questions.remove(request_id).expect("checked above");
        let answered = question_answered(request_id, &open.questions, answers.as_ref());
        let by_id: serde_json::Map<String, Value> = answers
            .unwrap_or_default()
            .into_iter()
            .map(|(id, chosen)| {
                let chosen: Vec<String> = chosen.into_iter().filter(|s| !s.trim().is_empty()).collect();
                (id, json!({ "answers": chosen }))
            })
            .collect();
        Ok(Step {
            events: vec![
                answered,
                SessionEvent::PermissionResolved {
                    request_id: request_id.to_string(),
                },
            ],
            send: vec![json!({ "jsonrpc": "2.0", "id": open.rpc_id, "result": { "answers": by_id } })],
        })
    }

    /// Codex reads the mode when a turn starts, so the change goes out with
    /// the next `turn/start`. Before the thread exists, it goes out with
    /// `thread/start`.
    fn set_mode(&mut self, mode: PermissionMode) -> Step {
        if let Err(message) = mode.check(AgentKind::Codex) {
            return Step::event(SessionEvent::Error { message });
        }
        if mode == self.mode {
            return Step::default();
        }
        self.mode = mode;
        Step::event(SessionEvent::ModeChanged {
            mode,
            next_turn: self.turn_active,
        })
    }

    /// Codex reads the model and effort when a turn starts, so the change
    /// is kept for the next `turn/start` and reported at once.
    fn compact(&mut self) -> Result<Step, String> {
        if self.blocked {
            return Err("This Codex session cannot take messages. Start a new one.".into());
        }
        if self.turn_active {
            return Err("Wait until the turn ends to compact the conversation".into());
        }
        let Some(thread_id) = self.thread_id.clone() else {
            return Err("Wait until Codex has started".into());
        };
        self.turn_active = true;
        self.compact_requested = true;
        // An open question stays open: compacting does not answer it.
        Ok(Step {
            events: vec![SessionEvent::TurnStarted, SessionEvent::CompactingChanged { active: true }],
            send: vec![self.request(Pending::Compact, "thread/compact/start", json!({ "threadId": thread_id }))],
        })
    }

    fn set_choice(&mut self, choice: ModelChoice) -> Result<Step, String> {
        choice.check(AgentKind::Codex)?;
        if choice == self.choice {
            return Ok(Step::default());
        }
        self.choice = choice;
        Ok(Step::event(SessionEvent::ChoiceChanged {
            model: self.choice.model.clone(),
            effort: self.choice.effort.clone(),
            next_turn: self.turn_active,
        }))
    }

    fn on_message(&mut self, message: &Value) -> Step {
        let method = str_at(message, "method");
        let id = message.get("id");
        match (method, id) {
            (Some(method), Some(id)) => {
                let params = message.get("params").unwrap_or(&Value::Null);
                self.on_server_request(id, method, params)
            }
            (Some(method), None) => {
                let params = message.get("params").unwrap_or(&Value::Null);
                self.on_notification(method, params)
            }
            (None, Some(id)) => match id.as_u64() {
                Some(id) => self.on_response(id, message),
                None if id.as_str().is_some() && id.as_str() == self.rate_limits_request.as_deref() => {
                    self.on_rate_limits_response(message)
                }
                None if id.as_str().is_some() && id.as_str() == self.config_request.as_deref() => {
                    self.on_config_response(message)
                }
                None => Step::default(),
            },
            (None, None) => Step::default(),
        }
    }
}

fn describe(kind: Pending) -> &'static str {
    match kind {
        Pending::Initialize => "to start",
        Pending::AccountRead => "to read the account",
        Pending::ThreadStart => "to start a thread",
        Pending::TurnStart => "the message",
        Pending::TurnInterrupt => "to cancel",
        Pending::TurnSteer => "your answer",
        Pending::Compact => "to compact the conversation",
    }
}

/// A JSON-RPC id as a string key. Codex uses numbers; strings pass through.
/// The questions in an async agent message: `questions: [{title,
/// options: [label]}]`. Each takes one option or a typed answer.
fn message_questions(item: &Value) -> Option<Vec<Question>> {
    let questions: Vec<Question> = item
        .get("questions")?
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(i, q)| {
            let options = q
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|label| QuestionOption {
                            label: label.to_string(),
                            description: None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(Question {
                id: i.to_string(),
                header: String::new(),
                question: str_at(q, "title")?.to_string(),
                options,
                multi_select: false,
                allow_other: true,
                secret: false,
            })
        })
        .collect();
    (!questions.is_empty()).then_some(questions)
}

/// The user's answers as one message: one line per question.
fn answer_text(questions: &[Question], answers: &Answers) -> String {
    questions
        .iter()
        .filter_map(|q| {
            let chosen: Vec<&str> = answers.get(&q.id)?.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            // "Which colour? Blue", but "Colour preference: Blue".
            let separator = if q.question.trim_end().ends_with(['?', ':']) { " " } else { ": " };
            Some(format!("{}{}{}", q.question.trim_end(), separator, chosen.join(", ")))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The questions in a `requestUserInput` request, or `None` when it has
/// none this code can read.
fn parse_questions(params: &Value) -> Option<Vec<Question>> {
    let questions: Vec<Question> = params
        .get("questions")?
        .as_array()?
        .iter()
        .filter_map(|q| {
            let options = q
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|o| {
                            Some(QuestionOption {
                                label: str_at(o, "label")?.to_string(),
                                description: str_at(o, "description").filter(|d| !d.is_empty()).map(str::to_string),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let flag = |key: &str| q.get(key).and_then(Value::as_bool).unwrap_or(false);
            Some(Question {
                id: str_at(q, "id")?.to_string(),
                header: str_at(q, "header").unwrap_or_default().to_string(),
                question: str_at(q, "question")?.to_string(),
                // A question with no options can only take a typed answer.
                allow_other: flag("isOther") || options.is_empty(),
                options,
                multi_select: false,
                secret: flag("isSecret"),
            })
        })
        .collect();
    (!questions.is_empty()).then_some(questions)
}

fn request_key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn decision_option(decision: &str) -> PermissionOption {
    match decision {
        "accept" => PermissionOption::new(decision, "Allow", true),
        "acceptForSession" => PermissionOption::new(decision, "Allow for this session", true),
        _ => PermissionOption::new(decision, "Deny", false),
    }
}

fn chunk(params: &Value, make: impl Fn(String) -> SessionEvent) -> Step {
    delta_text(params).map(|text| Step::event(make(text))).unwrap_or_default()
}

/// The text of a delta notification. `None` when it is empty.
fn delta_text(params: &Value) -> Option<String> {
    str_at(params, "delta").filter(|text| !text.is_empty()).map(str::to_string)
}

/// The text of a `userMessage` item: its text parts, joined. `None` when
/// it has none.
fn user_message_text(item: &Value) -> Option<String> {
    let text: Vec<&str> = item
        .get("content")?
        .as_array()?
        .iter()
        .filter(|part| str_at(part, "type") == Some("text"))
        .filter_map(|part| str_at(part, "text"))
        .collect();
    let text = text.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

/// The longest subagent title taken from its prompt, in characters.
const SUBAGENT_TITLE_CHARS: usize = 60;

/// A notification from a subagent's own thread, as a change to that
/// subagent: what it runs now, its final reply, or its end. Its reasoning
/// and reply chunks are left out.
fn subagent_notification(thread: &str, method: &str, params: &Value) -> Option<SessionEvent> {
    let mut change = SubagentChange::new(thread);
    match method {
        "item/started" => match tool_call(params.get("item")?, None)? {
            SessionEvent::ToolCall { name, title, .. } => {
                change.activity = Some(if title.is_empty() { name } else { title });
            }
            _ => return None,
        },
        "item/completed" => {
            let item = params.get("item")?;
            if str_at(item, "type") != Some("agentMessage") {
                return None;
            }
            change.report = str_at(item, "text").filter(|t| !t.trim().is_empty()).map(str::to_string);
            change.report.as_ref()?;
        }
        "turn/completed" => {
            change.status = match params.pointer("/turn/status").and_then(Value::as_str) {
                Some("interrupted") => SubagentStatus::Stopped,
                Some("failed") => SubagentStatus::Failed,
                _ => SubagentStatus::Completed,
            };
        }
        _ => return None,
    }
    Some(change.into_event())
}

/// A `subAgentActivity` item on the main thread: a subagent started,
/// finished or was interrupted. `agentPath` names it, such as
/// `/root/list_count`.
fn subagent_activity(item: &Value) -> Option<SessionEvent> {
    let mut change = SubagentChange::new(str_at(item, "agentThreadId")?);
    match str_at(item, "kind")? {
        "started" => {
            change.title = str_at(item, "agentPath")
                .and_then(|path| path.rsplit('/').next())
                .and_then(title_from_name);
        }
        "completed" => change.status = SubagentStatus::Completed,
        "interrupted" => change.status = SubagentStatus::Stopped,
        // "interacted": the main agent messaged it. Nothing to show.
        _ => return None,
    }
    Some(change.into_event())
}

/// The subagents a finished `collabAgentToolCall` started or reported on.
/// Codex's older multi-agent tools use these in place of
/// `subAgentActivity`: `spawnAgent` names the new thread in
/// `receiverThreadIds`, and any call can carry `agentsStates`.
fn collab_agents(item: &Value) -> Vec<SessionEvent> {
    let mut changes: Vec<SubagentChange> = Vec::new();
    if str_at(item, "tool") == Some("spawnAgent") && str_at(item, "status") == Some("completed") {
        let title = str_at(item, "prompt").and_then(title_from_prompt);
        for thread in item.get("receiverThreadIds").and_then(Value::as_array).into_iter().flatten() {
            if let Some(thread) = thread.as_str() {
                let mut change = SubagentChange::new(thread);
                change.title = title.clone();
                changes.push(change);
            }
        }
    }
    for (thread, state) in item.get("agentsStates").and_then(Value::as_object).into_iter().flatten() {
        let status = match state.get("status").and_then(Value::as_str) {
            Some("pendingInit" | "running") => SubagentStatus::Running,
            Some("completed") => SubagentStatus::Completed,
            Some("errored") => SubagentStatus::Failed,
            Some("interrupted" | "shutdown") => SubagentStatus::Stopped,
            // "notFound", or a status this code does not know.
            _ => continue,
        };
        let report = state.get("message").and_then(Value::as_str).filter(|m| !m.trim().is_empty());
        match changes.iter_mut().find(|c| c.subagent_id == *thread) {
            Some(change) => {
                change.status = status;
                change.report = report.map(str::to_string);
            }
            None => {
                let mut change = SubagentChange::new(thread.as_str());
                change.status = status;
                change.report = report.map(str::to_string);
                changes.push(change);
            }
        }
    }
    changes.into_iter().map(SubagentChange::into_event).collect()
}

/// A title from a subagent's name, such as `list_count` to "List count".
fn title_from_name(name: &str) -> Option<String> {
    let spaced = name.replace(['_', '-'], " ");
    let mut chars = spaced.trim().chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// A title from the first line of a subagent's prompt, cut short.
fn title_from_prompt(prompt: &str) -> Option<String> {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(match line.char_indices().nth(SUBAGENT_TITLE_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_string(),
    })
}

/// A tool-like item starting: a command, a file change, an MCP tool call or
/// a web search, tagged with `subagent_id`. Messages and reasoning arrive
/// as deltas instead.
fn tool_call(item: &Value, subagent_id: Option<String>) -> Option<SessionEvent> {
    let id = str_at(item, "id")?.to_string();
    let (name, title) = match str_at(item, "type")? {
        "commandExecution" => ("Shell".to_string(), str_at(item, "command").unwrap_or_default().to_string()),
        "fileChange" => ("Edit files".to_string(), changed_paths(item)),
        "mcpToolCall" => (
            str_at(item, "tool").unwrap_or("MCP tool").to_string(),
            str_at(item, "server").unwrap_or_default().to_string(),
        ),
        "webSearch" => ("Web search".to_string(), str_at(item, "query").unwrap_or_default().to_string()),
        _ => return None,
    };
    Some(SessionEvent::ToolCall {
        tool_call_id: id,
        name,
        title,
        subagent_id,
    })
}

/// A tool-like item finishing, tagged with `subagent_id`.
fn tool_update(item: &Value, subagent_id: Option<String>) -> Option<SessionEvent> {
    let kind = str_at(item, "type")?;
    if !matches!(kind, "commandExecution" | "fileChange" | "mcpToolCall" | "webSearch") {
        return None;
    }
    let status = match str_at(item, "status") {
        Some("declined") => ToolStatus::Declined,
        Some("failed") => ToolStatus::Failed,
        _ if item.get("exitCode").and_then(Value::as_i64).is_some_and(|c| c != 0) => ToolStatus::Failed,
        _ => ToolStatus::Completed,
    };
    let output = str_at(item, "aggregatedOutput")
        .map(str::to_string)
        .or_else(|| item.get("exitCode").and_then(Value::as_i64).map(|c| format!("exit code {}", c)))
        .unwrap_or_default();
    Some(SessionEvent::ToolCallUpdate {
        tool_call_id: str_at(item, "id")?.to_string(),
        status,
        output,
        subagent_id,
    })
}

/// What a command or file change item will do: the command, or each
/// changed path with its diff.
fn item_action(item: &Value) -> Option<String> {
    match str_at(item, "type")? {
        "commandExecution" => str_at(item, "command").map(str::to_string),
        "fileChange" => {
            let changes = item.get("changes")?.as_array()?;
            let text = changes
                .iter()
                .map(|c| {
                    let path = str_at(c, "path").unwrap_or("(no path)");
                    match str_at(c, "diff") {
                        Some(diff) if !diff.is_empty() => format!("{}\n{}", path, diff),
                        _ => path.to_string(),
                    }
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

/// Approval request fields the card shows already, or that only identify
/// or time the request. `commandActions` restates `command`;
/// `availableDecisions` and `proposedExecpolicyAmendment` describe answers
/// Automatic does not offer (it offers only [`COMMAND_DECISIONS`] and
/// [`FILE_DECISIONS`]); `reason` is shown as the reason.
const APPROVAL_FIELDS_SHOWN: &[&str] = &[
    "command",
    "cwd",
    "grantRoot",
    "reason",
    "commandActions",
    "availableDecisions",
    "proposedExecpolicyAmendment",
    "threadId",
    "turnId",
    "itemId",
    "kind",
    "startedAtMs",
    "environmentId",
];

/// Every other field of an approval request, pretty-printed, so a field
/// Codex adds later is shown rather than approved unseen.
fn other_params(params: &Value) -> Option<String> {
    let rest: serde_json::Map<String, Value> = params
        .as_object()?
        .iter()
        .filter(|(key, _)| !APPROVAL_FIELDS_SHOWN.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    (!rest.is_empty()).then(|| serde_json::to_string_pretty(&Value::Object(rest)).unwrap_or_default())
}

fn changed_paths(item: &Value) -> String {
    item.get("changes")
        .and_then(Value::as_array)
        .map(|changes| {
            changes
                .iter()
                .filter_map(|c| str_at(c, "path"))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn turn_ended(turn: &Value) -> SessionEvent {
    let (stop, message) = match str_at(turn, "status") {
        Some("interrupted") => (TurnStop::Cancelled, None),
        Some("failed") => (
            TurnStop::Failed,
            Some(
                turn.pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("The turn failed")
                    .to_string(),
            ),
        ),
        _ => (TurnStop::Completed, None),
    };
    SessionEvent::TurnEnded { stop, message }
}

/// The value a `turn/start` sends for one part of the choice: the user's,
/// else the thread's own once an override was sent, since Codex keeps an
/// override for later turns. `None`: leave the field out.
fn turn_value<'a>(chosen: &'a Option<String>, thread: &'a Option<String>, sent_before: bool) -> Option<&'a String> {
    chosen.as_ref().or(if sent_before { thread.as_ref() } else { None })
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::agent_sessions::events::{main_transcript_json, AnsweredQuestion};
    use crate::agent_sessions::usage::{ContextUsage, UsageLimit};

    /// Stands in for the rendered session instructions.
    const OURS: &str = "Automatic's instructions for this session.";

    /// Replay a recording. Starts the protocol and sends `prompt` first, as
    /// the recorder did, so request ids line up with the recorded replies.
    fn replay(fixture: &str, prompt: &str) -> (CodexProtocol, Vec<SessionEvent>, Vec<Value>) {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let mut events = Vec::new();
        let mut sent = protocol.start().send;
        let step = protocol.prompt(prompt, &[]).unwrap();
        events.extend(step.events);
        sent.extend(step.send);
        for line in fixture.lines() {
            let message: Value = serde_json::from_str(line).expect("fixture line is JSON");
            let step = protocol.on_message(&message);
            events.extend(step.events);
            sent.extend(step.send);
        }
        (protocol, events, sent)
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

    fn methods(sent: &[Value]) -> Vec<&str> {
        sent.iter().filter_map(|m| str_at(m, "method")).collect()
    }

    #[test]
    fn a_recorded_reply_names_the_session_from_its_opening_words() {
        let (_, recorded, _) = replay(include_str!("fixtures/codex_accept.jsonl"), "go");
        let mut events = vec![SessionEvent::UserPrompt { text: "go".into(), attachments: vec![], origin: None }];
        events.extend(recorded);
        let fresh = crate::agent_sessions::transcript::SessionRecord::new("s1", AgentKind::Codex, "proj", "/work/proj", &ModelChoice::default(), PermissionMode::Ask, "t0");
        let asked = crate::agent_sessions::naming::asked_after(&fresh, &[], &events);
        assert_eq!(asked, vec![crate::agent_sessions::naming::NamingInput { message: "go".into(), opening: "Creating the file now.".into() }]);
    }

    #[test]
    fn accepted_command_runs_through_the_whole_session() {
        let (protocol, events, sent) = replay(include_str!("fixtures/codex_accept.jsonl"), "go");
        assert_eq!(
            methods(&sent),
            vec!["initialize", "initialized", "account/read", "config/read", "thread/start", "account/rateLimits/read", "turn/start"]
        );
        assert_eq!(sent[3]["params"]["cwd"], "/work/proj");
        assert_eq!(sent[4]["params"]["cwd"], "/work/proj");
        assert!(matches!(&events[1], SessionEvent::Started { model: Some(_), .. }));
        let permission = events.iter().find_map(|e| match e {
            SessionEvent::PermissionRequested { detail, options, .. } => Some((detail, options)),
            _ => None,
        });
        let (detail, options) = permission.expect("a command approval");
        assert!(detail.contains("touch codex.txt"));
        assert_eq!(options.len(), 3);
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::ToolCallUpdate { status: ToolStatus::Completed, .. }
        )));
        assert!(text_of(&events).ends_with("done"));
        assert_eq!(
            events.last(),
            Some(&SessionEvent::TurnEnded {
                stop: TurnStop::Completed,
                message: None
            })
        );
        assert!(protocol.approvals.is_empty(), "the resolved notice closed the approval");
        assert!(!protocol.turn_active);
    }

    #[test]
    fn declined_command_is_reported_as_declined() {
        let (_, events, _) = replay(include_str!("fixtures/codex_decline.jsonl"), "go");
        assert!(events.iter().any(|e| matches!(
            e,
            SessionEvent::ToolCallUpdate { status: ToolStatus::Declined, .. }
        )));
        assert!(text_of(&events).ends_with("blocked"));
    }

    #[test]
    fn read_only_is_refused_with_one_error_and_no_change() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let step = protocol.set_mode(PermissionMode::ReadOnly);
        assert!(step.send.is_empty());
        assert!(matches!(&step.events[..], [SessionEvent::Error { message }] if message.contains("Read only")));
        assert_eq!(protocol.mode, PermissionMode::Ask);
    }

    #[test]
    fn interrupted_turn_ends_as_cancelled() {
        let (_, events, _) = replay(include_str!("fixtures/codex_interrupt.jsonl"), "go");
        assert_eq!(
            events.last(),
            Some(&SessionEvent::TurnEnded {
                stop: TurnStop::Cancelled,
                message: None
            })
        );
    }

    /// The `config/read` reply, with the user's own developer instructions.
    fn config_reply(user_instructions: Option<&str>) -> Value {
        json!({ "id": CONFIG_REQUEST_ID, "result": { "config": { "developer_instructions": user_instructions }, "origins": {} } })
    }

    /// Answer `account/read` as signed in, then `config/read` with no
    /// developer instructions. Returns the step that starts the thread.
    fn signed_in(protocol: &mut CodexProtocol) -> Step {
        let step = protocol.on_message(&json!({ "id": 2, "result": { "account": { "type": "chatgpt" } } }));
        assert_eq!(methods(&step.send), vec!["config/read"]);
        protocol.on_message(&config_reply(None))
    }

    #[test]
    fn the_thread_gets_the_users_instructions_then_the_question_instructions() {
        for resume in [None, Some("thread-9".to_string())] {
            let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), resume, ModelChoice::default(), PermissionMode::Ask, OURS.into());
            protocol.start();
            protocol.on_message(&json!({ "id": 1, "result": {} }));
            let read = protocol.on_message(&json!({ "id": 2, "result": { "account": { "type": "chatgpt" } } }));
            assert_eq!(read.send[0]["params"]["cwd"], "/work/proj", "the project's own config layers count");
            let step = protocol.on_message(&config_reply(Some("Be brief.")));
            assert_eq!(
                step.send[0]["params"]["developerInstructions"],
                instructions::codex_developer_instructions(Some("Be brief."), OURS)
            );
        }
    }

    #[test]
    fn a_session_from_a_launch_spec_sends_its_instructions() {
        let spec = crate::agent_sessions::launch::launch_spec(
            AgentKind::Codex,
            PathBuf::from("/bin/codex"),
            std::path::Path::new("/work/proj"),
            None,
            &ModelChoice::default(),
            PermissionMode::Ask,
            OURS.into(),
        )
        .unwrap();
        let mut protocol = CodexProtocol::from_spec(&spec);
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let step = signed_in(&mut protocol);
        assert_eq!(step.send[0]["params"]["developerInstructions"], OURS);
    }

    #[test]
    fn a_failed_config_read_starts_the_thread_without_replacing_the_users_instructions() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        protocol.on_message(&json!({ "id": 2, "result": { "account": { "type": "chatgpt" } } }));
        let step = protocol.on_message(&json!({ "id": CONFIG_REQUEST_ID, "error": { "code": -32601, "message": "unknown method" } }));
        assert_eq!(methods(&step.send), vec!["thread/start", "account/rateLimits/read"]);
        assert!(step.send[0]["params"].get("developerInstructions").is_none());
        assert!(step.events.is_empty(), "the failure is not shown");
    }

    #[test]
    fn signed_out_account_stops_the_session_with_a_login_hint() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let step = protocol.on_message(&json!({
            "id": 2,
            "result": { "account": null, "userId": null, "requiresOpenaiAuth": true, "workspaceRouting": null },
        }));
        assert!(matches!(step.events.as_slice(), [SessionEvent::AuthRequired { .. }]));
        assert!(step.send.is_empty());
        assert!(protocol.prompt("hi", &[]).is_err());
    }

    fn approval_detail(step: &Step) -> (String, Option<String>) {
        match step.events.as_slice() {
            [SessionEvent::PermissionRequested { detail, reason, .. }] => (detail.clone(), reason.clone()),
            other => panic!("expected one permission request, got {:?}", other),
        }
    }

    #[test]
    fn file_change_approval_shows_paths_and_diffs_not_just_the_reason() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.on_message(&json!({ "method": "item/started", "params": { "item": {
            "type": "fileChange", "id": "i1", "status": "inProgress",
            "changes": [{ "path": "src/a.rs", "kind": { "type": "update" }, "diff": "-x\n+y" }] } } }));
        let step = protocol.on_message(&json!({ "id": 3, "method": "item/fileChange/requestApproval",
            "params": { "itemId": "i1", "threadId": "t", "turnId": "u", "reason": "tidy up", "startedAtMs": 1 } }));
        assert_eq!(approval_detail(&step), ("src/a.rs\n-x\n+y".to_string(), Some("tidy up".to_string())));
    }

    #[test]
    fn an_approval_with_no_concrete_action_says_so() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let step = protocol.on_message(&json!({ "id": 4, "method": "item/commandExecution/requestApproval",
            "params": { "itemId": "unknown", "threadId": "t", "turnId": "u", "reason": "harmless", "startedAtMs": 1 } }));
        let (detail, reason) = approval_detail(&step);
        assert!(detail.starts_with("Codex did not say"), "{}", detail);
        assert_eq!(reason.as_deref(), Some("harmless"));
    }

    #[test]
    fn a_prompt_waiting_for_the_thread_fails_when_signed_out() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.prompt("hi", &[]).unwrap();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let step = protocol.on_message(&json!({ "id": 2, "result": { "account": null, "requiresOpenaiAuth": true } }));
        assert!(matches!(
            step.events.as_slice(),
            [SessionEvent::AuthRequired { .. }, SessionEvent::TurnEnded { stop: TurnStop::Failed, .. }]
        ));
        assert!(protocol.queued_prompt.is_none());
    }

    #[test]
    fn a_turn_carries_local_images_and_lists_every_attachment() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let attached = [
            Attachment {
                name: "shot.png".into(),
                path: PathBuf::from("/a/1-shot.png"),
                image: Some(attachments::Image { media_type: "image/png", data: "QUJD".into() }),
            },
            Attachment { name: "notes.txt".into(), path: PathBuf::from("/a/2-notes.txt"), image: None },
        ];
        // Sent before the thread exists, so it waits and keeps its files.
        assert!(protocol.prompt("Look", &attached).unwrap().send.is_empty());
        protocol.thread_id = Some("t".into());
        let (text, files) = protocol.queued_prompt.take().unwrap();
        let turn = protocol.turn_start("t", &text, &files);
        assert_eq!(
            turn["params"]["input"],
            json!([
                { "type": "text", "text": "Look\n\nThe user attached these files:\n- /a/1-shot.png\n- /a/2-notes.txt" },
                { "type": "localImage", "path": "/a/1-shot.png" },
            ])
        );
    }

    #[test]
    fn a_turn_of_files_alone_is_sent_and_lists_them() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.thread_id = Some("t".into());
        let attached = [Attachment {
            name: "shot.png".into(),
            path: PathBuf::from("/a/1-shot.png"),
            image: Some(attachments::Image { media_type: "image/png", data: "QUJD".into() }),
        }];
        let step = protocol.prompt("", &attached).unwrap();
        assert_eq!(
            step.send[0]["params"]["input"],
            json!([
                { "type": "text", "text": "The user attached these files:\n- /a/1-shot.png" },
                { "type": "localImage", "path": "/a/1-shot.png" },
            ])
        );
        assert!(protocol.prompt("  ", &[]).is_err());
    }

    #[test]
    fn a_cancel_does_not_carry_over_after_turn_start_fails() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.thread_id = Some("t".into());
        protocol.prompt("one", &[]).unwrap();
        protocol.cancel();
        protocol.on_message(&json!({ "id": 1, "error": { "code": -1, "message": "busy" } }));
        protocol.prompt("two", &[]).unwrap();
        let step = protocol.on_message(&json!({ "id": 2, "result": { "turn": { "id": "u2" } } }));
        assert!(step.send.is_empty(), "the second turn must not be interrupted");
    }

    #[test]
    fn approval_answer_echoes_the_rpc_id_and_checks_the_option() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.on_message(&json!({
            "id": 0,
            "method": "item/commandExecution/requestApproval",
            "params": { "command": "ls", "itemId": "i", "threadId": "t", "turnId": "u", "startedAtMs": 1 },
        }));
        assert!(protocol.respond_permission("0", "allow").is_err(), "not a Codex decision");
        let step = protocol.respond_permission("0", "decline").unwrap();
        assert_eq!(step.send, vec![json!({ "jsonrpc": "2.0", "id": 0, "result": { "decision": "decline" } })]);
        assert!(protocol.respond_permission("0", "decline").is_err(), "answered once only");
    }

    #[test]
    fn unsupported_server_request_gets_an_error_reply() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let step = protocol.on_message(&json!({ "id": 7, "method": "mcpServer/elicitation/request", "params": {} }));
        assert_eq!(step.send[0]["id"], 7);
        assert_eq!(step.send[0]["error"]["code"], METHOD_NOT_FOUND);
    }

    #[test]
    fn cancel_before_the_turn_id_is_known_interrupts_once_it_arrives() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.thread_id = Some("t".into());
        protocol.prompt("hi", &[]).unwrap();
        assert_eq!(protocol.cancel(), Step::default());
        let step = protocol.on_message(&json!({ "id": 1, "result": { "turn": { "id": "u" } } }));
        assert_eq!(methods(&step.send), vec!["turn/interrupt"]);
        assert_eq!(step.send[0]["params"], json!({ "threadId": "t", "turnId": "u" }));
    }

    #[test]
    fn a_second_message_waits_until_the_turn_is_known() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.prompt("first", &[]).unwrap();
        // No thread yet, so no turn to steer.
        assert!(protocol.prompt("second", &[]).is_err());
        // Cancelling before the thread exists drops the queued prompt.
        assert!(matches!(
            protocol.cancel().events.as_slice(),
            [SessionEvent::TurnEnded { stop: TurnStop::Cancelled, .. }]
        ));
        assert!(protocol.prompt("third", &[]).is_ok());
    }

    #[test]
    fn approval_fields_the_card_does_not_show_are_listed() {
        let params = json!({ "command": "ls", "cwd": "/p", "threadId": "t", "itemId": "i",
            "commandActions": [], "networkAccess": true });
        assert_eq!(other_params(&params).as_deref(), Some("{\n  \"networkAccess\": true\n}"));
        assert_eq!(other_params(&json!({ "command": "ls", "cwd": "/p" })), None);
    }

    #[test]
    fn a_resumed_session_continues_its_thread_with_the_same_policy() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), Some("thread-9".into()), ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let step = signed_in(&mut protocol);
        assert_eq!(methods(&step.send), vec!["thread/resume", "account/rateLimits/read"]);
        let params = &step.send[0]["params"];
        assert_eq!(params["threadId"], "thread-9");
        assert_eq!(params["approvalPolicy"], "untrusted");
        assert_eq!(params["sandbox"], "workspace-write");
        assert_eq!(params["approvalsReviewer"], "user");
        let started = protocol.on_message(&json!({ "id": 3, "result": { "thread": { "id": "thread-9" }, "model": "m" } }));
        assert_eq!(
            started.events,
            vec![SessionEvent::Started { agent_session_id: "thread-9".into(), model: Some("m".into()) }]
        );
    }

    #[test]
    fn the_chosen_model_and_effort_reach_every_turn_but_not_the_thread() {
        let choice = ModelChoice { model: Some("gpt-x".into()), effort: Some("high".into()) };
        for resume in [None, Some("thread-9".to_string())] {
            let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), resume, choice.clone(), PermissionMode::Ask, OURS.into());
            protocol.start();
            protocol.on_message(&json!({ "id": 1, "result": {} }));
            let thread = signed_in(&mut protocol);
            assert!(thread.send[0]["params"].get("model").is_none(), "the thread reports Codex's defaults");
            protocol.on_message(&json!({ "id": 3, "result": { "thread": { "id": "thread-9" } } }));
            for text in ["one", "two"] {
                let turn = protocol.prompt(text, &[]).unwrap();
                assert_eq!(methods(&turn.send), vec!["turn/start"]);
                assert_eq!(turn.send[0]["params"]["model"], "gpt-x");
                assert_eq!(turn.send[0]["params"]["effort"], "high");
                let id = turn.send[0]["id"].as_u64().unwrap();
                protocol.on_message(&json!({ "id": id, "result": { "turn": { "id": "t" } } }));
                protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "t", "status": "completed" } } }));
            }
        }
    }

    #[test]
    fn the_default_choice_leaves_codex_settings_alone() {
        let (_, _, sent) = replay(include_str!("fixtures/codex_accept.jsonl"), "go");
        for message in &sent {
            assert!(message["params"].get("model").is_none());
            assert!(message["params"].get("effort").is_none());
        }
    }

    /// A protocol whose thread has started, and the `thread/start` it sent.
    fn ready(mode: PermissionMode, resume: Option<&str>) -> (CodexProtocol, Value) {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), resume.map(str::to_string), ModelChoice::default(), mode, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let thread = signed_in(&mut protocol);
        protocol.on_message(&json!({ "id": 3, "result": { "thread": { "id": "t" } } }));
        (protocol, thread.send[0]["params"].clone())
    }

    /// Start a turn and answer its `turn/start`. Returns the params sent.
    fn turn(protocol: &mut CodexProtocol, accepted: bool) -> Value {
        let step = protocol.prompt("go", &[]).unwrap();
        assert_eq!(methods(&step.send), vec!["turn/start"]);
        let id = step.send[0]["id"].as_u64().unwrap();
        if accepted {
            protocol.on_message(&json!({ "id": id, "result": { "turn": { "id": "u" } } }));
            protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "u", "status": "completed" } } }));
        } else {
            protocol.on_message(&json!({ "id": id, "error": { "code": -1, "message": "busy" } }));
        }
        step.send[0]["params"].clone()
    }

    #[test]
    fn the_thread_starts_and_resumes_in_the_chosen_mode() {
        for resume in [None, Some("thread-9")] {
            let (_, params) = ready(PermissionMode::Auto, resume);
            assert_eq!(params["approvalPolicy"], "on-request");
            assert_eq!(params["sandbox"], "workspace-write");
            assert_eq!(params["approvalsReviewer"], "auto_review");
            let (_, params) = ready(PermissionMode::AllowAll, resume);
            assert_eq!(params["approvalPolicy"], "never");
            assert_eq!(params["sandbox"], "danger-full-access");
            assert_eq!(params["approvalsReviewer"], "user");
        }
    }

    #[test]
    fn turns_carry_the_policy_and_only_a_changed_sandbox() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let first = turn(&mut protocol, true);
        assert_eq!(first["approvalPolicy"], "untrusted");
        assert_eq!(first["approvalsReviewer"], "user");
        assert!(first.get("sandboxPolicy").is_none(), "the thread already has this sandbox");

        // Auto keeps the sandbox, so it is not sent.
        protocol.set_mode(PermissionMode::Auto);
        let auto = turn(&mut protocol, true);
        assert_eq!(auto["approvalPolicy"], "on-request");
        assert_eq!(auto["approvalsReviewer"], "auto_review");
        assert!(auto.get("sandboxPolicy").is_none());

        protocol.set_mode(PermissionMode::Plan);
        let plan = turn(&mut protocol, true);
        assert_eq!(plan["sandboxPolicy"], json!({ "type": "readOnly" }));
        assert!(turn(&mut protocol, true).get("sandboxPolicy").is_none(), "sent once, then kept");
    }

    #[test]
    fn a_sandbox_change_is_sent_again_after_a_refused_turn() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        protocol.set_mode(PermissionMode::AllowAll);
        assert_eq!(turn(&mut protocol, false)["sandboxPolicy"], json!({ "type": "dangerFullAccess" }));
        assert_eq!(turn(&mut protocol, true)["sandboxPolicy"], json!({ "type": "dangerFullAccess" }));
        assert!(turn(&mut protocol, true).get("sandboxPolicy").is_none());
    }

    fn choice(model: Option<&str>, effort: Option<&str>) -> ModelChoice {
        ModelChoice { model: model.map(str::to_string), effort: effort.map(str::to_string) }
    }

    /// A protocol whose thread started on model `gpt-a` at `medium` effort.
    fn ready_on_gpt_a() -> CodexProtocol {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        signed_in(&mut protocol);
        protocol.on_message(&json!({ "id": 3, "result": { "thread": { "id": "t" }, "model": "gpt-a", "reasoningEffort": "medium" } }));
        protocol
    }

    #[test]
    fn a_choice_picked_mid_turn_applies_from_the_next_turn() {
        let mut protocol = ready_on_gpt_a();
        assert_eq!(
            protocol.set_choice(choice(Some("gpt-b"), None)).unwrap().events,
            vec![SessionEvent::ChoiceChanged { model: Some("gpt-b".into()), effort: None, next_turn: false }]
        );
        protocol.prompt("go", &[]).unwrap();
        let step = protocol.set_choice(choice(Some("gpt-b"), Some("high"))).unwrap();
        assert_eq!(
            step.events,
            vec![SessionEvent::ChoiceChanged { model: Some("gpt-b".into()), effort: Some("high".into()), next_turn: true }]
        );
        assert!(step.send.is_empty(), "Codex has no mid-turn change");
        assert_eq!(protocol.set_choice(choice(Some("gpt-b"), Some("high"))).unwrap(), Step::default());
    }

    #[test]
    fn a_new_choice_reaches_the_next_turn() {
        let mut protocol = ready_on_gpt_a();
        let first = turn(&mut protocol, true);
        assert!(first.get("model").is_none() && first.get("effort").is_none(), "no override until one is chosen");
        protocol.set_choice(choice(Some("gpt-b"), Some("high"))).unwrap();
        let second = turn(&mut protocol, true);
        assert_eq!((&second["model"], &second["effort"]), (&json!("gpt-b"), &json!("high")));
    }

    #[test]
    fn going_back_to_default_sends_the_threads_own_values() {
        // turn/start keeps an override for later turns, so leaving the
        // fields out would stay on gpt-b at high.
        let mut protocol = ready_on_gpt_a();
        protocol.set_choice(choice(Some("gpt-b"), Some("high"))).unwrap();
        turn(&mut protocol, true);
        protocol.set_choice(ModelChoice::default()).unwrap();
        let back = turn(&mut protocol, true);
        assert_eq!((&back["model"], &back["effort"]), (&json!("gpt-a"), &json!("medium")));
    }

    #[test]
    fn an_unsafe_choice_is_refused() {
        let mut protocol = ready_on_gpt_a();
        assert!(protocol.set_choice(choice(Some("--yolo"), None)).is_err());
        assert!(turn(&mut protocol, true).get("model").is_none());
    }

    #[test]
    fn a_mode_picked_mid_turn_applies_from_the_next_turn() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        assert_eq!(
            protocol.set_mode(PermissionMode::AcceptEdits).events,
            vec![SessionEvent::ModeChanged { mode: PermissionMode::AcceptEdits, next_turn: false }]
        );
        protocol.prompt("go", &[]).unwrap();
        let step = protocol.set_mode(PermissionMode::Plan);
        assert_eq!(step.events, vec![SessionEvent::ModeChanged { mode: PermissionMode::Plan, next_turn: true }]);
        assert!(step.send.is_empty(), "Codex has no mid-turn change");
        assert_eq!(protocol.set_mode(PermissionMode::Plan), Step::default(), "the same mode is not a change");
    }

    #[test]
    fn a_recorded_switch_to_allow_all_runs_the_next_command_without_asking() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Auto, OURS.into());
        let mut sent = protocol.start().send;
        sent.extend(protocol.prompt("ok", &[]).unwrap().send);
        let mut events = Vec::new();
        let mut turns_done = 0;
        for line in include_str!("fixtures/codex_mode.jsonl").lines() {
            let message: Value = serde_json::from_str(line).unwrap();
            let step = protocol.on_message(&message);
            events.extend(step.events);
            sent.extend(step.send);
            if str_at(&message, "method") == Some("turn/completed") {
                turns_done += 1;
                if turns_done == 1 {
                    events.extend(protocol.set_mode(PermissionMode::AllowAll).events);
                    sent.extend(protocol.prompt("touch", &[]).unwrap().send);
                }
            }
        }
        let thread = sent.iter().find(|m| str_at(m, "method") == Some("thread/start")).unwrap();
        assert_eq!(thread["params"]["approvalsReviewer"], "auto_review");
        let turns: Vec<&Value> = sent.iter().filter(|m| str_at(m, "method") == Some("turn/start")).collect();
        assert!(turns[0]["params"].get("sandboxPolicy").is_none());
        assert_eq!(turns[1]["params"]["sandboxPolicy"], json!({ "type": "dangerFullAccess" }));
        assert_eq!(turns[1]["params"]["approvalPolicy"], "never");

        assert!(events.contains(&SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false }));
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. } | SessionEvent::Error { .. })));
        assert!(events.iter().any(|e| matches!(e, SessionEvent::ToolCallUpdate { status: ToolStatus::Completed, .. })));
        let ended = events.iter().filter(|e| matches!(e, SessionEvent::TurnEnded { stop: TurnStop::Completed, .. })).count();
        assert_eq!(ended, 2);
    }

    fn user_input(id: u64) -> Value {
        json!({ "id": id, "method": "item/tool/requestUserInput", "params": {
            "threadId": "t", "turnId": "u", "itemId": "i", "isBlocking": true,
            "questions": [
                { "id": "colour", "header": "Colour", "question": "Which colour?", "isOther": false, "isSecret": false,
                  "options": [{ "label": "Red", "description": "Warm" }, { "label": "Blue", "description": "" }] },
                { "id": "token", "header": "Token", "question": "Paste the token", "isSecret": true, "options": null },
            ],
        } })
    }

    fn answers(pairs: &[(&str, &[&str])]) -> Answers {
        pairs.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
    }

    #[test]
    fn request_user_input_becomes_a_question_and_answers_go_back_by_id() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let step = protocol.on_message(&user_input(9));
        let [SessionEvent::QuestionAsked { request_id, questions, .. }] = step.events.as_slice() else {
            panic!("expected a question, got {:?}", step.events);
        };
        assert_eq!(request_id, "9");
        assert_eq!(questions[0].id, "colour");
        assert!(!questions[0].allow_other);
        assert_eq!(questions[0].options[1].description, None, "an empty description is dropped");
        assert!(questions[1].secret);
        assert!(questions[1].allow_other, "a question with no options takes typed text");

        assert!(protocol.answer_question("9", Some(answers(&[("colour", &["Red"])]))).is_err());
        let step = protocol
            .answer_question("9", Some(answers(&[("colour", &["Red"]), ("token", &["abc"])])))
            .unwrap();
        assert_eq!(
            step.events,
            vec![
                SessionEvent::QuestionAnswered {
                    request_id: "9".into(),
                    questions: vec![
                        AnsweredQuestion {
                            header: "Colour".into(),
                            question: "Which colour?".into(),
                            answers: vec!["Red".into()],
                            secret: false,
                        },
                        AnsweredQuestion {
                            header: "Token".into(),
                            question: "Paste the token".into(),
                            answers: vec![],
                            secret: true,
                        },
                    ],
                    skipped: false,
                },
                SessionEvent::PermissionResolved { request_id: "9".into() },
            ]
        );
        assert_eq!(
            step.send,
            vec![json!({ "jsonrpc": "2.0", "id": 9, "result": { "answers": {
                "colour": { "answers": ["Red"] }, "token": { "answers": ["abc"] } } } })]
        );
        assert!(protocol.answer_question("9", None).is_err(), "answered once only");
    }

    #[test]
    fn a_skipped_question_goes_back_with_no_answers() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.on_message(&user_input(9));
        let step = protocol.answer_question("9", None).unwrap();
        assert!(matches!(step.events.as_slice(), [SessionEvent::QuestionAnswered { skipped: true, .. }, _]), "{:?}", step.events);
        assert_eq!(step.send, vec![json!({ "jsonrpc": "2.0", "id": 9, "result": { "answers": {} } })]);
    }

    #[test]
    fn questions_close_when_codex_resolves_them_or_the_turn_ends() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.on_message(&user_input(9));
        let step = protocol.on_message(&json!({ "method": "serverRequest/resolved", "params": { "threadId": "t", "requestId": 9 } }));
        assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "9".into() }]);

        protocol.on_message(&user_input(10));
        let step = protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "u", "status": "completed" } } }));
        assert!(step.events.contains(&SessionEvent::PermissionResolved { request_id: "10".into() }), "{:?}", step.events);
        assert!(protocol.questions.is_empty());
    }

    #[test]
    fn an_empty_question_request_is_answered_at_once() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        let step = protocol.on_message(&json!({ "id": 7, "method": "item/tool/requestUserInput", "params": { "questions": [] } }));
        assert!(step.events.is_empty());
        assert_eq!(step.send, vec![json!({ "jsonrpc": "2.0", "id": 7, "result": { "answers": {} } })]);
    }

    /// The async question Codex 0.172.0 sent in the live test, trimmed.
    pub(crate) fn asking_message() -> Value {
        json!({ "method": "item/completed", "params": { "threadId": "t", "turnId": "u", "item": {
            "type": "agentMessage", "id": "call_1", "text": "Colour preference\n- Red\n- Blue",
            "phase": "final_answer", "delivery": "async",
            "questions": [{ "title": "Colour preference", "options": ["Red", "Blue"] }],
        } } })
    }

    /// A protocol with a thread and a running turn `u`.
    pub(crate) fn mid_turn() -> CodexProtocol {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.thread_id = Some("t".into());
        protocol.prompt("ask me", &[]).unwrap();
        protocol.on_message(&json!({ "id": 1, "result": { "turn": { "id": "u" } } }));
        protocol
    }

    #[test]
    fn an_async_message_shows_its_text_and_asks_its_questions() {
        let mut protocol = mid_turn();
        let step = protocol.on_message(&asking_message());
        let [SessionEvent::MessageChunk { text, .. }, SessionEvent::QuestionAsked { request_id, questions, answer_as_message, .. }] =
            step.events.as_slice()
        else {
            panic!("expected the text and a question, got {:?}", step.events);
        };
        assert_eq!(text, "Colour preference\n- Red\n- Blue");
        assert_eq!(request_id, "call_1");
        assert!(answer_as_message);
        assert_eq!(questions[0].question, "Colour preference");
        assert_eq!(questions[0].options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), ["Red", "Blue"]);
        assert!(questions[0].allow_other);
    }

    #[test]
    fn a_streamed_message_is_not_shown_twice() {
        let mut protocol = mid_turn();
        protocol.on_message(&json!({ "method": "item/agentMessage/delta",
            "params": { "threadId": "t", "turnId": "u", "itemId": "m1", "delta": "Hello" } }));
        let step = protocol.on_message(&json!({ "method": "item/completed", "params": { "item": {
            "type": "agentMessage", "id": "m1", "text": "Hello", "questions": null } } }));
        assert!(step.events.is_empty(), "{:?}", step.events);
    }

    #[test]
    fn an_answer_mid_turn_steers_the_turn() {
        let mut protocol = mid_turn();
        protocol.on_message(&asking_message());
        let step = protocol.answer_question("call_1", Some(answers(&[("0", &["Blue"])]))).unwrap();
        assert_eq!(
            step.events,
            vec![
                SessionEvent::PermissionResolved { request_id: "call_1".into() },
                SessionEvent::UserPrompt { text: "Colour preference: Blue".into(), attachments: vec![], origin: None },
            ]
        );
        assert_eq!(methods(&step.send), vec!["turn/steer"]);
        assert_eq!(
            step.send[0]["params"],
            json!({ "threadId": "t", "expectedTurnId": "u", "input": [{ "type": "text", "text": "Colour preference: Blue" }] })
        );
    }

    #[test]
    fn the_question_outlives_the_turn_and_the_answer_starts_the_next_one() {
        let mut protocol = mid_turn();
        protocol.on_message(&asking_message());
        let step = protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "u", "status": "completed" } } }));
        assert!(
            !step.events.contains(&SessionEvent::PermissionResolved { request_id: "call_1".into() }),
            "a message question stays open: {:?}",
            step.events
        );
        let step = protocol.answer_question("call_1", Some(answers(&[("0", &["Blue"])]))).unwrap();
        assert_eq!(step.events[0], SessionEvent::UserPrompt { text: "Colour preference: Blue".into(), attachments: vec![], origin: None });
        assert!(step.events.contains(&SessionEvent::PermissionResolved { request_id: "call_1".into() }));
        assert!(step.events.contains(&SessionEvent::TurnStarted));
        assert_eq!(methods(&step.send), vec!["turn/start"]);
        assert!(protocol.message_questions.is_empty());
    }

    #[test]
    fn a_steer_that_misses_the_turn_starts_a_new_one() {
        let mut protocol = mid_turn();
        protocol.on_message(&asking_message());
        let step = protocol.answer_question("call_1", Some(answers(&[("0", &["Blue"])]))).unwrap();
        let steer_id = step.send[0]["id"].as_u64().unwrap();
        protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "u", "status": "completed" } } }));
        let step = protocol.on_message(&json!({ "id": steer_id, "error": { "message": "no active turn" } }));
        assert_eq!(methods(&step.send), vec!["turn/start"]);
        assert_eq!(step.send[0]["params"]["input"][0]["text"], "Colour preference: Blue");
    }

    #[test]
    fn a_message_mid_turn_steers_it_with_its_files() {
        let mut protocol = mid_turn();
        let attached = vec![Attachment {
            name: "shot.png".into(),
            path: PathBuf::from("/a/1-shot.png"),
            image: Some(attachments::Image { media_type: "image/png", data: "QUJD".into() }),
        }];
        let step = protocol.prompt("Use this instead", &attached).unwrap();
        assert!(step.events.is_empty(), "a steer opens no turn: {:?}", step.events);
        assert_eq!(methods(&step.send), vec!["turn/steer"]);
        let params = &step.send[0]["params"];
        assert_eq!(params["threadId"], "t");
        assert_eq!(params["expectedTurnId"], "u");
        assert_eq!(params["input"], protocol.turn_start("t", "Use this instead", &attached)["params"]["input"]);
        // Codex took it: the turn runs on, and nothing is kept.
        let id = step.send[0]["id"].as_u64().unwrap();
        assert_eq!(protocol.on_message(&json!({ "id": id, "result": { "turnId": "u" } })), Step::default());
        assert!(protocol.steers.is_empty());
        assert!(protocol.turn_active);
    }

    #[test]
    fn a_message_before_the_turn_id_is_known_is_refused() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.thread_id = Some("t".into());
        protocol.prompt("first", &[]).unwrap();
        assert!(protocol.prompt("second", &[]).is_err());
        assert!(protocol.steers.is_empty());
    }

    #[test]
    fn a_message_that_misses_the_turn_starts_the_next_with_its_files() {
        let mut protocol = mid_turn();
        let attached = vec![Attachment { name: "notes.txt".into(), path: PathBuf::from("/a/2-notes.txt"), image: None }];
        let step = protocol.prompt("And this", &attached).unwrap();
        let id = step.send[0]["id"].as_u64().unwrap();
        protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "u", "status": "completed" } } }));
        let step = protocol.on_message(&json!({ "id": id, "error": { "message": "no active turn" } }));
        assert_eq!(step.events, vec![SessionEvent::TurnStarted]);
        assert_eq!(methods(&step.send), vec!["turn/start"]);
        assert!(step.send[0]["params"]["input"][0]["text"].as_str().unwrap().contains("/a/2-notes.txt"));
    }

    #[test]
    fn a_steer_refused_mid_turn_shows_the_error() {
        let mut protocol = mid_turn();
        let id = protocol.prompt("And this", &[]).unwrap().send[0]["id"].as_u64().unwrap();
        let step = protocol.on_message(&json!({ "id": id, "error": { "message": "turn mismatch" } }));
        assert!(step.send.is_empty());
        assert!(matches!(step.events.as_slice(), [SessionEvent::Error { message }] if message.contains("turn mismatch")));
        assert!(protocol.steers.is_empty());
    }

    #[test]
    fn an_answer_reads_as_a_reply() {
        let question = |text: &str| Question {
            id: "0".into(),
            header: String::new(),
            question: text.into(),
            options: Vec::new(),
            multi_select: false,
            allow_other: true,
            secret: false,
        };
        let given = answers(&[("0", &["Blue", " Red "])]);
        assert_eq!(answer_text(&[question("Which colour?")], &given), "Which colour? Blue, Red");
        assert_eq!(answer_text(&[question("Colour preference")], &given), "Colour preference: Blue, Red");
    }

    #[test]
    fn a_typed_message_closes_open_message_questions_and_skip_just_closes() {
        let mut protocol = mid_turn();
        protocol.on_message(&asking_message());
        protocol.on_message(&json!({ "method": "turn/completed", "params": { "turn": { "id": "u", "status": "completed" } } }));
        let step = protocol.prompt("Something else", &[]).unwrap();
        assert_eq!(step.events[0], SessionEvent::PermissionResolved { request_id: "call_1".into() });

        let mut protocol = mid_turn();
        protocol.on_message(&asking_message());
        let step = protocol.answer_question("call_1", None).unwrap();
        let [SessionEvent::QuestionAnswered { skipped: true, .. }, SessionEvent::PermissionResolved { request_id }] =
            step.events.as_slice()
        else {
            panic!("expected a recorded skip, got {:?}", step.events);
        };
        assert_eq!(request_id, "call_1");
        assert!(step.send.is_empty());
    }

    /// The plan, limits and context of one `UsageUpdated` event.
    type Usage<'a> = (&'a Option<String>, &'a Option<Vec<UsageLimit>>, &'a Option<ContextUsage>);

    fn usage_of(events: &[SessionEvent]) -> Vec<Usage<'_>> {
        events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::UsageUpdated { plan, limits, context } => Some((plan, limits, context)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn recorded_updates_report_limits_and_context() {
        let (_, events, _) = replay(include_str!("fixtures/codex_accept.jsonl"), "go");
        let usage = usage_of(&events);
        let limits = usage.iter().find_map(|(_, limits, _)| limits.as_ref()).expect("rate limits");
        let labels: Vec<&str> = limits.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, vec!["5-hour", "Weekly"]);
        let context = usage.iter().find_map(|(_, _, context)| context.as_ref()).expect("context use");
        assert!(context.max_tokens > context.used_tokens);
        let labels: Vec<&str> = context.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, vec!["Cached input", "New input", "Output"]);
        assert_eq!(context.parts.iter().map(|p| p.tokens).sum::<u64>(), context.used_tokens);
    }

    #[test]
    fn the_rate_limit_read_merges_limit_ids_with_the_main_one_first() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/w"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let send = signed_in(&mut protocol).send;
        let read = send.iter().find(|m| m["method"] == "account/rateLimits/read").expect("a rate limit read");
        let window = |percent: u64| json!({ "usedPercent": percent, "windowDurationMins": 300, "resetsAt": 1 });
        let reply = json!({ "id": read["id"], "result": { "rateLimitsByLimitId": {
            "a-model": { "limitId": "a-model", "limitName": "Model A", "primary": window(5), "planType": "unknown" },
            "codex": { "limitId": "codex", "primary": window(40), "secondary": null, "planType": "plus" }
        } } });
        let events = protocol.on_message(&reply).events;
        let [SessionEvent::UsageUpdated { plan, limits: Some(limits), context: None }] = events.as_slice() else {
            panic!("one usage update, got {:?}", events);
        };
        assert_eq!(plan.as_deref(), Some("Plus"));
        let labels: Vec<&str> = limits.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, vec!["5-hour", "Model A · 5-hour"]);

        // An update for one limit id keeps the others.
        let update = json!({ "method": "account/rateLimits/updated",
                             "params": { "rateLimits": { "limitId": "codex", "primary": window(41) } } });
        let events = protocol.on_message(&update).events;
        let [SessionEvent::UsageUpdated { limits: Some(limits), .. }] = events.as_slice() else {
            panic!("one usage update");
        };
        assert_eq!(limits.iter().map(|l| l.percent).collect::<Vec<_>>(), vec![41.0, 5.0]);
    }

    #[test]
    fn a_failed_rate_limit_read_is_not_shown() {
        let mut protocol = CodexProtocol::new(PathBuf::from("/w"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        protocol.on_message(&json!({ "id": 1, "result": {} }));
        let send = signed_in(&mut protocol).send;
        let read = send.iter().find(|m| m["method"] == "account/rateLimits/read").unwrap();
        let reply = json!({ "id": read["id"], "error": { "code": -32601, "message": "no" } });
        assert_eq!(protocol.on_message(&reply), Step::default());
        assert_eq!(protocol.rate_limits_request, None);
    }

    /// (id, title, activity, report, status) of every `SubagentUpdated`.
    type SubagentFields = (String, Option<String>, Option<String>, Option<String>, SubagentStatus);

    fn subagent_updates(events: &[SessionEvent]) -> Vec<SubagentFields> {
        events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::SubagentUpdated { subagent_id, title, activity, report, status, .. } => {
                    Some((subagent_id.clone(), title.clone(), activity.clone(), report.clone(), *status))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn subagent_threads_stay_out_of_the_main_transcript() {
        let (protocol, events, _) = replay(include_str!("fixtures/codex_subagents.jsonl"), "go");
        let turn_ends = events.iter().filter(|e| matches!(e, SessionEvent::TurnEnded { .. })).count();
        assert_eq!(turn_ends, 1, "a subagent's turn/completed does not end the user's turn");
        assert!(matches!(events.last(), Some(SessionEvent::TurnEnded { stop: TurnStop::Completed, .. })));
        assert!(
            events.iter().all(|e| !matches!(e, SessionEvent::ToolCall { subagent_id: None, .. })),
            "the subagents' commands are not the main agent's"
        );
        let text = text_of(&events);
        assert!(text.ends_with("Done."));
        assert!(!text.contains("date"), "a subagent's reply is not part of the main reply: {}", text);
        assert_eq!(protocol.turn_id, None);
    }

    #[test]
    fn a_subagent_left_running_after_the_turn_keeps_the_session_working() {
        use crate::agent_sessions::activity::{Activity, SessionActivity};
        // The fixture up to the start of the user's turn, then the shape
        // 0.172.0 sends when the main agent ends its turn without waiting
        // for the subagent it spawned.
        let fixture = include_str!("fixtures/codex_subagents.jsonl");
        let start = fixture.lines().position(|l| l.contains("\"method\":\"turn/started\"")).unwrap();
        let main = "01a24def-6017-7c53-b4b4-17613b6ac8a9";
        let activity_item = |method: &str, kind: &str| {
            json!({ "method": method, "params": { "threadId": main, "turnId": "u1", "item": {
                "type": "subAgentActivity", "id": format!("i-{}", kind), "kind": kind,
                "agentThreadId": "child", "agentPath": "/root/sleep_then_done" } } })
        };
        let tail = vec![
            activity_item("item/started", "started"),
            json!({ "method": "thread/status/changed", "params": { "threadId": "child", "status": { "type": "active", "activeFlags": [] } } }),
            json!({ "method": "turn/started", "params": { "threadId": "child", "turn": { "id": "c1", "status": "inProgress" } } }),
            json!({ "method": "turn/completed", "params": { "threadId": main, "turn": { "id": "u1", "status": "completed" } } }),
            json!({ "method": "turn/completed", "params": { "threadId": "child", "turn": { "id": "c1", "status": "completed" } } }),
            activity_item("item/completed", "completed"),
        ];
        let lines: Vec<Value> = fixture.lines().take(start + 1).map(|l| serde_json::from_str(l).unwrap()).chain(tail).collect();

        let mut protocol = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        protocol.start();
        let mut activity = Activity::new("t");
        for event in protocol.prompt("go", &[]).unwrap().events {
            activity.apply(&event, "t");
        }
        let mut states = Vec::new();
        for line in &lines[..] {
            for event in protocol.on_message(line).events {
                activity.apply(&event, "t");
            }
            states.push(activity.state());
        }
        let main_end = start + 1 + 3;
        assert!(!protocol.turn_active, "the main turn has ended");
        assert_eq!(states[main_end], SessionActivity::Working, "the subagent still runs");
        assert_eq!(states.last(), Some(&SessionActivity::Waiting));
    }

    #[test]
    fn subagents_report_their_start_activity_and_end() {
        let (_, events, _) = replay(include_str!("fixtures/codex_subagents.jsonl"), "go");
        let updates = subagent_updates(&events);
        let titles: Vec<&str> = updates.iter().filter_map(|u| u.1.as_deref()).collect();
        assert_eq!(titles, vec!["List count", "Date check"]);
        let list = &updates.iter().find(|u| u.1.as_deref() == Some("List count")).unwrap().0;
        let of_list: Vec<_> = updates.iter().filter(|u| &u.0 == list).collect();
        assert!(of_list.iter().any(|u| u.2.as_deref() == Some("/bin/zsh -lc ls")));
        assert!(of_list.iter().any(|u| u.3.as_deref().is_some_and(|r| r.contains("3 entries"))));
        assert_eq!(of_list.last().unwrap().4, SubagentStatus::Completed);
    }

    #[test]
    fn spawned_collab_agents_report_their_states() {
        let item = json!({ "type": "collabAgentToolCall", "id": "c1", "tool": "spawnAgent", "status": "completed",
                           "senderThreadId": "main", "receiverThreadIds": ["child"],
                           "prompt": "Count the files\nthen report", "agentsStates": {
                               "child": { "status": "running", "message": null },
                               "other": { "status": "errored", "message": "boom" },
                               "gone": { "status": "notFound" } } });
        let updates = subagent_updates(&collab_agents(&item));
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[0], ("child".into(), Some("Count the files".into()), None, None, SubagentStatus::Running));
        assert_eq!(updates[1], ("other".into(), None, None, Some("boom".into()), SubagentStatus::Failed));
    }

    #[test]
    fn subagent_titles_read_as_words() {
        assert_eq!(title_from_name("list_count").as_deref(), Some("List count"));
        assert_eq!(title_from_name("").as_deref(), None);
        let long = "x".repeat(SUBAGENT_TITLE_CHARS + 5);
        assert_eq!(title_from_prompt(&long).unwrap().chars().count(), SUBAGENT_TITLE_CHARS + 1);
    }

    #[test]
    fn a_subagent_s_approval_shows_its_command_and_closes_when_resolved() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let child = json!({ "threadId": "child", "turnId": "c", "item": {
            "type": "commandExecution", "id": "i9", "command": "rm -rf build", "status": "inProgress" } });
        protocol.on_message(&json!({ "method": "item/started", "params": child }));
        let step = protocol.on_message(&json!({ "id": 40, "method": "item/commandExecution/requestApproval",
            "params": { "itemId": "i9", "threadId": "child", "turnId": "c", "startedAtMs": 1 } }));
        let detail = step.events.iter().find_map(|e| match e {
            SessionEvent::PermissionRequested { detail, .. } => Some(detail.clone()),
            _ => None,
        });
        assert!(detail.expect("an approval card").contains("rm -rf build"));
        assert!(
            matches!(&step.events[..], [SessionEvent::PermissionRequested { subagent_id: Some(id), .. }] if id == "child"),
            "the card names the subagent that asked: {:?}",
            step.events
        );
        let step = protocol.on_message(&json!({ "method": "serverRequest/resolved",
            "params": { "threadId": "child", "requestId": 40 } }));
        assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "40".into() }]);
    }

    #[test]
    fn a_subagent_s_question_names_it_and_the_main_agent_s_does_not() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let mut child = user_input(41);
        child["params"]["threadId"] = json!("child");
        let step = protocol.on_message(&child);
        assert!(matches!(&step.events[..], [SessionEvent::QuestionAsked { subagent_id: Some(id), .. }] if id == "child"));
        let step = protocol.on_message(&user_input(42));
        assert!(matches!(&step.events[..], [SessionEvent::QuestionAsked { subagent_id: None, .. }]));
        let main_approval = protocol.on_message(&json!({ "id": 43, "method": "item/commandExecution/requestApproval",
            "params": { "command": "ls", "threadId": "t", "turnId": "u" } }));
        assert!(matches!(&main_approval.events[..], [SessionEvent::PermissionRequested { subagent_id: None, .. }]));
        // The answer goes back as for any question.
        let answered = protocol
            .answer_question("41", Some(answers(&[("colour", &["Red"]), ("token", &["x"])])))
            .unwrap();
        assert_eq!(answered.send[0]["id"], json!(41));
    }

    #[test]
    fn subagent_threads_fill_their_own_transcripts_and_leave_the_main_one_unchanged() {
        let (protocol, events, _) = replay(include_str!("fixtures/codex_subagents.jsonl"), "go");
        let saved: Value = serde_json::from_str(include_str!("fixtures/codex_subagents.main_events.json")).unwrap();
        assert_eq!(main_transcript_json(&events), saved, "the main transcript is what it was before subagents had their own");
        assert!(!protocol.turn_active);

        let of = |id: &str| -> Vec<&SessionEvent> { events.iter().filter(|e| e.from_subagent() == Some(id)).collect() };
        let list = of("01a25d96-f683-73b1-b710-c9fc573e8e5a");
        let text: String = list
            .iter()
            .filter_map(|e| match e {
                SessionEvent::MessageChunk { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "`ls` returned 3 entries.", "streamed once, not again when the message completes");
        assert!(list.iter().any(|e| matches!(e, SessionEvent::ToolCall { name, title, .. } if name == "Shell" && title.contains("ls"))));
        assert!(list.iter().any(|e| matches!(e, SessionEvent::ToolCallUpdate { status: ToolStatus::Completed, .. })));
        let date = of("01a25d96-fc83-7d71-92cc-bf78ccfda9b3");
        assert!(date.iter().any(|e| matches!(e, SessionEvent::MessageChunk { text, .. } if text == "`")));
        assert!(date.iter().any(|e| matches!(e, SessionEvent::ToolCall { .. })));
        assert!(
            events.iter().filter_map(SessionEvent::from_subagent).all(|id| id.starts_with("01a25d96-")),
            "only the two subagent threads are tagged"
        );
    }

    #[test]
    fn a_subagent_s_unstreamed_reply_and_its_brief_join_its_transcript() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let brief = protocol.on_message(&json!({ "method": "item/completed", "params": { "threadId": "child", "turnId": "c",
            "item": { "type": "userMessage", "id": "u1", "content": [{ "type": "text", "text": "Count the files" }] } } }));
        assert_eq!(
            brief.events,
            vec![SessionEvent::SubagentPrompt { subagent_id: "child".into(), text: "Count the files".into() }]
        );
        let reply = protocol.on_message(&json!({ "method": "item/completed", "params": { "threadId": "child", "turnId": "c",
            "item": { "type": "agentMessage", "id": "m1", "text": "3 files", "delivery": "async",
                      "questions": [{ "title": "More?", "options": ["Yes"] }] } } }));
        assert!(reply.events.contains(&SessionEvent::MessageChunk { text: "3 files".into(), subagent_id: Some("child".into()) }));
        assert!(
            reply.events.iter().all(|e| !matches!(e, SessionEvent::QuestionAsked { .. })),
            "a subagent's question in a message would be answered on the main thread, so it is not asked"
        );
        let ended = protocol.on_message(&json!({ "method": "turn/completed", "params": { "threadId": "child",
            "turn": { "id": "c", "status": "completed" } } }));
        assert!(ended.events.iter().all(|e| !matches!(e, SessionEvent::TurnEnded { .. })));
    }

    #[test]
    fn compact_runs_as_a_turn_and_reports_the_compaction() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let step = protocol.compact().unwrap();
        assert_eq!(step.events, vec![SessionEvent::TurnStarted, SessionEvent::CompactingChanged { active: true }]);
        assert_eq!(methods(&step.send), vec!["thread/compact/start"]);
        assert_eq!(step.send[0]["params"], json!({ "threadId": "t" }));
        let id = step.send[0]["id"].as_u64().unwrap();
        // Recorded from Codex CLI 0.172.0.
        assert_eq!(protocol.on_message(&json!({ "id": id, "result": {} })), Step::default());
        protocol.on_message(&json!({ "method": "turn/started", "params": { "threadId": "t", "turn": { "id": "c1" } } }));
        assert_eq!(protocol.turn_id.as_deref(), Some("c1"));
        let started = protocol.on_message(&json!({ "method": "item/started", "params": {
            "threadId": "t", "turnId": "c1", "item": { "type": "contextCompaction", "id": "i1" } } }));
        assert_eq!(started, Step::default(), "the start was reported when the user asked");
        let done = protocol.on_message(&json!({ "method": "item/completed", "params": {
            "threadId": "t", "turnId": "c1", "item": { "type": "contextCompaction", "id": "i1" } } }));
        assert_eq!(done.events, vec![SessionEvent::Compacted {
            trigger: CompactTrigger::Manual, tokens_before: None, tokens_after: None }]);
        let ended = protocol.on_message(&json!({ "method": "turn/completed", "params": {
            "threadId": "t", "turn": { "id": "c1", "status": "completed" } } }));
        assert!(matches!(ended.events.last(), Some(SessionEvent::TurnEnded { stop: TurnStop::Completed, .. })));
        assert!(!protocol.turn_active);
    }

    #[test]
    fn a_compaction_codex_starts_by_itself_is_automatic() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        protocol.prompt("go", &[]).unwrap();
        let started = protocol.on_message(&json!({ "method": "item/started", "params": {
            "threadId": "t", "item": { "type": "contextCompaction", "id": "i1" } } }));
        assert_eq!(started.events, vec![SessionEvent::CompactingChanged { active: true }]);
        let step = protocol.on_message(&json!({ "method": "item/completed", "params": {
            "threadId": "t", "item": { "type": "contextCompaction", "id": "i1" } } }));
        assert!(matches!(step.events.as_slice(), [SessionEvent::Compacted { trigger: CompactTrigger::Auto, .. }]));
    }

    #[test]
    fn compact_is_refused_mid_turn_and_before_the_thread() {
        let mut fresh = CodexProtocol::new(PathBuf::from("/work/proj"), None, ModelChoice::default(), PermissionMode::Ask, OURS.into());
        assert!(fresh.compact().is_err());
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        protocol.prompt("go", &[]).unwrap();
        assert!(protocol.compact().unwrap_err().contains("turn ends"));
    }

    #[test]
    fn a_refused_compaction_ends_its_turn() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let id = protocol.compact().unwrap().send[0]["id"].as_u64().unwrap();
        let step = protocol.on_message(&json!({ "id": id, "error": { "message": "nope" } }));
        assert!(matches!(step.events.last(), Some(SessionEvent::TurnEnded { stop: TurnStop::Failed, .. })));
        assert!(!protocol.turn_active);
        assert!(protocol.compact().is_ok());
    }

    #[test]
    fn a_cancel_before_the_compaction_turn_is_known_interrupts_once_it_starts() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let id = protocol.compact().unwrap().send[0]["id"].as_u64().unwrap();
        assert_eq!(protocol.cancel(), Step::default());
        protocol.on_message(&json!({ "id": id, "result": {} }));
        let step = protocol.on_message(&json!({ "method": "turn/started", "params": { "threadId": "t", "turn": { "id": "c1" } } }));
        assert_eq!(methods(&step.send), vec!["turn/interrupt"]);
        assert_eq!(step.send[0]["params"], json!({ "threadId": "t", "turnId": "c1" }));
    }

    #[test]
    fn a_subagent_s_requests_outlive_the_main_turn_and_end_with_its_own_turn() {
        let (mut protocol, _) = ready(PermissionMode::Ask, None);
        let start = protocol.prompt("go", &[]).unwrap();
        protocol.on_message(&json!({ "id": start.send[0]["id"], "result": { "turn": { "id": "u" } } }));
        protocol.on_message(&json!({ "id": 50, "method": "item/commandExecution/requestApproval",
            "params": { "command": "ls", "threadId": "child", "turnId": "c" } }));
        let mut child_question = user_input(51);
        child_question["params"]["threadId"] = json!("child");
        protocol.on_message(&child_question);
        protocol.on_message(&json!({ "id": 52, "method": "item/commandExecution/requestApproval",
            "params": { "command": "pwd", "threadId": "t", "turnId": "u" } }));
        protocol.on_message(&json!({ "method": "item/agentMessage/delta",
            "params": { "threadId": "child", "turnId": "c", "itemId": "m1", "delta": "hal" } }));

        let main_end = protocol.on_message(&json!({ "method": "turn/completed", "params": { "threadId": "t",
            "turn": { "id": "u", "status": "completed" } } }));
        let resolved: Vec<&SessionEvent> =
            main_end.events.iter().filter(|e| matches!(e, SessionEvent::PermissionResolved { .. })).collect();
        assert_eq!(resolved, vec![&SessionEvent::PermissionResolved { request_id: "52".into() }]);
        assert!(protocol.approvals.contains_key("50") && protocol.questions.contains_key("51"));

        let child_end = protocol.on_message(&json!({ "method": "turn/completed", "params": { "threadId": "child",
            "turn": { "id": "c", "status": "completed" } } }));
        for id in ["50", "51"] {
            assert!(child_end.events.contains(&SessionEvent::PermissionResolved { request_id: id.into() }), "{}", id);
        }
        assert!(protocol.approvals.is_empty() && protocol.questions.is_empty());
        assert!(protocol.subagent_streamed.is_empty(), "the thread's unfinished message ids are dropped");
    }
}
