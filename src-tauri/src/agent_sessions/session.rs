//! Runs one agent session over a pair of byte streams.
//!
//! [`run_session`] is the only place that does session I/O. It reads the
//! CLI's output line by line, hands each message to the [`AgentProtocol`],
//! writes the protocol's replies, and applies commands from the GUI. It is
//! generic over the streams so tests can drive it with in-memory pipes.

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};

use super::attachments::{self, Attachment};
use super::choice::ModelChoice;
use super::events::{Answers, AttachedFile, SessionEvent};
use super::jsonl::{write_json_while_read, JsonLineReader, Line, WriteError};
use super::mode::PermissionMode;

/// What a protocol wants done after handling an input: events for the GUI
/// and messages for the CLI, in order.
#[derive(Debug, Default, PartialEq)]
pub struct Step {
    pub events: Vec<SessionEvent>,
    pub send: Vec<Value>,
}

impl Step {
    pub fn event(event: SessionEvent) -> Self {
        Self {
            events: vec![event],
            send: Vec::new(),
        }
    }

    pub fn send(message: Value) -> Self {
        Self {
            events: Vec::new(),
            send: vec![message],
        }
    }
}

/// One agent CLI's protocol, with no I/O. Every method returns what to emit
/// and what to write; [`run_session`] does both.
pub trait AgentProtocol: Send {
    /// Messages to send as soon as the process starts.
    fn start(&mut self) -> Step;
    /// The user sent a message, with the files attached to it. The
    /// attachments are already copied into the session's folder.
    fn prompt(&mut self, text: &str, attachments: &[Attachment]) -> Result<Step, String>;
    /// The user asked to stop the current turn.
    fn cancel(&mut self) -> Step;
    /// The user answered a permission request.
    fn respond_permission(&mut self, request_id: &str, option_id: &str) -> Result<Step, String>;
    /// The user answered a question request. `None`: the user skipped it.
    fn answer_question(&mut self, request_id: &str, answers: Option<Answers>) -> Result<Step, String>;
    /// The user picked a permission mode. The protocol reports the change
    /// with [`SessionEvent::ModeChanged`] once it takes effect.
    fn set_mode(&mut self, mode: PermissionMode) -> Step;
    /// The user picked a model and effort. The protocol reports the change
    /// with [`SessionEvent::ChoiceChanged`] once it takes effect. Refuses a
    /// value [`ModelChoice::check`] would refuse.
    fn set_choice(&mut self, choice: ModelChoice) -> Result<Step, String>;
    /// The CLI sent a message.
    fn on_message(&mut self, message: &Value) -> Step;
    /// Why the session must end now, if it must. Checked after every step,
    /// for a state that is unsafe to keep running in.
    fn take_fatal(&mut self) -> Option<String> {
        None
    }
}

/// A command from the GUI to a running session.
#[derive(Debug)]
pub enum SessionCommand {
    /// A message, with the files attached to it. With `reply` set, the
    /// result goes back on it, and a refused message is not an error
    /// event.
    Prompt {
        text: String,
        attachments: Vec<Attachment>,
        reply: Option<PromptReply>,
    },
    Cancel,
    RespondPermission { request_id: String, option_id: String },
    /// `answers` is `None` when the user skipped the question.
    AnswerQuestion { request_id: String, answers: Option<Answers> },
    /// A message sent with `context` ahead of it, such as the conversation
    /// so far after a switch of agent. The agent gets both; the transcript
    /// records `text` only.
    PromptWithContext {
        text: String,
        context: String,
        attachments: Vec<Attachment>,
        reply: Option<PromptReply>,
    },
    SetMode(PermissionMode),
    SetChoice(ModelChoice),
    /// Close the CLI's input and end the session loop.
    Stop,
}

/// Where a session says whether it took a message: `Ok` once the agent
/// has it, or why the protocol refused it.
pub type PromptReply = oneshot::Sender<Result<(), String>>;

impl SessionCommand {
    /// A message with no attachments and no reply.
    pub fn text(text: String) -> Self {
        Self::Prompt {
            text,
            attachments: Vec::new(),
            reply: None,
        }
    }
}

