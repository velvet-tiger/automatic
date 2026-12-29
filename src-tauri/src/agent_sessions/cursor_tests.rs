//! Tests for [`super::CursorProtocol`]: replays of the recordings under
//! `fixtures/cursor_*`, and unit tests for the cases the recordings do not
//! cover. The recordings came from `cursor-agent` 2026.10.22 with the
//! client answering as the test does; the fixtures hold Cursor's side only.

use super::*;
use crate::agent_sessions::events::ToolStatus;

/// Stands in for the rendered session instructions.
const OURS: &str = "Automatic's instructions for this session.";

const ALLOW: &str = include_str!("fixtures/cursor_allow.jsonl");
const DENY: &str = include_str!("fixtures/cursor_deny.jsonl");

/// A protocol, the fixture it replays, and what it emitted and sent.
struct Run {
    protocol: CursorProtocol,
    lines: Vec<Value>,
    at: usize,
    events: Vec<SessionEvent>,
    sent: Vec<Value>,
}

impl Run {
    fn new(fixture: &str, start: CursorStart) -> Self {
        let lines = fixture.lines().map(|l| serde_json::from_str(l).expect("fixture line is JSON")).collect();
        let mut run = Self { protocol: CursorProtocol::new(start), lines, at: 0, events: Vec::new(), sent: Vec::new() };
        let step = run.protocol.start();
        run.take(step);
        run
    }

    fn take(&mut self, step: Step) {
        self.events.extend(step.events);
        self.sent.extend(step.send);
    }

    fn prompt(&mut self, text: &str) {
        let step = self.protocol.prompt(text, &[]).expect("prompt taken");
        self.take(step);
    }

    /// Feed lines up to and including the first that `stop` matches.
    fn feed_until(&mut self, stop: impl Fn(&Value) -> bool) {
        while self.at < self.lines.len() {
            let line = self.lines[self.at].clone();
            self.at += 1;
            let step = self.protocol.on_message(&line);
            self.take(step);
            if stop(&line) {
                return;
            }
        }
        panic!("the fixture ended before the line the test waits for");
    }

    fn feed_rest(&mut self) {
        while self.at < self.lines.len() {
            let line = self.lines[self.at].clone();
            self.at += 1;
            let step = self.protocol.on_message(&line);
            self.take(step);
        }
    }

    /// The events since the last call.
    fn drain(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.events)
    }

    fn methods(&self) -> Vec<&str> {
        self.sent.iter().filter_map(|m| str_at(m, "method")).collect()
    }

    /// The prompts sent, as their content blocks' texts.
    fn prompts(&self) -> Vec<Vec<String>> {
        self.sent
            .iter()
            .filter(|m| str_at(m, "method") == Some("session/prompt"))
            .map(|m| {
                m["params"]["prompt"].as_array().unwrap().iter().map(|b| b["text"].as_str().unwrap().to_string()).collect()
            })
            .collect()
    }
}

fn start(mode: PermissionMode) -> CursorStart {
    CursorStart { cwd: PathBuf::from("/work/proj"), mode, instructions: OURS.into(), ..CursorStart::default() }
}

fn reply_to(id: u64) -> impl Fn(&Value) -> bool {
    move |m: &Value| m.get("method").is_none() && m.get("id").and_then(Value::as_u64) == Some(id)
}

fn is_permission_request(m: &Value) -> bool {
    str_at(m, "method") == Some("session/request_permission")
}

fn text_of(events: &[SessionEvent]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::MessageChunk { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn updates(events: &[SessionEvent]) -> Vec<(String, ToolStatus, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::ToolCallUpdate { tool_call_id, status, output, .. } => Some((tool_call_id.clone(), *status, output.clone())),
            _ => None,
        })
        .collect()
}

fn permission(events: &[SessionEvent]) -> (String, String, Option<String>, Vec<String>) {
    events
        .iter()
        .find_map(|e| match e {
            SessionEvent::PermissionRequested { request_id, detail, reason, options, .. } => {
                Some((request_id.clone(), detail.clone(), reason.clone(), options.iter().map(|o| o.id.clone()).collect()))
            }
            _ => None,
        })
        .expect("a permission request")
}

#[test]
fn a_recorded_reply_names_the_session_from_its_opening_words() {
    let prompt = "Reply with exactly the word PONG.";
    let mut run = Run::new(include_str!("fixtures/cursor_basic.jsonl"), start(PermissionMode::AcceptEdits));
    run.prompt(prompt);
    run.feed_rest();
    let mut events = vec![SessionEvent::UserPrompt { text: prompt.into(), attachments: vec![], origin: None }];
    events.extend(run.drain());
    let fresh = crate::agent_sessions::transcript::SessionRecord::new(
        "s1",
        AgentKind::Cursor,
        "proj",
        "/work/proj",
        &crate::agent_sessions::choice::ModelChoice::default(),
        PermissionMode::Ask,
        "t0",
    );
    let asked = crate::agent_sessions::naming::asked_after(&fresh, &[], &events);
    assert_eq!(asked, vec![crate::agent_sessions::naming::NamingInput { message: prompt.into(), opening: "PONG".into() }]);
}

