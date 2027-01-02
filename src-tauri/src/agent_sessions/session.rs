//! Runs one agent session over a pair of byte streams.
//!
//! [`run_session`] is the only place that does session I/O. It reads the
//! CLI's output line by line, hands each message to the [`AgentProtocol`],
//! writes the protocol's replies, and applies commands from the GUI. It is
//! generic over the streams so tests can drive it with in-memory pipes.

use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::attachments::{self, Attachment};
use super::choice::ModelChoice;
use super::events::{Answers, AttachedFile, PromptOrigin, SessionEvent};
use super::jsonl::{json_line, write_line, JsonLineReader, Line};
use super::mode::PermissionMode;
use super::next_step::NextStepState;
use super::pause::{while_paused, WhilePaused, PAUSED_TEXT};
use super::retry::{RetryTimer, CARRY_ON, RETRY_DELAYS};
use super::task_move_log::TaskMove;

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
    /// The user asked to compact the conversation. Refused while a turn
    /// runs. The protocol reports the result with
    /// [`SessionEvent::Compacted`].
    fn compact(&mut self) -> Result<Step, String>;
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
    /// event. `origin` is `None` for the user's own message; the recorded
    /// prompt carries it.
    Prompt {
        text: String,
        attachments: Vec<Attachment>,
        reply: Option<PromptReply>,
        origin: Option<PromptOrigin>,
    },
    /// `message`, a prompt of the user, sent with the Next Step bar's Merge
    /// button. `press` is recorded right after that prompt, in the same go,
    /// and not at all when the session does not take the message. So a later
    /// message can never be taken for the one of the press.
    MergePress { message: Box<SessionCommand>, press: Box<TaskMove> },
    Cancel,
    RespondPermission { request_id: String, option_id: String },
    /// `answers` is `None` when the user skipped the question. `origin` and
    /// `reply` are as for [`SessionCommand::Prompt`]: an answer that goes in
    /// as a message is recorded with that origin.
    AnswerQuestion {
        request_id: String,
        answers: Option<Answers>,
        reply: Option<PromptReply>,
        origin: Option<PromptOrigin>,
    },
    /// A message sent with `context` ahead of it, such as the conversation
    /// so far after a switch of agent. The agent gets both; the transcript
    /// records `text` only.
    PromptWithContext {
        text: String,
        context: String,
        attachments: Vec<Attachment>,
        reply: Option<PromptReply>,
        /// Who sent it, when it was not the user.
        origin: Option<PromptOrigin>,
    },
    SetMode(PermissionMode),
    SetChoice(ModelChoice),
    /// Compact the conversation. With `reply` set, the result goes back on
    /// it, as for [`SessionCommand::Prompt`].
    Compact { reply: Option<PromptReply> },
    /// Give the session a new title. Becomes a `Renamed` event; nothing
    /// goes to the CLI. `reply` hears once the event went out, so the
    /// caller knows the running session's record took the title.
    Rename { title: String, reply: oneshot::Sender<()> },
    /// Store the work state the Next Step check found. Becomes a
    /// `WorkStateChanged` event, as `Rename` does for the title. `reply`
    /// hears once the event went out.
    WorkState { state: NextStepState, reply: oneshot::Sender<()> },
    /// Store the user's complete mark. Becomes a `CompleteMarked` event.
    /// `reply` hears once the event went out.
    Complete { complete: Option<bool>, reply: oneshot::Sender<()> },
    /// Record an event Automatic made that changes what the session waits
    /// for, such as a session request. `reply` hears once it went out.
    Record { event: SessionEvent, reply: oneshot::Sender<()> },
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
            origin: None,
        }
    }
}

/// Finish a message the protocol took or refused. A taken message is
/// recorded as a [`SessionEvent::UserPrompt`] with its `origin`, and its
/// `reply` comes back unsent: the caller sends it with [`confirm_prompt`]
/// once the step's events are out. A refused one deletes its attachment
/// copies, and its error goes to `reply` when there is one, else it
/// becomes an error event.
fn finish_prompt(
    result: Result<Step, String>,
    text: String,
    attachments: &[Attachment],
    reply: Option<PromptReply>,
    origin: Option<PromptOrigin>,
) -> (Result<Step, String>, Option<PromptReply>) {
    match result {
        Ok(mut step) => {
            step.events.insert(0, SessionEvent::UserPrompt { text, attachments: attached_files(attachments), origin });
            (Ok(step), reply)
        }
        Err(message) => {
            attachments::remove_copies(attachments);
            (refuse(message, reply), None)
        }
    }
}

/// What is left of a command that reached a paused session.
enum Unsettled {
    /// The session handles it as usual.
    Command(Option<SessionCommand>),
    /// It was answered already, and leaves only this step.
    Step(Step),
}

/// Whether `command` is a message about a queue whose sender stopped waiting
/// before the session read it. The turn it gives may belong to another
/// session by now, so it must not reach the agent.
fn is_expired(command: Option<&SessionCommand>) -> bool {
    matches!(
        command,
        Some(
            SessionCommand::Prompt { reply: Some(reply), origin: Some(PromptOrigin::Queue), .. }
            | SessionCommand::PromptWithContext { reply: Some(reply), origin: Some(PromptOrigin::Queue), .. }
        ) if reply.is_closed()
    )
}