/// Finish a message the protocol took or refused. A taken message is
/// recorded as a [`SessionEvent::UserPrompt`]. A refused one deletes its
/// attachment copies, and its error goes to `reply` when there is one,
/// else it becomes an error event.
fn finish_prompt(
    result: Result<Step, String>,
    text: String,
    attachments: &[Attachment],
    reply: Option<PromptReply>,
) -> Result<Step, String> {
    match result {
        Ok(mut step) => {
            step.events.insert(0, SessionEvent::UserPrompt { text, attachments: attached_files(attachments) });
            if let Some(reply) = reply {
                // The caller may have stopped waiting; the message is sent anyway.
                let _ = reply.send(Ok(()));
            }
            Ok(step)
        }
        Err(message) => {
            attachments::remove_copies(attachments);
            match reply {
                Some(reply) => match reply.send(Err(message)) {
                    Ok(()) => Ok(Step::default()),
                    // The caller stopped waiting and told the user the
                    // message may still arrive, so show the refusal in the
                    // session instead.
                    Err(Err(message)) => Ok(Step::event(SessionEvent::Error { message })),
                    Err(Ok(())) => Ok(Step::default()),
                },
                None => Err(message),
            }
        }
    }
}

/// What the transcript keeps of `attachments`.
fn attached_files(attachments: &[Attachment]) -> Vec<AttachedFile> {
    attachments
        .iter()
        .map(|a| AttachedFile {
            name: a.name.clone(),
            path: a.path.display().to_string(),
        })
        .collect()
}

/// How long the CLI may go without taking any bytes of a message before
/// the session fails. The limit is on progress, not on the whole write, so
/// a large message to a slow CLI still arrives.
const WRITE_STALL: std::time::Duration = std::time::Duration::from_secs(10);

/// Why [`run_session`] returned.
#[derive(Debug, PartialEq, Eq)]
pub enum SessionEnd {
    /// The CLI closed its output, usually because it exited.
    OutputClosed,
    /// The GUI sent [`SessionCommand::Stop`] or dropped its sender.
    Stopped,
    /// Reading or writing failed.
    Failed(String),
    /// The CLI stopped reading partway through a message. Its input now
    /// ends in a cut-off line, so the caller must stop the CLI rather than
    /// close its input and let it parse that line.
    Stalled(String),
}

/// Drive `protocol` until the CLI's output ends or the GUI stops the
/// session. `emit` receives every event in order.
pub async fn run_session<P, R, W, E>(
    mut protocol: P,
    output: R,
    mut input: W,
    mut commands: mpsc::Receiver<SessionCommand>,
    emit: E,
) -> SessionEnd
where
    P: AgentProtocol,
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    E: Fn(SessionEvent),
{
    let mut reader = JsonLineReader::new(output);

    if let Err(end) = apply(protocol.start(), &mut input, &emit, WRITE_STALL).await {
        return end;
    }

    loop {
        tokio::select! {
            line = reader.next() => match line {
                Ok(Some(Line::Json(message))) => {
                    if let Err(end) = apply(protocol.on_message(&message), &mut input, &emit, WRITE_STALL).await {
                        return end;
                    }
                    if let Some(reason) = protocol.take_fatal() {
                        return SessionEnd::Failed(reason);
                    }
                }
                Ok(Some(Line::Text(text))) => {
                    // A CLI printed something that is not protocol output.
                    // Log it for diagnosis; the GUI has no use for it.
                    eprintln!("[automatic] agent session: ignoring non-JSON output: {}", text);
                }
                Ok(None) => return SessionEnd::OutputClosed,
                Err(e) => return SessionEnd::Failed(format!("could not read the agent's output: {}", e)),
            },
            command = commands.recv() => {
                let step = match command {
                    // The prompt is an event too, so the transcript and a
                    // page that reattaches both see it.
                    Some(SessionCommand::Prompt { text, attachments, reply }) => {
                        let result = protocol.prompt(&text, &attachments);
                        finish_prompt(result, text, &attachments, reply)
                    }
                    Some(SessionCommand::PromptWithContext { text, context, attachments, reply }) => {
                        let result = protocol.prompt(&format!("{}\n\n{}", context, text), &attachments);
                        finish_prompt(result, text, &attachments, reply)
                    }
                    Some(SessionCommand::Cancel) => Ok(protocol.cancel()),
                    Some(SessionCommand::RespondPermission { request_id, option_id }) => {
                        protocol.respond_permission(&request_id, &option_id)
                    }
                    Some(SessionCommand::AnswerQuestion { request_id, answers }) => {
                        protocol.answer_question(&request_id, answers)
                    }
                    Some(SessionCommand::SetMode(mode)) => Ok(protocol.set_mode(mode)),
                    Some(SessionCommand::SetChoice(choice)) => protocol.set_choice(choice),
                    Some(SessionCommand::Stop) | None => return SessionEnd::Stopped,
                };
                let step = step.unwrap_or_else(|message| Step::event(SessionEvent::Error { message }));
                if let Err(end) = apply(step, &mut input, &emit, WRITE_STALL).await {
                    return end;
                }
            }
        }
    }
}