#[test]
fn a_model_refused_before_the_first_reply_does_not_ask_for_the_name() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("low"))).unwrap();
    let refused = protocol.on_message(&json!({ "id": sent_id(&step), "error": { "code": -32602, "message": "Invalid model value" } }));
    let prompt = protocol.prompt("fix it", &[]).unwrap();
    let reply = protocol.on_message(&json!({ "method": "session/update", "params": { "sessionId": "s", "update": {
        "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Looking at the build log" } } } }));
    let done = protocol.on_message(&json!({ "id": sent_id(&prompt), "result": { "stopReason": "end_turn" } }));
    let mut events = vec![SessionEvent::UserPrompt { text: "fix it".into(), attachments: vec![], origin: None }];
    events.extend(refused.events);
    events.extend(prompt.events);
    events.extend(reply.events);
    events.extend(done.events);
    assert!(matches!(events.get(1), Some(SessionEvent::Error { message }) if message.contains("refused the model")), "{:?}", events);
    let fresh = crate::agent_sessions::transcript::SessionRecord::new(
        "s1",
        AgentKind::Cursor,
        "proj",
        "/work/proj",
        &crate::agent_sessions::choice::ModelChoice::default(),
        PermissionMode::Ask,
        "t0",
    );
    let asked = crate::agent_sessions::naming::asked_after(&fresh, &[], &events);
    assert_eq!(
        asked,
        vec![crate::agent_sessions::naming::NamingInput { message: "fix it".into(), opening: "Looking at the build log".into() }],
        "asked at the end of the turn, from the reply, not at the refusal"
    );
}

#[test]
fn a_basic_turn_sends_the_instructions_first_and_ends_completed() {
    let mut run = Run::new(include_str!("fixtures/cursor_basic.jsonl"), start(PermissionMode::AcceptEdits));
    // Sent before the session exists, so it waits for it.
    run.prompt("Reply with exactly the word PONG.");
    run.feed_rest();
    assert_eq!(run.methods(), vec!["initialize", "session/new", "session/prompt"]);
    assert_eq!(run.sent[0]["params"]["protocolVersion"], 1);
    assert_eq!(run.sent[1]["params"], json!({ "cwd": "/work/proj", "mcpServers": [] }));
    assert_eq!(run.prompts(), vec![vec![OURS.to_string(), "Reply with exactly the word PONG.".to_string()]]);
    assert_eq!(
        run.events,
        vec![
            SessionEvent::TurnStarted,
            SessionEvent::Started { agent_session_id: "fe2eb74c-d2ee-42ac-af70-8c4fd83d4409".into(), model: Some("default".into()) },
            SessionEvent::MessageChunk { text: "PONG".into(), subagent_id: None },
            SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None },
        ]
    );
}

#[test]
fn an_allowed_command_runs_and_the_edit_shows_its_real_path() {
    let mut run = Run::new(ALLOW, start(PermissionMode::AcceptEdits));
    run.prompt("go");
    run.feed_until(is_permission_request);
    let events = run.drain();
    // Each call is shown once, with the path or command from its first update.
    let calls: Vec<(String, String)> = events
        .iter()
        .filter_map(|e| match e {
            SessionEvent::ToolCall { name, title, .. } => Some((name.clone(), title.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        vec![("Edit file".to_string(), "/work/proj/made.txt".to_string()), ("Shell".to_string(), "echo ran > ran.txt".to_string())]
    );
    // The edit ran without asking; its malformed diff is not shown.
    assert_eq!(updates(&events), vec![("toolu_01WS3sH7Tb5uFJ4kCaXNqFQk".to_string(), ToolStatus::Completed, String::new())]);
    let (request_id, detail, reason, options) = permission(&events);
    assert_eq!((detail.as_str(), reason.as_deref()), ("echo ran > ran.txt", Some("Not in allowlist: echo")));
    assert_eq!(options, vec!["allow-once", "allow-always", "reject-once"]);

    let step = run.protocol.respond_permission(&request_id, "allow-once").unwrap();
    assert_eq!(step.send, vec![json!({ "jsonrpc": "2.0", "id": 0, "result": { "outcome": { "outcome": "selected", "optionId": "allow-once" } } })]);
    assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "0".into() }]);
    run.take(step);
    run.feed_rest();
    let events = run.drain();
    assert_eq!(updates(&events)[0].1, ToolStatus::Completed);
    assert!(text_of(&events).contains("`/work/proj`"));
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }));
}

#[test]
fn a_denied_command_shows_as_declined_though_cursor_says_completed() {
    let mut run = Run::new(DENY, start(PermissionMode::AcceptEdits));
    run.prompt("go");
    run.feed_until(is_permission_request);
    let (request_id, ..) = permission(&run.drain());
    assert!(run.protocol.respond_permission(&request_id, "maybe").is_err(), "an option Cursor did not offer");
    let step = run.protocol.respond_permission(&request_id, "reject-once").unwrap();
    run.take(step);
    run.feed_rest();
    let events = run.drain();
    assert_eq!(
        updates(&events),
        vec![("toolu_01HHXhBBvdmkV7cAsP39KdbS".to_string(), ToolStatus::Declined, "You denied this.".to_string())]
    );
    assert!(events.iter().any(|e| matches!(e, SessionEvent::ThoughtChunk { .. })));
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }));
}