/// Answer a message a paused session does not send: a second pause counts
/// as sent, and one from an orchestrator, the engine, the merge queue or a queue is refused, as is an
/// orchestrator's answer to a question. Any
/// other command comes back as it was.
fn settle_while_paused(command: Option<SessionCommand>) -> Unsettled {
    let verdict = match &command {
        Some(
            SessionCommand::Prompt { origin, .. }
            | SessionCommand::PromptWithContext { origin, .. }
            | SessionCommand::AnswerQuestion { origin, .. },
        ) => while_paused(origin.as_ref()),
        _ => WhilePaused::Send,
    };
    let (attachments, reply) = match command {
        Some(
            SessionCommand::Prompt { attachments, reply, .. } | SessionCommand::PromptWithContext { attachments, reply, .. },
        ) if verdict != WhilePaused::Send => (attachments, reply),
        Some(SessionCommand::AnswerQuestion { reply, .. }) if verdict != WhilePaused::Send => (Vec::new(), reply),
        command => return Unsettled::Command(command),
    };
    attachments::remove_copies(&attachments);
    if verdict == WhilePaused::Refuse {
        let step = refuse(PAUSED_TEXT.into(), reply);
        return Unsettled::Step(step.unwrap_or_else(|message| Step::event(SessionEvent::Error { message })));
    }
    if let Some(reply) = reply {
        // The caller may have stopped waiting; the session is paused anyway.
        let _ = reply.send(Ok(()));
    }
    Unsettled::Step(Step::default())
}

/// Tell the caller of a taken message how it went, after its step was
/// applied. The reply waits until then because the step's events set the
/// session's activity: a caller that reads the activity once it hears
/// back must see the turn that started. Orchestrators count working
/// sessions this way to keep to their limit.
fn confirm_prompt(reply: Option<PromptReply>, applied: &Result<(), SessionEnd>) {
    let Some(reply) = reply else { return };
    let outcome = match applied {
        Ok(()) => Ok(()),
        Err(_) => Err("The session ended before the message reached the agent.".to_string()),
    };
    // The caller may have stopped waiting; the message is sent anyway.
    let _ = reply.send(outcome);
}

/// Finish an answer the protocol took or refused, as [`finish_compact`]
/// does. A protocol that sends the answer as a message records it as the
/// user's, so the message gets the `origin` of who answered here.
fn finish_answer(result: Result<Step, String>, reply: Option<PromptReply>, origin: Option<PromptOrigin>) -> Result<Step, String> {
    let mut step = finish_compact(result, reply)?;
    for event in &mut step.events {
        if let SessionEvent::UserPrompt { origin: recorded, .. } = event {
            recorded.clone_from(&origin);
        }
    }
    Ok(step)
}

/// Finish a compaction the protocol took or refused, as [`finish_prompt`]
/// does for a message. Nothing is added to the transcript: the protocol
/// reports the compaction itself.
fn finish_compact(result: Result<Step, String>, reply: Option<PromptReply>) -> Result<Step, String> {
    match result {
        Ok(step) => {
            if let Some(reply) = reply {
                // The caller may have stopped waiting; the request is sent anyway.
                let _ = reply.send(Ok(()));
            }
            Ok(step)
        }
        Err(message) => refuse(message, reply),
    }
}