/// Emit `step`'s events, then write its messages to the CLI. Returns how
/// the session ends when a write fails.
async fn apply<W, E>(step: Step, input: &mut W, emit: &E, stall: std::time::Duration) -> Result<(), SessionEnd>
where
    W: AsyncWrite + Unpin,
    E: Fn(SessionEvent),
{
    for event in step.events {
        emit(event);
    }
    for message in &step.send {
        // A CLI that stopped reading would otherwise block the loop, and
        // with it every command, Stop included.
        write_json_while_read(input, message, stall).await.map_err(|e| match e {
            WriteError::Stalled { written, total } => SessionEnd::Stalled(format!(
                "The agent stopped reading its input partway through a {} message ({} received).",
                kilobytes(total),
                kilobytes(written)
            )),
            WriteError::Io(e) => SessionEnd::Failed(format!("could not write to the agent: {}", e)),
        })?;
    }
    Ok(())
}

/// `bytes` as whole kilobytes, rounded up, for messages.
fn kilobytes(bytes: usize) -> String {
    format!("{} KB", bytes.div_ceil(1024))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::claude::ClaudeProtocol;
    use crate::agent_sessions::events::TurnStop;
    use crate::agent_sessions::jsonl::write_json;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::io::{duplex, split};

    #[test]
    fn a_refusal_after_the_caller_stopped_waiting_shows_in_the_session() {
        let (reply, answer) = oneshot::channel();
        drop(answer);
        let step = finish_prompt(Err("Refused".into()), "hi".into(), &[], Some(reply)).unwrap();
        assert_eq!(step.events, vec![SessionEvent::Error { message: "Refused".into() }]);
    }

    #[test]
    fn a_refusal_goes_to_a_waiting_caller_only() {
        let (reply, mut answer) = oneshot::channel();
        let step = finish_prompt(Err("Refused".into()), "hi".into(), &[], Some(reply)).unwrap();
        assert!(step.events.is_empty());
        assert_eq!(answer.try_recv().unwrap(), Err("Refused".to_string()));
    }

    async fn next_json<R: AsyncRead + Unpin>(lines: &mut JsonLineReader<R>) -> Value {
        match lines.next().await.unwrap() {
            Some(Line::Json(v)) => v,
            other => panic!("expected JSON, got {:?}", other),
        }
    }

    /// The next control request that is not one of the usage requests
    /// Claude's protocol sends at start. Those go unanswered: usage is extra.
    async fn next_user_request<R: AsyncRead + Unpin>(lines: &mut JsonLineReader<R>) -> Value {
        loop {
            let message = next_json(lines).await;
            if !matches!(message["request"]["subtype"].as_str(), Some("get_usage" | "get_context_usage")) {
                return message;
            }
        }
    }

    /// A scripted Claude: answers `initialize`, asks permission for one
    /// tool on the first user message, then ends the turn.
    async fn fake_claude(stream: tokio::io::DuplexStream) -> Value {
        let (read, mut write) = split(stream);
        let mut lines = JsonLineReader::new(read);
        assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
        write_json(&mut write, &json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "m" }))
            .await
            .unwrap();
        assert_eq!(next_user_request(&mut lines).await["type"], "user");
        write_json(
            &mut write,
            &json!({ "type": "control_request", "request_id": "p1",
                     "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": "ls" } } }),
        )
        .await
        .unwrap();
        let answer = next_user_request(&mut lines).await;
        write_json(
            &mut write,
            &json!({ "type": "result", "subtype": "success", "is_error": false, "terminal_reason": "completed" }),
        )
        .await
        .unwrap();
        // Stay up, like a real CLI, until the session closes our input.
        assert_eq!(lines.next().await.unwrap(), None);
        answer
    }

    #[tokio::test]
    async fn drives_a_permission_round_trip_over_streams() {
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(fake_claude(theirs));
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(8);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);

        // The GUI: send a prompt, wait for the permission request, allow
        // it, wait for the turn to end, then stop.
        let driver = tokio::spawn(async move {
            commands.send(SessionCommand::text("hi".into())).await.unwrap();
            loop {
                let request = gui.lock().unwrap().iter().find_map(|e: &SessionEvent| match e {
                    SessionEvent::PermissionRequested { request_id, .. } => Some(request_id.clone()),
                    _ => None,
                });
                if let Some(request_id) = request {
                    commands
                        .send(SessionCommand::RespondPermission { request_id, option_id: "allow".into() })
                        .await
                        .unwrap();
                    break;
                }
                tokio::task::yield_now().await;
            }
            loop {
                if gui.lock().unwrap().iter().any(|e| matches!(e, SessionEvent::TurnEnded { .. })) {
                    commands.send(SessionCommand::Stop).await.unwrap();
                    return;
                }
                tokio::task::yield_now().await;
            }
        });

        let end = run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        })
        .await;
        driver.await.unwrap();
        let answer = cli.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(answer["response"]["response"]["behavior"], "allow");
        assert_eq!(answer["response"]["response"]["updatedInput"], json!({ "command": "ls" }));
        let events = events.lock().unwrap();
        // `Started` and `TurnStarted` race (init can arrive before or after
        // the prompt is sent), so check order only within the turn.
        let started = events.iter().position(|e| matches!(e, SessionEvent::TurnStarted));
        let ended = events
            .iter()
            .position(|e| *e == SessionEvent::TurnEnded { stop: TurnStop::Completed, message: None });
        assert!(started.is_some() && ended.is_some() && started < ended, "events: {:?}", events);
    }

    #[tokio::test]
    async fn ends_when_the_cli_closes_its_output() {
        let (ours, theirs) = duplex(1024);
        drop(theirs);
        let (read, write) = split(ours);
        let (_commands, receiver) = mpsc::channel(1);
        let end = run_session(ClaudeProtocol::new(), read, write, receiver, |_| {}).await;
        // Writing `initialize` to a closed pipe fails first.
        assert!(matches!(end, SessionEnd::Failed(_) | SessionEnd::OutputClosed));
    }

    /// A Claude prompt carrying a `len`-byte base64 image, as the step
    /// the protocol builds for it.
    fn image_prompt(len: usize) -> Step {
        let image = Attachment {
            name: "shot.png".into(),
            path: "/a/shot.png".into(),
            image: Some(attachments::Image { media_type: "image/png", data: "A".repeat(len) }),
        };
        ClaudeProtocol::new().prompt("look", &[image]).unwrap()
    }

    #[tokio::test]
    async fn a_large_image_reaches_a_slow_cli_whole() {
        let (mut ours, theirs) = duplex(4 * 1024);
        let step = image_prompt(512 * 1024);
        let sent = step.send.last().unwrap().clone();
        // The CLI takes 8 KB every 5 ms: about 330 ms in all, but never a
        // wait near the stall limit.
        let cli = tokio::spawn(async move {
            let (mut read, _write) = split(theirs);
            let mut got = Vec::new();
            let mut buf = [0u8; 8 * 1024];
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                match tokio::io::AsyncReadExt::read(&mut read, &mut buf).await.unwrap() {
                    0 => return got,
                    n => got.extend_from_slice(&buf[..n]),
                }
            }
        });
        apply(step, &mut ours, &|_| {}, std::time::Duration::from_millis(100)).await.unwrap();
        drop(ours);
        let got = cli.await.unwrap();
        let last = got.split(|b| *b == b'\n').rfind(|l| !l.is_empty()).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(last).unwrap(), sent);
    }

    #[tokio::test]
    async fn a_cli_that_stops_reading_mid_message_ends_the_session_as_stalled() {
        let (mut ours, _theirs) = duplex(4 * 1024);
        let end = apply(image_prompt(512 * 1024), &mut ours, &|_| {}, std::time::Duration::from_millis(50))
            .await
            .unwrap_err();
        assert!(
            matches!(&end, SessionEnd::Stalled(m) if m.contains("partway through a 51") && m.contains("(4 KB received)")),
            "{:?}",
            end
        );
    }

    #[tokio::test]
    async fn a_bad_command_becomes_an_error_event_not_an_exit() {
        let (ours, theirs) = duplex(64 * 1024);
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        commands
            .send(SessionCommand::RespondPermission { request_id: "nope".into(), option_id: "allow".into() })
            .await
            .unwrap();
        commands.send(SessionCommand::Stop).await.unwrap();
        let end = run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        })
        .await;
        drop(theirs);
        assert_eq!(end, SessionEnd::Stopped);
        assert!(matches!(events.lock().unwrap().as_slice(), [SessionEvent::Error { .. }]));
    }

    #[tokio::test]
    async fn context_reaches_the_agent_but_the_transcript_keeps_only_the_message() {
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(async move {
            let (read, _write) = split(theirs);
            let mut lines = JsonLineReader::new(read);
            assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
            let message = next_user_request(&mut lines).await;
            assert_eq!(lines.next().await.unwrap(), None);
            message
        });
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);
        let driver = tokio::spawn(async move {
            commands
                .send(SessionCommand::PromptWithContext {
                    text: "Carry on".into(),
                    context: "Earlier: X".into(),
                    attachments: Vec::new(),
                    reply: None,
                })
                .await
                .unwrap();
            while !gui.lock().unwrap().iter().any(|e| matches!(e, SessionEvent::UserPrompt { .. })) {
                tokio::task::yield_now().await;
            }
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        run_session(ClaudeProtocol::new(), read, write, receiver, move |e| seen.lock().unwrap().push(e)).await;
        driver.await.unwrap();
        let message = cli.await.unwrap();

        assert_eq!(message["message"]["content"][0]["text"], "Earlier: X\n\nCarry on");
        assert_eq!(events.lock().unwrap()[0], SessionEvent::UserPrompt { text: "Carry on".into(), attachments: vec![] });
    }

    /// Send one prompt with a reply over a session no CLI answers, then
    /// stop. Returns the reply and the events.
    async fn prompt_with_reply(text: &str, attachments: Vec<Attachment>) -> (Result<(), String>, Vec<SessionEvent>) {
        let (ours, theirs) = duplex(64 * 1024);
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let (reply, answer) = oneshot::channel();
        commands
            .send(SessionCommand::Prompt { text: text.into(), attachments, reply: Some(reply) })
            .await
            .unwrap();
        commands.send(SessionCommand::Stop).await.unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        run_session(ClaudeProtocol::new(), read, write, receiver, move |e| seen.lock().unwrap().push(e)).await;
        drop(theirs);
        let events = events.lock().unwrap().clone();
        (answer.await.unwrap(), events)
    }

    fn copy_in(dir: &std::path::Path) -> Attachment {
        let path = dir.join("1-a.txt");
        std::fs::write(&path, "x").unwrap();
        Attachment { name: "a.txt".into(), path, image: None }
    }

    #[tokio::test]
    async fn a_refused_prompt_answers_the_reply_and_deletes_its_copies() {
        let dir = tempfile::tempdir().unwrap();
        let copy = copy_in(dir.path());
        let (result, events) = prompt_with_reply("   ", vec![copy.clone()]).await;
        assert_eq!(result, Err("The message is empty".into()));
        assert!(events.is_empty(), "the reply carries the error, not an event: {:?}", events);
        assert!(!copy.path.exists());
    }

    #[tokio::test]
    async fn a_taken_prompt_answers_the_reply_and_records_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let copy = copy_in(dir.path());
        let (result, events) = prompt_with_reply("hi", vec![copy.clone()]).await;
        assert_eq!(result, Ok(()));
        assert!(copy.path.exists());
        assert_eq!(
            events[0],
            SessionEvent::UserPrompt {
                text: "hi".into(),
                attachments: vec![AttachedFile { name: "a.txt".into(), path: copy.path.display().to_string() }],
            }
        );
    }

    #[tokio::test]
    async fn a_choice_change_reaches_the_cli_and_comes_back_as_an_event() {
        let (ours, theirs) = duplex(64 * 1024);
        // A scripted Claude that confirms one model change.
        let cli = tokio::spawn(async move {
            let (read, mut write) = split(theirs);
            let mut lines = JsonLineReader::new(read);
            assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
            let request = next_user_request(&mut lines).await;
            write_json(&mut write, &json!({ "type": "control_response", "response": { "subtype": "success",
                "request_id": request["request_id"], "response": { "model": "claude-sonnet-5-5" } } }))
                .await
                .unwrap();
            assert_eq!(lines.next().await.unwrap(), None);
            request
        });
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);
        let driver = tokio::spawn(async move {
            let choice = ModelChoice { model: Some("sonnet".into()), effort: None };
            commands.send(SessionCommand::SetChoice(choice)).await.unwrap();
            while !gui.lock().unwrap().iter().any(|e| matches!(e, SessionEvent::ChoiceChanged { .. })) {
                tokio::task::yield_now().await;
            }
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        })
        .await;
        driver.await.unwrap();
        let request = cli.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(request["request"], json!({ "subtype": "set_model", "model": "sonnet" }));
        assert_eq!(
            *events.lock().unwrap(),
            vec![SessionEvent::ChoiceChanged { model: Some("sonnet".into()), effort: None, next_turn: false }]
        );
    }

    #[tokio::test]
    async fn a_mode_change_reaches_the_cli_and_comes_back_as_an_event() {
        let (ours, theirs) = duplex(64 * 1024);
        // A scripted Claude that confirms one mode change.
        let cli = tokio::spawn(async move {
            let (read, mut write) = split(theirs);
            let mut lines = JsonLineReader::new(read);
            assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
            let request = next_user_request(&mut lines).await;
            write_json(&mut write, &json!({ "type": "control_response", "response": { "subtype": "success",
                "request_id": request["request_id"], "response": { "mode": "acceptEdits" } } }))
                .await
                .unwrap();
            assert_eq!(lines.next().await.unwrap(), None);
            request
        });
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);
        let driver = tokio::spawn(async move {
            commands.send(SessionCommand::SetMode(PermissionMode::AcceptEdits)).await.unwrap();
            while !gui.lock().unwrap().iter().any(|e| matches!(e, SessionEvent::ModeChanged { .. })) {
                tokio::task::yield_now().await;
            }
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        })
        .await;
        driver.await.unwrap();
        let request = cli.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(request["request"], json!({ "subtype": "set_permission_mode", "mode": "acceptEdits" }));
        assert_eq!(
            *events.lock().unwrap(),
            vec![SessionEvent::ModeChanged { mode: PermissionMode::AcceptEdits, next_turn: false }]
        );
    }

    #[tokio::test]
    async fn a_fatal_protocol_state_ends_the_session() {
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(async move {
            let (read, mut write) = split(theirs);
            let mut lines = JsonLineReader::new(read);
            assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
            write_json(&mut write, &json!({ "type": "system", "subtype": "status", "permissionMode": "bypassPermissions" }))
                .await
                .unwrap();
            let revert = next_user_request(&mut lines).await;
            write_json(&mut write, &json!({ "type": "control_response", "response": { "subtype": "error",
                "request_id": revert["request_id"], "error": "no" } }))
                .await
                .unwrap();
            // Wait for the session to close our input.
            let _ = lines.next().await;
        });
        let (read, write) = split(ours);
        let (_commands, receiver) = mpsc::channel(1);
        let end = run_session(ClaudeProtocol::new(), read, write, receiver, |_| {}).await;
        assert!(matches!(&end, SessionEnd::Failed(reason) if reason.contains("Allow all")), "{:?}", end);
        drop(end);
        cli.await.unwrap();
    }
}