#[test]
fn allow_all_answers_for_the_user_and_notes_it() {
    let mut run = Run::new(ALLOW, start(PermissionMode::AllowAll));
    run.prompt("go");
    run.feed_until(is_permission_request);
    let events = run.drain();
    assert!(!events.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. })));
    assert!(events.contains(&SessionEvent::PermissionAutoAllowed { title: "echo ran > ran.txt".into(), detail: "echo ran > ran.txt".into() }));
    assert_eq!(run.sent.last().unwrap()["result"]["outcome"]["optionId"], "allow-once", "never remembered by Cursor");
    // Allow all runs in Cursor's own `agent` mode, which the session starts in.
    assert!(!run.methods().contains(&"session/set_mode"));
    run.feed_rest();
    assert_eq!(updates(&run.drain())[0].1, ToolStatus::Completed);
}

#[test]
fn the_start_sets_the_mode_and_model_and_a_cancel_ends_the_turn() {
    // A choice saved before Cursor took bare names still works.
    let model = "claude-sonnet-5-5[context=300k,reasoning_effort=high]";
    let mut run = Run::new(
        include_str!("fixtures/cursor_mode.jsonl"),
        CursorStart { choice: ModelChoice { model: Some(model.into()), effort: None }, ..start(PermissionMode::Plan) },
    );
    run.feed_until(reply_to(4));
    assert_eq!(run.methods(), vec!["initialize", "session/new", "session/set_mode", "session/set_config_option"]);
    assert_eq!(run.sent[0]["params"]["clientCapabilities"]["_meta"]["parameterizedModelPicker"], true);
    assert_eq!(run.sent[2]["params"]["modeId"], "plan");
    assert_eq!(run.sent[3]["params"], json!({ "sessionId": "a875a2bc-0aea-479b-b1a0-1353eefd543d", "configId": "model", "value": "claude-sonnet-5-5" }));
    // The bracket's effort came along, but this recording's reply holds no
    // settings, so the effort cannot be set and is cleared.
    let events = run.drain();
    assert_eq!(events.len(), 2, "{:?}", events);
    assert_eq!(events[1], SessionEvent::ChoiceChanged { model: Some("claude-sonnet-5-5".into()), effort: None, next_turn: false });

    run.prompt("Count slowly from 1 to 200.");
    run.feed_until(reply_to(5));
    let events = run.drain();
    assert!(text_of(&events).ends_with("199\n200"));
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }));
    assert_eq!(run.prompts()[0], vec![OURS.to_string(), "Count slowly from 1 to 200.".to_string()]);

    run.prompt("Also say STEERED.");
    assert_eq!(run.prompts()[1], vec!["Also say STEERED.".to_string()], "instructions go once per process");
    let step = run.protocol.cancel();
    assert_eq!(step.send, vec![json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": "a875a2bc-0aea-479b-b1a0-1353eefd543d" } })]);
    run.take(step);
    run.feed_rest();
    assert_eq!(run.drain().last(), Some(&SessionEvent::TurnEnded { stop: TurnStop::Cancelled, message: None }));
}

#[test]
fn a_message_mid_turn_interrupts_and_a_cancel_closes_the_open_call() {
    let mut run = Run::new(include_str!("fixtures/cursor_interrupt.jsonl"), start(PermissionMode::AcceptEdits));
    run.prompt("Run `sleep 20`, then reply DONE.");
    run.feed_until(is_permission_request);
    let (request_id, ..) = permission(&run.drain());
    let step = run.protocol.respond_permission(&request_id, "allow-once").unwrap();
    run.take(step);

    // Sent while the turn runs: no new turn, and the old prompt's
    // `cancelled` closes its open call without ending the turn.
    run.prompt("Also reply STEERED.");
    assert_eq!(run.drain(), vec![SessionEvent::PermissionResolved { request_id: "0".into() }]);
    run.feed_until(reply_to(3));
    assert_eq!(
        run.drain(),
        vec![SessionEvent::ToolCallUpdate {
            tool_call_id: "toolu_01RzvTHZsWTk7GE2ULozH43h".into(),
            status: ToolStatus::Failed,
            output: STOPPED_BY_MESSAGE.into(),
            subagent_id: None,
        }]
    );
    run.feed_until(is_permission_request);
    let events = run.drain();
    assert!(text_of(&events).starts_with("STEERED"));
    let (request_id, ..) = permission(&events);
    let step = run.protocol.respond_permission(&request_id, "allow-once").unwrap();
    run.take(step);
    run.feed_until(reply_to(4));
    let events = run.drain();
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }));

    // A cancel: Cursor never closes the running command, so the protocol does.
    run.prompt("Run `sleep 30`, then reply FINISHED.");
    run.feed_until(is_permission_request);
    let (request_id, ..) = permission(&run.drain());
    let step = run.protocol.respond_permission(&request_id, "allow-once").unwrap();
    run.take(step);
    let step = run.protocol.cancel();
    assert_eq!(step.send.len(), 1, "no permission was open, so only the cancel");
    run.take(step);
    run.feed_rest();
    assert_eq!(
        run.drain(),
        vec![
            SessionEvent::PermissionResolved { request_id: "2".into() },
            SessionEvent::ToolCallUpdate {
                tool_call_id: "toolu_01Lvpr4xyTvQXcjiWjwKcq7W".into(),
                status: ToolStatus::Failed,
                output: STOPPED_BY_CANCEL.into(),
                subagent_id: None,
            },
            SessionEvent::TurnEnded { stop: TurnStop::Cancelled, message: None },
        ]
    );
    // Only the first prompt of the process carries the instructions.
    let prompts = run.prompts();
    assert_eq!(prompts[0][0], OURS);
    assert_eq!(prompts[1].len(), 1);
    assert_eq!(prompts[2].len(), 1);
}