/// Send a refusal to `reply` when there is one, else return it as an
/// error, which becomes an error event.
fn refuse(message: String, reply: Option<PromptReply>) -> Result<Step, String> {
    match reply {
        Some(reply) => match reply.send(Err(message)) {
            Ok(()) => Ok(Step::default()),
            // The caller stopped waiting and told the user the request may
            // still go through, so show the refusal in the session instead.
            Err(Err(message)) => Ok(Step::event(SessionEvent::Error { message })),
            Err(Ok(())) => Ok(Step::default()),
        },
        None => Err(message),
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

/// Why [`run_session`] returned.
#[derive(Debug, PartialEq, Eq)]
pub enum SessionEnd {
    /// The CLI closed its output, usually because it exited.
    OutputClosed,
    /// The GUI sent [`SessionCommand::Stop`] or dropped its sender.
    Stopped,
    /// Reading or writing failed.
    Failed(String),
}

/// Drive `protocol` until the CLI's output ends or the GUI stops the
/// session. `emit` receives every event in order. A turn that fails on a
/// fault that may pass is retried on [`RETRY_DELAYS`]. `paused` says
/// whether the session starts paused, for one that resumes. The loop owns
/// the pause from then on: each message the agent takes sets it. A paused
/// session is not retried, takes no second pause, and refuses messages from
/// its orchestrator and the engine.
pub async fn run_session<P, R, W, E>(
    protocol: P,
    output: R,
    input: W,
    commands: mpsc::Receiver<SessionCommand>,
    emit: E,
    paused: bool,
) -> SessionEnd
where
    P: AgentProtocol,
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    E: Fn(SessionEvent),
{
    run_session_with_retries(protocol, output, input, commands, emit, RETRY_DELAYS, paused).await
}

/// [`run_session`] with the retry waits given, so a test does not wait an
/// hour for the real ones.
pub async fn run_session_with_retries<P, R, W, E>(
    mut protocol: P,
    output: R,
    mut input: W,
    mut commands: mpsc::Receiver<SessionCommand>,
    emit: E,
    delays: &'static [Duration],
    paused: bool,
) -> SessionEnd
where
    P: AgentProtocol,
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    E: Fn(SessionEvent),
{
    let mut reader = JsonLineReader::new(output);
    let mut retries = RetryTimer::new(delays).starting_paused(paused);

    // A CLI can stop reading its input for a while. Claude Code does so
    // until its startup, MCP servers included, is done, which can take
    // tens of seconds. Writing in a future of its own keeps the loop
    // reading output and taking commands, Stop included, meanwhile, so a
    // pause needs no time limit. Lines go out in the order queued.
    let (outbox, mut queued) = mpsc::unbounded_channel::<Vec<u8>>();
    let writer = async move {
        while let Some(line) = queued.recv().await {
            if let Err(e) = write_line(&mut input, &line).await {
                return e;
            }
        }
        // The loop below holds `outbox` until it returns, so the queue
        // never closes while this future is polled.
        std::future::pending().await
    };
    tokio::pin!(writer);

    if let Err(end) = apply(protocol.start(), &mut retries, &outbox, &emit) {
        return end;
    }

    loop {
        // Only a waiting retry arms the timer. Without one, its branch is off.
        let wake = retries.due().unwrap_or_else(Instant::now);
        tokio::select! {
            _ = tokio::time::sleep_until(wake), if retries.due().is_some() => {
                retries.fired();
                let step = match protocol.prompt(CARRY_ON, &[]) {
                    Ok(step) => step,
                    // The announced retry will not come, so it is taken back.
                    Err(message) => Step {
                        events: vec![SessionEvent::RetryCancelled, SessionEvent::Error { message }],
                        send: Vec::new(),
                    },
                };
                if let Err(end) = apply(step, &mut retries, &outbox, &emit) {
                    return end;
                }
            }
            error = &mut writer => {
                return SessionEnd::Failed(format!("could not write to the agent: {}", error));
            }
            line = reader.next() => match line {
                Ok(Some(Line::Json(message))) => {
                    if let Err(end) = apply(protocol.on_message(&message), &mut retries, &outbox, &emit) {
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
                if is_expired(command.as_ref()) {
                    eprintln!("[automatic] agent session: dropped a message about a queue that was read too late");
                    continue;
                }
                let (command, press) = match command {
                    Some(SessionCommand::MergePress { message, press }) => (Some(*message), Some(press)),
                    command => (command, None),
                };
                let command = if retries.paused() {
                    match settle_while_paused(command) {
                        Unsettled::Command(command) => command,
                        Unsettled::Step(step) => {
                            if let Err(end) = apply(step, &mut retries, &outbox, &emit) {
                                return end;
                            }
                            continue;
                        }
                    }
                } else {
                    command
                };
                // A message, a compaction or a stop is the user acting. It
                // drops a waiting retry and starts the count again.
                if matches!(
                    command,
                    Some(SessionCommand::Prompt { .. }
                        | SessionCommand::PromptWithContext { .. }
                        | SessionCommand::Compact { .. }
                        | SessionCommand::Cancel)
                ) {
                    for event in retries.user_acted() {
                        emit(event);
                    }
                }
                // A taken message's caller, told once its step is applied.
                let mut taken: Option<PromptReply> = None;
                let step = match command {
                    // The prompt is an event too, so the transcript and a
                    // page that reattaches both see it.
                    Some(SessionCommand::Prompt { text, attachments, reply, origin }) => {
                        let result = protocol.prompt(&text, &attachments);
                        let (step, reply) = finish_prompt(result, text, &attachments, reply, origin);
                        taken = reply;
                        step
                    }
                    Some(SessionCommand::PromptWithContext { text, context, attachments, reply, origin }) => {
                        let result = protocol.prompt(&format!("{}\n\n{}", context, text), &attachments);
                        let (step, reply) = finish_prompt(result, text, &attachments, reply, origin);
                        taken = reply;
                        step
                    }
                    Some(SessionCommand::Cancel) => Ok(protocol.cancel()),
                    Some(SessionCommand::RespondPermission { request_id, option_id }) => {
                        protocol.respond_permission(&request_id, &option_id)
                    }
                    Some(SessionCommand::AnswerQuestion { request_id, answers, reply, origin }) => {
                        finish_answer(protocol.answer_question(&request_id, answers), reply, origin)
                    }
                    Some(SessionCommand::SetMode(mode)) => Ok(protocol.set_mode(mode)),
                    Some(SessionCommand::SetChoice(choice)) => protocol.set_choice(choice),
                    Some(SessionCommand::Compact { reply }) => finish_compact(protocol.compact(), reply),
                    Some(SessionCommand::Rename { title, reply }) => {
                        emit(SessionEvent::Renamed { title });
                        // A caller that stopped waiting needs no answer.
                        let _ = reply.send(());
                        continue;
                    }
                    Some(SessionCommand::WorkState { state, reply }) => {
                        emit(SessionEvent::WorkStateChanged { state });
                        let _ = reply.send(());
                        continue;
                    }
                    Some(SessionCommand::Complete { complete, reply }) => {
                        emit(SessionEvent::CompleteMarked { complete });
                        let _ = reply.send(());
                        continue;
                    }
                    Some(SessionCommand::Record { event, reply }) => {
                        emit(event);
                        let _ = reply.send(());
                        continue;
                    }
                    // Taken apart above, and never one inside another.
                    Some(SessionCommand::MergePress { .. }) => Err("This is not a message".into()),
                    Some(SessionCommand::Stop) | None => return SessionEnd::Stopped,
                };
                let step = step.unwrap_or_else(|message| Step::event(SessionEvent::Error { message }));
                let taken_prompt = matches!(step.events.first(), Some(SessionEvent::UserPrompt { .. }));
                let applied = apply(step, &mut retries, &outbox, &emit);
                if let (Ok(()), true, Some(press)) = (&applied, taken_prompt, press) {
                    emit(SessionEvent::TaskStatusUpdated(press));
                }
                confirm_prompt(taken, &applied);
                if let Err(end) = applied {
                    return end;
                }
            }
        }
    }
}

/// Emit `step`'s events, then queue its messages for the CLI. Returns how
/// the session ends when a message cannot be queued.
fn apply<E>(
    step: Step,
    retries: &mut RetryTimer,
    outbox: &mpsc::UnboundedSender<Vec<u8>>,
    emit: &E,
) -> Result<(), SessionEnd>
where
    E: Fn(SessionEvent),
{
    // Observed before the events move: a turn's end can schedule a retry,
    // and the change is emitted after the turn's own events.
    let changes = retries.observe(&step.events, Instant::now());
    for event in step.events {
        emit(event);
    }
    for event in changes {
        emit(event);
    }
    for message in &step.send {
        let line = json_line(message)
            .map_err(|e| SessionEnd::Failed(format!("could not encode a message for the agent: {}", e)))?;
        // The queue closes only when the writer failed. The loop returns
        // that failure on its next turn, with the write error in it.
        outbox
            .send(line)
            .map_err(|_| SessionEnd::Failed("could not write to the agent: its input is closed".into()))?;
    }
    Ok(())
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
        let step = finish_prompt(Err("Refused".into()), "hi".into(), &[], Some(reply), None).0.unwrap();
        assert_eq!(step.events, vec![SessionEvent::Error { message: "Refused".into() }]);
    }

    #[test]
    fn a_taken_prompt_is_recorded_with_its_origin() {
        let step = || Ok(Step { events: Vec::new(), send: Vec::new() });
        let origin = PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() };
        let engine = finish_prompt(step(), "go".into(), &[], None, Some(origin.clone())).0.unwrap();
        assert_eq!(engine.events[0], SessionEvent::UserPrompt { text: "go".into(), attachments: vec![], origin: Some(origin) });
        let user = finish_prompt(step(), "hi".into(), &[], None, None).0.unwrap();
        assert_eq!(user.events[0], SessionEvent::UserPrompt { text: "hi".into(), attachments: vec![], origin: None });
    }

    #[test]
    fn a_refusal_goes_to_a_waiting_caller_only() {
        let (reply, mut answer) = oneshot::channel();
        let step = finish_prompt(Err("Refused".into()), "hi".into(), &[], Some(reply), None).0.unwrap();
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

    /// The session loop for a session that starts unpaused.
    async fn run_session<P, R, W, E>(
        protocol: P,
        output: R,
        input: W,
        commands: mpsc::Receiver<SessionCommand>,
        emit: E,
    ) -> SessionEnd
    where
        P: AgentProtocol,
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin,
        E: Fn(SessionEvent),
    {
        super::run_session(protocol, output, input, commands, emit, false).await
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

    /// A retry wait short enough for a test. The real waits are
    /// [`RETRY_DELAYS`].
    const QUICK_RETRY: &[Duration] = &[Duration::from_millis(20)];

    /// A scripted Claude whose first `failing` turns end with a dropped
    /// connection, and whose later turns complete. Returns the text of
    /// every user message it received.
    async fn fake_claude_failing(stream: tokio::io::DuplexStream, failing: usize) -> Vec<String> {
        let (read, mut write) = split(stream);
        let mut lines = JsonLineReader::new(read);
        assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
        write_json(&mut write, &json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "m" }))
            .await
            .unwrap();
        let mut sent = Vec::new();
        while let Some(Line::Json(message)) = lines.next().await.unwrap() {
            if message["type"] != "user" {
                continue;
            }
            sent.push(message.to_string());
            let result = if sent.len() <= failing {
                json!({ "type": "result", "subtype": "error_during_execution", "is_error": true,
                        "terminal_reason": "error",
                        "result": "API Error: Can't reach the API server (ENOTFOUND)" })
            } else {
                json!({ "type": "result", "subtype": "success", "is_error": false, "terminal_reason": "completed" })
            };
            write_json(&mut write, &result).await.unwrap();
        }
        sent
    }

    /// Waits until the events seen so far satisfy `done`. Fails the test
    /// after ten seconds rather than hanging.
    async fn wait_until(gui: &Arc<Mutex<Vec<SessionEvent>>>, done: impl Fn(&[SessionEvent]) -> bool) {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let finished = done(gui.lock().unwrap().as_slice());
                if finished {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the session did not reach the expected state");
    }

    fn failed_turns(events: &[SessionEvent]) -> usize {
        events.iter().filter(|e| matches!(e, SessionEvent::TurnEnded { stop: TurnStop::Failed, .. })).count()
    }

    #[tokio::test]
    async fn a_failed_turn_is_retried_with_the_carry_on_message() {
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(fake_claude_failing(theirs, 1));
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(8);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);

        let driver = tokio::spawn(async move {
            commands.send(SessionCommand::text("hi".into())).await.unwrap();
            wait_until(&gui, |events| {
                events.iter().any(|e| matches!(e, SessionEvent::TurnEnded { stop: TurnStop::Completed, .. }))
            })
            .await;
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session_with_retries(
            ClaudeProtocol::new(),
            read,
            write,
            receiver,
            move |e| seen.lock().unwrap().push(e),
            QUICK_RETRY,
            false,
        )
        .await;
        driver.await.unwrap();
        let sent = cli.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(sent.len(), 2, "one message and one retry: {:?}", sent);
        assert!(sent[1].contains(CARRY_ON), "the retry carries on: {}", sent[1]);
        let events = events.lock().unwrap();
        let failed = events.iter().position(|e| matches!(e, SessionEvent::TurnEnded { stop: TurnStop::Failed, .. }));
        let scheduled = events.iter().position(|e| {
            *e == SessionEvent::RetryScheduled { attempt: 1, max_retries: 1, delay_ms: 20 }
        });
        let completed = events.iter().position(|e| matches!(e, SessionEvent::TurnEnded { stop: TurnStop::Completed, .. }));
        assert!(failed < scheduled && scheduled < completed, "events: {:?}", events);
    }

    #[tokio::test]
    async fn stop_drops_a_waiting_retry() {
        const AN_HOUR: &[Duration] = &[Duration::from_secs(3600)];
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(fake_claude_failing(theirs, 1));
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(8);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);

        let driver = tokio::spawn(async move {
            commands.send(SessionCommand::text("hi".into())).await.unwrap();
            wait_until(&gui, |events| events.iter().any(|e| matches!(e, SessionEvent::RetryScheduled { .. }))).await;
            commands.send(SessionCommand::Cancel).await.unwrap();
            wait_until(&gui, |events| events.iter().any(|e| matches!(e, SessionEvent::RetryCancelled))).await;
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session_with_retries(
            ClaudeProtocol::new(),
            read,
            write,
            receiver,
            move |e| seen.lock().unwrap().push(e),
            AN_HOUR,
            false,
        )
        .await;
        driver.await.unwrap();
        let sent = cli.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(sent.len(), 1, "no retry was sent: {:?}", sent);
    }

    #[tokio::test]
    async fn a_retry_that_fails_too_is_the_last_one() {
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(fake_claude_failing(theirs, usize::MAX));
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(8);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let gui = Arc::clone(&events);

        let driver = tokio::spawn(async move {
            commands.send(SessionCommand::text("hi".into())).await.unwrap();
            wait_until(&gui, |events| failed_turns(events) == 2).await;
            // Give a third retry, if one wrongly came, time to show.
            tokio::time::sleep(Duration::from_millis(100)).await;
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session_with_retries(
            ClaudeProtocol::new(),
            read,
            write,
            receiver,
            move |e| seen.lock().unwrap().push(e),
            QUICK_RETRY,
            false,
        )
        .await;
        driver.await.unwrap();
        let sent = cli.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(sent.len(), 2, "one message and one retry, then the last failure stays: {:?}", sent);
        let events = events.lock().unwrap();
        let scheduled = events.iter().filter(|e| matches!(e, SessionEvent::RetryScheduled { .. })).count();
        assert_eq!(scheduled, 1, "events: {:?}", events);
    }

    fn text_from(text: &str, origin: Option<PromptOrigin>) -> (SessionCommand, oneshot::Receiver<Result<(), String>>) {
        let (reply, answer) = oneshot::channel();
        let command = SessionCommand::Prompt { text: text.into(), attachments: Vec::new(), reply: Some(reply), origin };
        (command, answer)
    }

    /// Runs `drive` against a session whose every turn fails on a dropped
    /// connection. Returns what the CLI was sent and the events.
    async fn failing_session<F, D>(delays: &'static [Duration], paused: bool, drive: F) -> (Vec<String>, Vec<SessionEvent>)
    where
        F: FnOnce(mpsc::Sender<SessionCommand>, Arc<Mutex<Vec<SessionEvent>>>) -> D,
        D: std::future::Future<Output = ()> + Send + 'static,
    {
        let (ours, theirs) = duplex(64 * 1024);
        let cli = tokio::spawn(fake_claude_failing(theirs, usize::MAX));
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(8);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let driver = tokio::spawn(drive(commands, Arc::clone(&events)));
        let emit = move |e| seen.lock().unwrap().push(e);
        let end = run_session_with_retries(ClaudeProtocol::new(), read, write, receiver, emit, delays, paused).await;
        driver.await.unwrap();
        assert_eq!(end, SessionEnd::Stopped);
        let events = events.lock().unwrap().clone();
        (cli.await.unwrap(), events)
    }

    #[tokio::test]
    async fn a_paused_session_is_not_retried_and_takes_one_pause() {
        let (sent, events) = failing_session(QUICK_RETRY, false, |commands, gui| async move {
            // Both are queued before the loop reads either, as two quick
            // presses are.
            let (first, first_answer) = text_from("pause", Some(PromptOrigin::Pause));
            let (second, second_answer) = text_from("pause", Some(PromptOrigin::Pause));
            commands.send(first).await.unwrap();
            commands.send(second).await.unwrap();
            assert_eq!(first_answer.await.unwrap(), Ok(()));
            assert_eq!(second_answer.await.unwrap(), Ok(()));
            wait_until(&gui, |events| failed_turns(events) == 1).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            commands.send(SessionCommand::Stop).await.unwrap();
        })
        .await;
        assert_eq!(sent.len(), 1, "one pause, and no retry: {:?}", sent);
        assert!(!events.iter().any(|e| matches!(e, SessionEvent::RetryScheduled { .. })), "events: {:?}", events);
    }

    #[tokio::test]
    async fn a_queue_message_read_after_its_sender_gave_up_never_reaches_the_agent() {
        let (sent, events) = failing_session(&[], false, |commands, _| async move {
            let (late, unread) = text_from("your turn, too late", Some(PromptOrigin::Queue));
            drop(unread);
            commands.send(late).await.unwrap();
            let (reply, unread) = oneshot::channel();
            drop(unread);
            let (text, context) = ("your turn, too late".to_string(), "before".to_string());
            let origin = Some(PromptOrigin::Queue);
            commands.send(SessionCommand::PromptWithContext { text, context, attachments: Vec::new(), reply: Some(reply), origin }).await.unwrap();
            let (command, answer) = text_from("your turn", Some(PromptOrigin::Queue));
            commands.send(command).await.unwrap();
            assert_eq!(answer.await.unwrap(), Ok(()));
            commands.send(SessionCommand::Stop).await.unwrap();
        })
        .await;
        assert!(sent.iter().all(|m| !m.contains("too late")), "{:?}", sent);
        let prompts = events.iter().filter(|e| matches!(e, SessionEvent::UserPrompt { .. })).count();
        assert_eq!(prompts, 1, "only the one still waited for: {:?}", events);
    }

    #[tokio::test]
    async fn a_session_that_resumes_paused_refuses_its_orchestrator_and_takes_the_user() {
        let (sent, events) = failing_session(QUICK_RETRY, true, |commands, _| async move {
            let origins =
                [PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() }, PromptOrigin::Engine { message: None }, PromptOrigin::MergeQueue, PromptOrigin::Queue];
            for origin in origins {
                let (command, answer) = text_from("go on", Some(origin));
                commands.send(command).await.unwrap();
                assert_eq!(answer.await.unwrap(), Err(PAUSED_TEXT.to_string()));
            }
            let (command, answer) = text_from("hello", None);
            commands.send(command).await.unwrap();
            assert_eq!(answer.await.unwrap(), Ok(()));
            // The user's message ended the pause.
            let (command, answer) = text_from("next", Some(PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() }));
            commands.send(command).await.unwrap();
            assert_eq!(answer.await.unwrap(), Ok(()));
            commands.send(SessionCommand::Stop).await.unwrap();
        })
        .await;
        assert!(sent.iter().all(|m| !m.contains("go on")), "{:?}", sent);
        let prompts = events.iter().filter(|e| matches!(e, SessionEvent::UserPrompt { .. })).count();
        assert_eq!(prompts, 2, "a refused message is not recorded: {:?}", events);
    }

    /// Answers a question Codex asked in a message, as `origin`, in a
    /// session that starts `paused`. Returns the reply and the origin of
    /// each recorded message.
    async fn answer_codex_message(paused: bool, origin: Option<PromptOrigin>) -> (Result<(), String>, Vec<Option<PromptOrigin>>) {
        use crate::agent_sessions::codex::tests::{asking_message, mid_turn};
        let (ours, theirs) = duplex(64 * 1024);
        let (read, write) = split(ours);
        let (_cli_read, mut cli) = split(theirs);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let (seen, gui) = (Arc::clone(&events), Arc::clone(&events));
        let driver = tokio::spawn(async move {
            write_json(&mut cli, &asking_message()).await.unwrap();
            wait_until(&gui, |events| events.iter().any(|e| matches!(e, SessionEvent::QuestionAsked { .. }))).await;
            let (reply, answer) = oneshot::channel();
            let answers = Some([("0".to_string(), vec!["Blue".to_string()])].into_iter().collect());
            let command = SessionCommand::AnswerQuestion { request_id: "call_1".into(), answers, reply: Some(reply), origin };
            commands.send(command).await.unwrap();
            let answer = answer.await.unwrap();
            commands.send(SessionCommand::Stop).await.unwrap();
            answer
        });
        super::run_session(mid_turn(), read, write, receiver, move |e| seen.lock().unwrap().push(e), paused).await;
        let answer = driver.await.unwrap();
        let events = events.lock().unwrap();
        let origins = events.iter().filter_map(|e| match e {
            SessionEvent::UserPrompt { origin, .. } => Some(origin.clone()),
            _ => None,
        });
        (answer, origins.collect())
    }

    #[tokio::test]
    async fn a_paused_session_refuses_an_orchestrators_answer_and_takes_the_users() {
        let orchestrator = Some(PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() });
        assert_eq!(answer_codex_message(true, orchestrator.clone()).await, (Err(PAUSED_TEXT.to_string()), vec![]));
        assert_eq!(answer_codex_message(true, None).await, (Ok(()), vec![None]));
        assert_eq!(answer_codex_message(false, orchestrator.clone()).await, (Ok(()), vec![orchestrator]), "recorded as the orchestrator's");
    }

    #[tokio::test]
    async fn a_pause_during_a_retry_wait_drops_the_retry() {
        const AN_HOUR: &[Duration] = &[Duration::from_secs(3600)];
        let (sent, events) = failing_session(AN_HOUR, false, |commands, gui| async move {
            commands.send(SessionCommand::text("hi".into())).await.unwrap();
            wait_until(&gui, |events| events.iter().any(|e| matches!(e, SessionEvent::RetryScheduled { .. }))).await;
            let (command, answer) = text_from("pause", Some(PromptOrigin::Pause));
            commands.send(command).await.unwrap();
            assert_eq!(answer.await.unwrap(), Ok(()));
            wait_until(&gui, |events| failed_turns(events) == 2).await;
            commands.send(SessionCommand::Stop).await.unwrap();
        })
        .await;
        assert_eq!(sent.len(), 2, "the message and the pause: {:?}", sent);
        assert!(events.contains(&SessionEvent::RetryCancelled));
        let scheduled = events.iter().filter(|e| matches!(e, SessionEvent::RetryScheduled { .. })).count();
        assert_eq!(scheduled, 1, "the failed pause turn is not retried: {:?}", events);
    }

    /// A Claude prompt for "look" carrying a `len`-byte base64 image.
    fn image_prompt(len: usize) -> SessionCommand {
        let image = Attachment {
            name: "shot.png".into(),
            path: "/a/shot.png".into(),
            image: Some(attachments::Image { media_type: "image/png", data: "A".repeat(len) }),
        };
        SessionCommand::Prompt { text: "look".into(), attachments: vec![image], reply: None, origin: None }
    }

    /// Guards a test against a session loop that blocks for good.
    const HANG: std::time::Duration = std::time::Duration::from_secs(5);

    #[tokio::test]
    async fn a_large_message_waits_for_a_cli_that_pauses_reading_at_startup() {
        // A 4 KB pipe, so the image blocks the write until the CLI reads.
        let (ours, theirs) = duplex(4 * 1024);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let watched = Arc::clone(&events);
        // Like Claude Code at startup: report init, read nothing until the
        // session has shown it, then take the whole input.
        let cli = tokio::spawn(async move {
            let (read, mut write) = split(theirs);
            write_json(&mut write, &json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "m" }))
                .await
                .unwrap();
            while !watched.lock().unwrap().iter().any(|e| matches!(e, SessionEvent::Started { .. })) {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            let mut lines = JsonLineReader::new(read);
            assert_eq!(next_json(&mut lines).await["request"]["subtype"], "initialize");
            let prompt = next_user_request(&mut lines).await;
            (prompt, write)
        });
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        commands.send(image_prompt(512 * 1024)).await.unwrap();
        let session = tokio::spawn(run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        }));

        let (prompt, _write) = tokio::time::timeout(HANG, cli).await.expect("the loop stopped reading").unwrap();
        let image = &prompt["message"]["content"][1]["source"]["data"];
        assert_eq!(image.as_str().map(str::len), Some(512 * 1024));
        commands.send(SessionCommand::Stop).await.unwrap();
        assert_eq!(session.await.unwrap(), SessionEnd::Stopped);
    }

    #[tokio::test]
    async fn stop_ends_the_session_while_the_cli_is_not_reading() {
        let (ours, _theirs) = duplex(4 * 1024);
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        commands.send(image_prompt(512 * 1024)).await.unwrap();
        commands.send(SessionCommand::Stop).await.unwrap();
        let end = tokio::time::timeout(HANG, run_session(ClaudeProtocol::new(), read, write, receiver, |_| {}))
            .await
            .expect("Stop waited for the write");
        assert_eq!(end, SessionEnd::Stopped);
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
                    origin: Some(PromptOrigin::Pause),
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
        assert_eq!(events.lock().unwrap()[0], SessionEvent::UserPrompt { text: "Carry on".into(), attachments: vec![], origin: Some(PromptOrigin::Pause) });
    }

    /// Send one prompt with a reply over a session no CLI answers, then
    /// stop. Returns the reply and the events.
    async fn prompt_with_reply(
        protocol: ClaudeProtocol,
        text: &str,
        attachments: Vec<Attachment>,
    ) -> (Result<(), String>, Vec<SessionEvent>) {
        let (ours, theirs) = duplex(64 * 1024);
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let (reply, answer) = oneshot::channel();
        commands
            .send(SessionCommand::Prompt { text: text.into(), attachments, reply: Some(reply), origin: None })
            .await
            .unwrap();
        commands.send(SessionCommand::Stop).await.unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        run_session(protocol, read, write, receiver, move |e| seen.lock().unwrap().push(e)).await;
        drop(theirs);
        let events = events.lock().unwrap().clone();
        (answer.await.unwrap(), events)
    }

    #[tokio::test]
    async fn a_press_is_saved_right_after_its_own_message_and_only_when_that_is_taken() {
        let press = || {
            let link = serde_json::from_value(serde_json::json!({ "tracker": "linear", "account": "a", "taskId": "t1", "key": "SHOP-1" })).unwrap();
            use super::super::task_move_log::MoveStep;
            Box::new(TaskMove::new("p".into(), crate::core::tasks::MoveTrigger::Merge, link, MoveStep::Pressed))
        };
        let is_press = |event: &SessionEvent| matches!(event, SessionEvent::TaskStatusUpdated(entry) if entry.id == "p");
        for (protocol, taken) in [(ClaudeProtocol::new(), true), (ClaudeProtocol::leaving_allow_all(), false)] {
            let (ours, _theirs) = duplex(64 * 1024);
            let (read, write) = split(ours);
            let (commands, receiver) = mpsc::channel(4);
            // The caller stopped waiting, as after `PromptStatus::Pending`.
            let (message, answer) = text_from("Merge", None);
            drop(answer);
            commands.send(SessionCommand::MergePress { message: Box::new(message), press: press() }).await.unwrap();
            let (typed, _answer) = text_from("Something else", None);
            commands.send(typed).await.unwrap();
            commands.send(SessionCommand::Stop).await.unwrap();
            let events = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::clone(&events);
            run_session(protocol, read, write, receiver, move |e| seen.lock().unwrap().push(e)).await;
            let events = events.lock().unwrap();
            let at = events.iter().position(is_press);
            assert_eq!(at.is_some(), taken, "{events:?}");
            if let Some(at) = at {
                let prompts = |events: &[SessionEvent]| events.iter().filter(|e| matches!(e, SessionEvent::UserPrompt { .. })).count();
                assert_eq!((prompts(&events[..at]), prompts(&events[at..])), (1, 1), "{events:?}");
            }
        }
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
        let (result, events) = prompt_with_reply(ClaudeProtocol::leaving_allow_all(), "hi", vec![copy.clone()]).await;
        assert_eq!(result, Err("Wait until Claude Code has left Allow all".into()));
        assert!(events.is_empty(), "the reply carries the error, not an event: {:?}", events);
        assert!(!copy.path.exists());
    }

    #[tokio::test]
    async fn a_taken_prompt_answers_the_reply_and_records_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let copy = copy_in(dir.path());
        let (result, events) = prompt_with_reply(ClaudeProtocol::new(), "hi", vec![copy.clone()]).await;
        assert_eq!(result, Ok(()));
        assert!(copy.path.exists());
        assert_eq!(
            events[0],
            SessionEvent::UserPrompt {
                text: "hi".into(),
                attachments: vec![AttachedFile { name: "a.txt".into(), path: copy.path.display().to_string() }],
                origin: None,
            }
        );
    }

    #[tokio::test]
    async fn a_taken_prompt_replies_only_after_its_turn_started() {
        let (ours, theirs) = duplex(64 * 1024);
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let (reply, answer) = oneshot::channel();
        commands
            .send(SessionCommand::Prompt { text: "hi".into(), attachments: Vec::new(), reply: Some(reply), origin: None })
            .await
            .unwrap();
        commands.send(SessionCommand::Stop).await.unwrap();
        // What the emitter had seen when the reply went out, read the way
        // a caller reads the session's activity once it hears back.
        let answer = Arc::new(Mutex::new(Some(answer)));
        let seen_at_reply = Arc::new(Mutex::new(None::<Vec<SessionEvent>>));
        let events = Arc::new(Mutex::new(Vec::new()));
        let (log, waiting, at_reply) = (Arc::clone(&events), Arc::clone(&answer), Arc::clone(&seen_at_reply));
        run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            log.lock().unwrap().push(e);
            let mut slot = waiting.lock().unwrap();
            if let Some(rx) = slot.as_mut() {
                if rx.try_recv().is_ok() {
                    *at_reply.lock().unwrap() = Some(log.lock().unwrap().clone());
                    *slot = None;
                }
            }
        })
        .await;
        drop(theirs);
        // The reply is never sent before an event is emitted, so it is
        // still waiting after the last one.
        assert!(seen_at_reply.lock().unwrap().is_none(), "the reply went out before the turn's events");
        let rx = answer.lock().unwrap().take().expect("the reply was not read early");
        assert_eq!(rx.await.unwrap(), Ok(()));
        let events = events.lock().unwrap().clone();
        assert!(matches!(events[0], SessionEvent::UserPrompt { .. }));
        assert!(events.contains(&SessionEvent::TurnStarted), "{:?}", events);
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
    async fn a_rename_becomes_an_event_and_sends_nothing_to_the_cli() {
        let (ours, theirs) = duplex(64 * 1024);
        // A scripted Claude that reads its startup requests until its input
        // closes. It returns every request other than those.
        let cli = tokio::spawn(async move {
            let (read, _write) = split(theirs);
            let mut lines = JsonLineReader::new(read);
            let mut others = Vec::new();
            while let Some(line) = lines.next().await.unwrap() {
                let Line::Json(message) = line else { continue };
                let subtype = message["request"]["subtype"].as_str().unwrap_or_default().to_string();
                if !matches!(subtype.as_str(), "initialize" | "get_usage" | "get_context_usage") {
                    others.push(message);
                }
            }
            others
        });
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let driver = tokio::spawn(async move {
            let (reply, taken) = oneshot::channel();
            commands.send(SessionCommand::Rename { title: "Fix the build".into(), reply }).await.unwrap();
            taken.await.unwrap();
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        })
        .await;
        driver.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(cli.await.unwrap(), Vec::<Value>::new());
        assert_eq!(*events.lock().unwrap(), vec![SessionEvent::Renamed { title: "Fix the build".into() }]);
    }

    #[tokio::test]
    async fn a_work_state_and_a_complete_mark_become_events_and_send_nothing_to_the_cli() {
        let (ours, theirs) = duplex(64 * 1024);
        // A scripted Claude that reads its startup requests until its input
        // closes. It returns every request other than those.
        let cli = tokio::spawn(async move {
            let (read, _write) = split(theirs);
            let mut lines = JsonLineReader::new(read);
            let mut others = Vec::new();
            while let Some(line) = lines.next().await.unwrap() {
                let Line::Json(message) = line else { continue };
                let subtype = message["request"]["subtype"].as_str().unwrap_or_default().to_string();
                if !matches!(subtype.as_str(), "initialize" | "get_usage" | "get_context_usage") {
                    others.push(message);
                }
            }
            others
        });
        let (read, write) = split(ours);
        let (commands, receiver) = mpsc::channel(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let driver = tokio::spawn(async move {
            let (reply, taken) = oneshot::channel();
            commands.send(SessionCommand::WorkState { state: NextStepState::Finished, reply }).await.unwrap();
            taken.await.unwrap();
            let (reply, taken) = oneshot::channel();
            commands.send(SessionCommand::Complete { complete: Some(false), reply }).await.unwrap();
            taken.await.unwrap();
            commands.send(SessionCommand::Stop).await.unwrap();
        });

        let end = run_session(ClaudeProtocol::new(), read, write, receiver, move |e| {
            seen.lock().unwrap().push(e)
        })
        .await;
        driver.await.unwrap();

        assert_eq!(end, SessionEnd::Stopped);
        assert_eq!(cli.await.unwrap(), Vec::<Value>::new());
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                SessionEvent::WorkStateChanged { state: NextStepState::Finished },
                SessionEvent::CompleteMarked { complete: Some(false) },
            ]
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

    #[test]
    fn a_taken_compaction_answers_the_caller_and_adds_no_message() {
        let (reply, mut answer) = oneshot::channel();
        let step = finish_compact(Ok(Step::event(SessionEvent::TurnStarted)), Some(reply)).unwrap();
        assert_eq!(step.events, vec![SessionEvent::TurnStarted]);
        assert_eq!(answer.try_recv().unwrap(), Ok(()));
    }

    #[test]
    fn a_refused_compaction_goes_to_the_caller() {
        let (reply, mut answer) = oneshot::channel();
        let step = finish_compact(Err("Busy".into()), Some(reply)).unwrap();
        assert!(step.events.is_empty());
        assert_eq!(answer.try_recv().unwrap(), Err("Busy".to_string()));
    }
}