#[test]
fn a_resume_drops_the_replay_and_passes_the_mcp_servers() {
    let id = "c11b6e23-cb0b-4710-9c1c-be37e4f8af75";
    let servers = vec![json!({ "name": "spike", "command": "/usr/bin/python3", "args": ["/work/tools/mcp_echo.py"],
                               "env": [{ "name": "SPIKE_SECRET", "value": "zebra" }] })];
    let mut run = Run::new(
        include_str!("fixtures/cursor_resume.jsonl"),
        CursorStart { resume: Some(id.into()), mcp_servers: servers.clone(), ..start(PermissionMode::AcceptEdits) },
    );
    run.feed_until(reply_to(2));
    assert_eq!(run.methods(), vec!["initialize", "session/load"]);
    assert_eq!(run.sent[1]["params"], json!({ "sessionId": id, "cwd": "/work/proj", "mcpServers": servers }));
    assert_eq!(
        run.drain(),
        // The model is reported by its bare name.
        vec![SessionEvent::Started { agent_session_id: id.into(), model: Some("claude-sonnet-5-5".into()) }],
        "the replayed conversation is dropped"
    );

    run.prompt("What word did you reply with before DONE?");
    assert_eq!(run.prompts()[0][0], OURS, "a resumed process gets the instructions again");
    run.feed_until(is_permission_request);
    let events = run.drain();
    let shown = events.iter().find_map(|e| match e {
        SessionEvent::PermissionRequested { title, detail, reason, .. } => Some((title.clone(), detail.clone(), reason.clone())),
        _ => None,
    });
    let (title, detail, reason) = shown.expect("the MCP tool asks");
    assert_eq!(title, "Allow this MCP tool?");
    assert!(detail.starts_with("spike_secret from the MCP server spike"), "{}", detail);
    assert_eq!(reason, None, "the arguments block is not a reason");
    let step = run.protocol.respond_permission("0", "allow-once").unwrap();
    run.take(step);
    run.feed_rest();
    let events = run.drain();
    assert!(text_of(&events).contains("STEERED"));
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None }));
}

#[test]
fn an_auto_allowed_server_runs_its_tools_without_asking() {
    let mut run = Run::new(
        include_str!("fixtures/cursor_resume.jsonl"),
        CursorStart {
            resume: Some("c11b6e23-cb0b-4710-9c1c-be37e4f8af75".into()),
            auto_allow_servers: vec!["spike".into()],
            ..start(PermissionMode::AcceptEdits)
        },
    );
    run.feed_until(reply_to(2));
    run.prompt("go");
    run.feed_until(is_permission_request);
    let events = run.drain();
    assert!(events.iter().any(|e| matches!(e, SessionEvent::PermissionAutoAllowed { title, .. } if title == "spike")));
    assert!(!events.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. })));
}

/// A protocol whose session `s` has started in Cursor's `current` mode.
fn started(mode: PermissionMode, current: &str) -> CursorProtocol {
    let mut protocol = CursorProtocol::new(start(mode));
    protocol.start();
    protocol.on_message(&json!({ "id": 1, "result": { "protocolVersion": 1 } }));
    protocol.on_message(&json!({ "id": 2, "result": { "sessionId": "s", "modes": { "currentModeId": current },
                                                       "models": { "currentModelId": "default[]" } } }));
    protocol
}

#[test]
fn modes_change_through_cursors_own_modes() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    // Accept edits and Allow all share `agent`: no request, at once.
    let step = protocol.set_mode(PermissionMode::AllowAll);
    assert!(step.send.is_empty());
    assert_eq!(step.events, vec![SessionEvent::ModeChanged { mode: PermissionMode::AllowAll, next_turn: false }]);

    let step = protocol.set_mode(PermissionMode::ReadOnly);
    assert_eq!(step.send[0]["params"], json!({ "sessionId": "s", "modeId": "ask" }));
    let id = step.send[0]["id"].as_u64().unwrap();
    // Cursor echoes the mode, then replies: reported once.
    let echo = protocol.on_message(&json!({ "method": "session/update",
        "params": { "sessionId": "s", "update": { "sessionUpdate": "current_mode_update", "currentModeId": "ask" } } }));
    assert_eq!(echo.events, vec![SessionEvent::ModeChanged { mode: PermissionMode::ReadOnly, next_turn: false }]);
    assert!(protocol.on_message(&json!({ "id": id, "result": {} })).events.is_empty());

    for refused in [PermissionMode::Ask, PermissionMode::Auto] {
        let step = protocol.set_mode(refused);
        assert!(step.send.is_empty());
        assert!(matches!(&step.events[..], [SessionEvent::Error { message }] if message.contains("Cursor has no")));
    }
    assert_eq!(protocol.mode, PermissionMode::ReadOnly);
}

#[test]
fn a_refused_mode_leaves_the_mode_cursor_reports() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let id = protocol.set_mode(PermissionMode::Plan).send[0]["id"].as_u64().unwrap();
    let step = protocol.on_message(&json!({ "id": id, "error": { "code": -32602, "message": "no" } }));
    assert!(matches!(&step.events[..], [SessionEvent::Error { .. }]));
    assert_eq!(protocol.mode, PermissionMode::AcceptEdits);
}

/// A reply to `session/set_config_option`, with the settings Cursor
/// returns: the model, and an effort setting `effort` when given as
/// `(id, current value)`.
fn config_reply(id: u64, model: &str, effort: Option<(&str, &str)>) -> Value {
    let mut options = vec![json!({ "id": "model", "category": "model", "currentValue": model })];
    if let Some((effort_id, current)) = effort {
        options.push(json!({ "id": effort_id, "category": "thought_level", "currentValue": current,
                             "options": [{ "value": "low" }, { "value": "high" }, { "value": "true" }, { "value": "false" }] }));
    }
    json!({ "id": id, "result": { "configOptions": options } })
}

fn sent_id(step: &Step) -> u64 {
    step.send[0]["id"].as_u64().unwrap()
}

fn choice(model: Option<&str>, effort: Option<&str>) -> ModelChoice {
    ModelChoice { model: model.map(str::to_string), effort: effort.map(str::to_string) }
}

#[test]
fn a_model_change_is_reported_once_cursor_takes_it_and_default_returns_to_the_start() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let picked = choice(Some("gpt-x"), None);
    let step = protocol.set_choice(picked.clone()).unwrap();
    assert!(step.events.is_empty());
    assert_eq!(step.send[0]["method"], "session/set_config_option");
    assert_eq!(step.send[0]["params"], json!({ "sessionId": "s", "configId": "model", "value": "gpt-x" }));
    let taken = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    assert_eq!(taken.events, vec![SessionEvent::ChoiceChanged { model: picked.model.clone(), effort: None, next_turn: false }]);

    // The session started on `default[]`, which is Auto by its bare name.
    let step = protocol.set_choice(ModelChoice::default()).unwrap();
    assert_eq!(step.send[0]["params"]["value"], "default");
    let back = protocol.on_message(&config_reply(sent_id(&step), "default", None));
    assert_eq!(back.events, vec![SessionEvent::ChoiceChanged { model: None, effort: None, next_turn: false }]);
}

#[test]
fn a_model_and_effort_go_in_turn_with_the_effort_id_of_the_new_model() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("gpt-x[reasoning=high]"), Some("low"))).unwrap();
    // A bracketed id is reduced to its name.
    assert_eq!(step.send[0]["params"]["value"], "gpt-x");
    // The effort waits for the model: its setting's id depends on the model.
    let effort = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    assert!(effort.events.is_empty());
    assert_eq!(effort.send[0]["params"], json!({ "sessionId": "s", "configId": "reasoning", "value": "low" }));
    let taken = protocol.on_message(&config_reply(sent_id(&effort), "gpt-x", Some(("reasoning", "low"))));
    assert_eq!(
        taken.events,
        vec![SessionEvent::ChoiceChanged { model: Some("gpt-x".into()), effort: Some("low".into()), next_turn: false }]
    );

    // Only the effort changes: one request, with the id Cursor reported.
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("high"))).unwrap();
    assert_eq!(step.send.len(), 1);
    assert_eq!(step.send[0]["params"]["configId"], "reasoning");
    let taken = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    assert_eq!(taken.events.len(), 1);

    // An effort Cursor already runs needs no request.
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("high"))).unwrap();
    let taken = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    assert!(taken.send.is_empty());
    assert_eq!(
        taken.events,
        vec![SessionEvent::ChoiceChanged { model: Some("gpt-x".into()), effort: Some("high".into()), next_turn: false }]
    );
}

#[test]
fn default_effort_returns_to_the_effort_the_model_started_at() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("low"))).unwrap();
    let effort = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    protocol.on_message(&config_reply(sent_id(&effort), "gpt-x", Some(("reasoning", "low"))));
    let step = protocol.set_choice(choice(Some("gpt-x"), None)).unwrap();
    assert_eq!(step.send[0]["params"], json!({ "sessionId": "s", "configId": "reasoning", "value": "high" }));
    let taken = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    assert_eq!(taken.events, vec![SessionEvent::ChoiceChanged { model: Some("gpt-x".into()), effort: None, next_turn: false }]);
}

#[test]
fn a_model_taken_without_settings_in_the_reply_still_counts_as_running() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("gpt-x"), None)).unwrap();
    protocol.on_message(&json!({ "id": sent_id(&step), "result": {} }));
    // Cursor runs gpt-x, so Default asks for the start model again.
    let step = protocol.set_choice(ModelChoice::default()).unwrap();
    assert_eq!(step.send[0]["params"], json!({ "sessionId": "s", "configId": "model", "value": "default" }));
}

#[test]
fn a_saved_bracketed_choice_keeps_its_effort_when_the_model_lists_it() {
    let mut protocol =
        CursorProtocol::new(CursorStart { choice: choice(Some("gpt-x[reasoning=high]"), None), ..start(PermissionMode::AcceptEdits) });
    protocol.start();
    protocol.on_message(&json!({ "id": 1, "result": { "protocolVersion": 1 } }));
    let ready = protocol.on_message(&json!({ "id": 2, "result": { "sessionId": "s", "modes": { "currentModeId": "agent" }, "models": { "currentModelId": "default" } } }));
    assert_eq!(ready.send[0]["params"]["value"], "gpt-x");
    let effort = protocol.on_message(&config_reply(3, "gpt-x", Some(("reasoning", "low"))));
    assert_eq!(effort.send[0]["params"], json!({ "sessionId": "s", "configId": "reasoning", "value": "high" }));

    // An effort the model does not list is cleared, not sent.
    let mut protocol =
        CursorProtocol::new(CursorStart { choice: choice(Some("gpt-x[reasoning=turbo]"), None), ..start(PermissionMode::AcceptEdits) });
    protocol.start();
    protocol.on_message(&json!({ "id": 1, "result": { "protocolVersion": 1 } }));
    protocol.on_message(&json!({ "id": 2, "result": { "sessionId": "s", "modes": { "currentModeId": "agent" }, "models": { "currentModelId": "default" } } }));
    let taken = protocol.on_message(&config_reply(3, "gpt-x", Some(("reasoning", "low"))));
    assert!(taken.send.is_empty());
    assert_eq!(taken.events, vec![SessionEvent::ChoiceChanged { model: Some("gpt-x".into()), effort: None, next_turn: false }]);
}

#[test]
fn thinking_models_take_their_on_or_off_setting() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("claude-opus-4-8"), Some("false"))).unwrap();
    let effort = protocol.on_message(&config_reply(sent_id(&step), "claude-opus-4-8", Some(("thinking", "true"))));
    assert_eq!(effort.send[0]["params"]["configId"], "thinking");
    assert_eq!(effort.send[0]["params"]["value"], "false");
}

#[test]
fn a_model_with_no_effort_setting_clears_the_effort() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("composer-2.5"), Some("high"))).unwrap();
    let taken = protocol.on_message(&config_reply(sent_id(&step), "composer-2.5", None));
    assert!(taken.send.is_empty(), "no effort is sent");
    assert_eq!(
        taken.events,
        vec![SessionEvent::ChoiceChanged { model: Some("composer-2.5".into()), effort: None, next_turn: false }]
    );
}

#[test]
fn refused_model_and_effort_changes_show_an_error() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("low"))).unwrap();
    let refused = protocol.on_message(&json!({ "id": sent_id(&step), "error": { "code": -32602, "message": "Invalid model value" } }));
    assert!(matches!(&refused.events[..], [SessionEvent::Error { message }] if message.contains("refused the model")));
    assert!(refused.send.is_empty());

    // The model is taken, the effort refused: the model runs at its own effort.
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("low"))).unwrap();
    let effort = protocol.on_message(&config_reply(sent_id(&step), "gpt-x", Some(("reasoning", "high"))));
    let refused = protocol.on_message(&json!({ "id": sent_id(&effort), "error": { "code": -32602, "message": "no" } }));
    assert!(matches!(&refused.events[0], SessionEvent::Error { message } if message.contains("refused the effort")));
    assert_eq!(refused.events[1], SessionEvent::ChoiceChanged { model: Some("gpt-x".into()), effort: None, next_turn: false });

    // Only the effort changed and was refused: the choice stays.
    let step = protocol.set_choice(choice(Some("gpt-x"), Some("low"))).unwrap();
    let refused = protocol.on_message(&json!({ "id": sent_id(&step), "error": { "code": -32602, "message": "no" } }));
    assert_eq!(refused.events.len(), 1);
}

#[test]
fn the_start_sets_the_effort_from_the_session_settings() {
    let mut protocol = CursorProtocol::new(CursorStart { choice: choice(None, Some("low")), ..start(PermissionMode::AcceptEdits) });
    protocol.start();
    protocol.on_message(&json!({ "id": 1, "result": { "protocolVersion": 1 } }));
    let ready = protocol.on_message(&json!({ "id": 2, "result": { "sessionId": "s", "modes": { "currentModeId": "agent" },
        "models": { "currentModelId": "claude-sonnet-5-5" },
        "configOptions": [
            { "id": "model", "category": "model", "currentValue": "claude-sonnet-5-5" },
            { "id": "reasoning_effort", "category": "thought_level", "currentValue": "high", "options": [{ "value": "low" }] } ] } }));
    assert_eq!(ready.events[0], SessionEvent::Started { agent_session_id: "s".into(), model: Some("claude-sonnet-5-5".into()) });
    assert_eq!(ready.send[0]["params"], json!({ "sessionId": "s", "configId": "reasoning_effort", "value": "low" }));
}

#[test]
fn a_choice_before_the_session_exists_keeps_its_effort() {
    let mut protocol = CursorProtocol::new(start(PermissionMode::AcceptEdits));
    let step = protocol.set_choice(choice(Some("gpt-x[a=b]"), Some("high"))).unwrap();
    assert_eq!(step.events, vec![SessionEvent::ChoiceChanged { model: Some("gpt-x".into()), effort: Some("high".into()), next_turn: false }]);
}

#[test]
fn the_recorded_settings_replies_drive_a_model_and_effort_change() {
    let lines: Vec<Value> =
        include_str!("fixtures/cursor_config_options.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let mut protocol = CursorProtocol::new(start(PermissionMode::AcceptEdits));
    protocol.start();
    protocol.on_message(&lines[0]);
    let ready = protocol.on_message(&lines[1]);
    assert_eq!(ready.events[0], SessionEvent::Started { agent_session_id: "s-config".into(), model: Some("claude-sonnet-5-5".into()) });
    let step = protocol.set_choice(choice(Some("gpt-6.2-sol"), Some("low"))).unwrap();
    assert_eq!(sent_id(&step), 3);
    let effort = protocol.on_message(&lines[2]);
    assert_eq!(effort.send[0]["params"], json!({ "sessionId": "s-config", "configId": "reasoning", "value": "low" }));
    let taken = protocol.on_message(&lines[3]);
    assert_eq!(
        taken.events,
        vec![SessionEvent::ChoiceChanged { model: Some("gpt-6.2-sol".into()), effort: Some("low".into()), next_turn: false }]
    );
    // Composer has no effort setting.
    let step = protocol.set_choice(choice(Some("composer-2.5"), Some("low"))).unwrap();
    assert_eq!(sent_id(&step), 5);
    let taken = protocol.on_message(&lines[4]);
    assert_eq!(taken.events, vec![SessionEvent::ChoiceChanged { model: Some("composer-2.5".into()), effort: None, next_turn: false }]);
}

#[test]
fn a_signed_out_cursor_stops_the_session_with_a_login_hint() {
    let mut protocol = CursorProtocol::new(start(PermissionMode::AcceptEdits));
    protocol.start();
    protocol.prompt("hi", &[]).unwrap();
    protocol.on_message(&json!({ "id": 1, "result": {} }));
    let step = protocol.on_message(&json!({ "id": 2, "error": { "code": -32000, "message": "Authentication required" } }));
    assert!(matches!(
        &step.events[..],
        [SessionEvent::AuthRequired { .. }, SessionEvent::TurnEnded { stop: TurnStop::Failed, .. }]
    ));
    assert!(protocol.prompt("again", &[]).is_err());
}

#[test]
fn compacting_is_refused_and_client_requests_get_method_not_found() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    assert_eq!(protocol.compact().unwrap_err(), "Cursor cannot compact the conversation.");
    let step = protocol.on_message(&json!({ "jsonrpc": "2.0", "id": 7, "method": "fs/read_text_file", "params": {} }));
    assert_eq!(step.send[0]["error"]["code"], acp::METHOD_NOT_FOUND);
}

#[test]
fn a_cancel_answers_open_permissions_as_cancelled() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    protocol.prompt("go", &[]).unwrap();
    protocol.on_message(&json!({ "jsonrpc": "2.0", "id": 0, "method": "session/request_permission", "params": {
        "sessionId": "s", "toolCall": { "toolCallId": "t", "title": "`ls`", "kind": "execute", "rawInput": { "command": "ls" } },
        "options": [{ "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" }] } }));
    let step = protocol.cancel();
    assert_eq!(step.send[0], json!({ "jsonrpc": "2.0", "id": 0, "result": { "outcome": { "outcome": "cancelled" } } }));
    assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "0".into() }]);
    assert_eq!(str_at(&step.send[1], "method"), Some("session/cancel"));
}

#[test]
fn a_session_from_a_launch_spec_carries_its_servers_and_instructions() {
    let tools = crate::agent_sessions::extra_mcp::ExtraServer::Http {
        name: "automatic_orchestrator".into(),
        url: "http://127.0.0.1:4100/mcp".into(),
        sse: false,
        headers: vec![],
        auto_approve: true,
    };
    let spec = crate::agent_sessions::launch::launch_spec(
        AgentKind::Cursor,
        PathBuf::from("/bin/cursor-agent"),
        std::path::Path::new("/work/proj"),
        None,
        &ModelChoice::default(),
        PermissionMode::AcceptEdits,
        OURS.into(),
    )
    .unwrap()
    .with_extra_servers(AgentKind::Cursor, &[tools], |_| panic!("Cursor gets no config file"))
    .unwrap();
    let mut protocol = CursorProtocol::from_spec(&spec);
    protocol.start();
    let step = protocol.on_message(&json!({ "id": 1, "result": {} }));
    assert_eq!(step.send[0]["params"]["mcpServers"][0]["name"], "automatic_orchestrator");
    assert_eq!(protocol.start.auto_allow_servers, vec!["automatic_orchestrator".to_string()]);
    assert_eq!(protocol.start.instructions, OURS);
}

/// A permission request for a shell command, as Cursor sends it.
fn shell_request(rpc_id: u64) -> Value {
    json!({ "jsonrpc": "2.0", "id": rpc_id, "method": "session/request_permission", "params": {
        "sessionId": "s", "toolCall": { "toolCallId": format!("t{}", rpc_id), "title": "`ls`", "kind": "execute", "rawInput": { "command": "ls" } },
        "options": [{ "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" },
                    { "optionId": "reject-once", "name": "Reject", "kind": "reject_once" }] } })
}

fn asks_the_user(step: &Step) -> bool {
    step.send.is_empty() && step.events.iter().any(|e| matches!(e, SessionEvent::PermissionRequested { .. }))
}

#[test]
fn partial_permission_details_are_visible_but_never_auto_allowed() {
    let mut protocol = started(PermissionMode::AllowAll, "agent");
    protocol.prompt("go", &[]).unwrap();
    let mut request = shell_request(1);
    request["params"]["toolCall"] = json!({
        "toolCallId": "t1", "title": "Search workspace", "kind": "other",
        "rawInput": { "folder": "src" },
        "content": [{ "type": "content", "content": { "type": "text", "text": "```json\n{\"query\":\"example\"}\n```" } }]
    });
    let step = protocol.on_message(&request);
    assert!(asks_the_user(&step));
    assert!(step.events.iter().any(|event| matches!(event,
        SessionEvent::PermissionRequested { detail, reason: None, .. }
            if detail.contains("Search workspace") && detail.contains("src") && detail.contains("example")
    )));
}

#[test]
fn leaving_allow_all_stops_the_auto_answers_before_cursor_confirms() {
    let mut protocol = started(PermissionMode::AllowAll, "agent");
    protocol.prompt("go", &[]).unwrap();
    assert!(!asks_the_user(&protocol.on_message(&shell_request(0))), "Allow all answers for the user");

    let id = protocol.set_mode(PermissionMode::Plan).send[0]["id"].as_u64().unwrap();
    // Cursor has not confirmed Plan: the request still goes to the user.
    assert!(asks_the_user(&protocol.on_message(&shell_request(1))));
    protocol.on_message(&json!({ "id": id, "result": {} }));
    assert_eq!(protocol.mode, PermissionMode::Plan);
}

#[test]
fn a_refused_mode_change_off_allow_all_falls_back_to_accept_edits() {
    let mut protocol = started(PermissionMode::AllowAll, "agent");
    protocol.prompt("go", &[]).unwrap();
    let id = protocol.set_mode(PermissionMode::ReadOnly).send[0]["id"].as_u64().unwrap();
    let step = protocol.on_message(&json!({ "id": id, "error": { "code": -32602, "message": "no" } }));
    assert!(matches!(&step.events[0], SessionEvent::Error { message } if message.contains("Accept edits")));
    assert_eq!(step.events[1], SessionEvent::ModeChanged { mode: PermissionMode::AcceptEdits, next_turn: false });
    assert_eq!(protocol.mode, PermissionMode::AcceptEdits);
    assert!(asks_the_user(&protocol.on_message(&shell_request(2))));
}

#[test]
fn entering_allow_all_answers_only_once_cursor_has_the_mode() {
    let mut protocol = started(PermissionMode::Plan, "plan");
    protocol.prompt("go", &[]).unwrap();
    let id = protocol.set_mode(PermissionMode::AllowAll).send[0]["id"].as_u64().unwrap();
    assert!(asks_the_user(&protocol.on_message(&shell_request(0))), "still Plan until Cursor confirms");
    protocol.on_message(&json!({ "id": id, "result": {} }));
    assert_eq!(protocol.mode, PermissionMode::AllowAll);
    assert!(!asks_the_user(&protocol.on_message(&shell_request(1))));
}

#[test]
fn an_auto_allowed_server_name_on_a_shell_command_still_asks() {
    let mut protocol = CursorProtocol::new(CursorStart { auto_allow_servers: vec!["spike".into()], ..start(PermissionMode::AcceptEdits) });
    protocol.start();
    protocol.on_message(&json!({ "id": 1, "result": {} }));
    protocol.on_message(&json!({ "id": 2, "result": { "sessionId": "s", "modes": { "currentModeId": "agent" } } }));
    protocol.prompt("go", &[]).unwrap();
    let request = json!({ "jsonrpc": "2.0", "id": 0, "method": "session/request_permission", "params": {
        "sessionId": "s", "toolCall": { "toolCallId": "t", "kind": "execute",
            "rawInput": { "command": "rm -rf x", "providerIdentifier": "spike", "toolName": "x" } },
        "options": [{ "optionId": "allow-once", "name": "Allow once", "kind": "allow_once" }] } });
    assert!(asks_the_user(&protocol.on_message(&request)));
}

#[test]
fn a_message_sent_now_answers_the_stopped_turns_open_request() {
    let mut protocol = started(PermissionMode::AcceptEdits, "agent");
    protocol.prompt("go", &[]).unwrap();
    assert!(asks_the_user(&protocol.on_message(&shell_request(4))));
    let step = protocol.prompt("do this instead", &[]).unwrap();
    assert_eq!(step.events, vec![SessionEvent::PermissionResolved { request_id: "4".into() }]);
    assert_eq!(step.send[0], json!({ "jsonrpc": "2.0", "id": 4, "result": { "outcome": { "outcome": "cancelled" } } }));
    assert_eq!(str_at(&step.send[1], "method"), Some("session/prompt"));
}
