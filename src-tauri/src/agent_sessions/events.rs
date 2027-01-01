//! The one event vocabulary every agent protocol maps onto.
//!
//! The frontend sees only these. Each protocol module turns its CLI's own
//! messages into them, so the GUI does not know which agent it is showing.

use serde::{Deserialize, Serialize};

use super::mode::PermissionMode;
use crate::sync::{BranchRemoval, WorktreeRemoval};
use super::next_step::NextStepState;
use super::usage::{ContextUsage, UsageLimit};
use super::AgentKind;

/// An open background task that is not a subagent, such as a shell command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundTask {
    /// The agent's own id for the task.
    pub id: String,
    /// What the agent says the task is. Empty when it does not say.
    pub description: String,
}

/// A file attached to a message, as the transcript keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachedFile {
    /// The original file name, shown to the user.
    pub name: String,
    /// The path of the copy the agent read, for a handover to another
    /// agent.
    pub path: String,
}

/// Who sent a message the transcript shows as a prompt, when it was not
/// the user. A prompt with no origin is the user's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PromptOrigin {
    /// Automatic's orchestrator engine wrote it to an orchestrator run: the
    /// run's instructions, or the events it wakes the run with. `message`
    /// says what it holds, written by the engine itself, so the chat never
    /// reads the text, which can hold worker data. A restarted turn keeps
    /// the record of the message it restarts, since it delivers the same
    /// events. `None` only for a message saved without a record.
    Engine {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<EngineMessage>,
    },
    /// An orchestrator wrote it to a worker: its brief, or a message.
    /// `id` says which one, since two can share a name. It is `None` in
    /// transcripts saved before it existed, and for an answer that goes in
    /// as a message.
    #[serde(rename_all = "camelCase")]
    Orchestrator {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        name: String,
    },
    /// Automatic wrote it to a session the user resumed after a hold, to
    /// tell the agent what the hold cut off, or restarted after a pause.
    Automatic,
    /// The user pressed Pause: Automatic's message that asks the agent to
    /// finish its step and wait. See [`super::pause`].
    Pause,
    /// The project's session merge queue ([`super::session_merge_queue`])
    /// wrote it, to send a conflict back. A paused session refuses it.
    MergeQueue,
    /// Automatic wrote it about a queue the session waited in
    /// ([`super::queues`]): its turn came, or will not come. A paused
    /// session refuses it.
    Queue,
    /// Another session's agent wrote it as the brief for this session, and
    /// the user approved it. `title` is that session's title then.
    #[serde(rename_all = "camelCase")]
    Session { session_id: String, title: Option<String> },
    /// The user switched the work type: Automatic's message with the new
    /// instructions. The record takes `chosen` when the agent takes the
    /// message, so the two cannot differ. `None`: the type adds nothing.
    WorkType { chosen: Option<super::work_types::ChosenWorkType> },
}

/// A new session an agent asked the user to start. It holds every value the
/// session would start with, worked out when the agent asked, so the card
/// shows what will run and a later change of settings changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRequest {
    /// Also the id the new session gets, so one request can never start
    /// two sessions, even across a crash.
    pub request_id: String,
    /// The project's key.
    pub project: String,
    pub project_name: String,
    /// The project folder when the agent asked. The start is refused when
    /// the project has moved since.
    pub folder: String,
    pub agent: AgentKind,
    /// The plan's id and label. `None`: the Default plan.
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub plan_label: Option<String>,
    /// `None`: the CLI's own default.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// The agent named the model or effort, and Automatic could not read
    /// the CLI's list to check that it exists.
    #[serde(default)]
    pub model_unchecked: bool,
    pub permission_mode: PermissionMode,
    /// Start in a new worktree rather than in the project folder.
    pub worktree: bool,
    /// The repository inside the project folder the worktree is made from,
    /// when the folder is not a repository itself.
    #[serde(default)]
    pub repository: Option<String>,
    pub title: String,
    /// The new session's first message.
    pub prompt: String,
    /// Why, in the asking agent's words. Shown as theirs.
    pub reason: String,
}

/// A move to another project that a session's agent proposed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveRequest {
    pub request_id: String,
    /// The project's key.
    pub project: String,
    pub project_name: String,
    /// The project folder when the agent asked. The move is refused when the
    /// project has moved since.
    pub folder: String,
    /// Why, in the agent's words. Shown as theirs.
    pub reason: String,
}

/// A change of work type that a session's agent asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkTypeRequest {
    pub request_id: String,
    /// The type's id, its name and what it is for, as they were when the
    /// agent asked. The change is refused when they differ since.
    pub work_type: String,
    pub name: String,
    pub summary: String,
    /// The name of the type the session had.
    pub current: String,
    /// Why, in the agent's words. Shown as theirs.
    pub reason: String,
}

/// A saved dev server that a session's agent asked to start. The start is
/// refused when it would no longer run what the card showed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStartRequest {
    pub request_id: String,
    /// The saved server's id, and its name and command when asked.
    pub server_id: String,
    pub name: String,
    pub command: String,
    /// The code it runs, and the folder the command runs in.
    pub checkout: super::server_tools::ServerCheckout,
    pub folder: String,
    /// Why, in the agent's words. Shown as theirs.
    pub reason: String,
}

/// How the user answered a [`SessionRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionRequestOutcome {
    /// The user approved it, and this session started.
    #[serde(rename_all = "camelCase")]
    Started { session_id: String },
    Declined,
    /// The user approved it, and then ended it, or it failed. Its session
    /// was kept because it may hold work. `note` says why, for the user.
    #[serde(rename_all = "camelCase")]
    Kept { session_id: String, note: String },
}

/// What a message from the orchestrator engine to a run holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineMessage {
    pub kind: EngineMessageKind,
    /// The new events it delivers, in order.
    #[serde(default)]
    pub events: Vec<EngineEventNote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineMessageKind {
    /// A run's first message: playbook, ledger and events.
    Instructions,
    /// The events that woke a live run.
    Events,
}

/// What kind of event an orchestrator hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineEventKind {
    Question,
    Approval,
    TurnEnded,
    Ended,
    UserMessage,
    /// The orchestrator's schedule came round.
    Schedule,
    /// The user pressed Run to start a run now.
    RunNow,
    /// A worker's committed work is ready for review.
    EnteredReview,
    /// A worker's work is approved and checked, ready to merge.
    EnteredMergeQueue,
    /// The user picked one of the options of a waiting item.
    Answer,
    /// Another orchestrator sent a message with `orch_message`.
    OrchestratorMessage,
    /// An ordinary session sent a message with `message_orchestrator`.
    SessionMessage,
    /// A worker the orchestrator started sat idle with no finished work
    /// past its stall limit.
    Stalled,
}

/// One event in an engine message, as the engine recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineEventNote {
    pub kind: EngineEventKind,
    /// The worker it is about, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// A short label for that worker's place, such as its project's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What the user typed in Automatic, for a user message only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_text: Option<String>,
    /// For an answer: the waiting item's key, and the option the user
    /// picked, which Automatic checked was one of the item's options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option: Option<String>,
    /// For a message from another orchestrator: the sender's id and name,
    /// and the message as it wrote it. The chat shows it as a "From
    /// <orchestrator>" card. For a message from a session: the session's id
    /// and title, with no name when it has no title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_text: Option<String>,
}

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
    /// The user sent a message, which the agent took, with the files
    /// attached to it. Transcripts saved before attachments existed have
    /// none. `origin` names who sent it when it was not the user; it is
    /// left out for the user's own messages and in older transcripts.
    UserPrompt {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachedFile>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<PromptOrigin>,
    },
    /// The agent is working on a turn.
    TurnStarted,
    /// A piece of the agent's reply text.
    #[serde(rename_all = "camelCase")]
    MessageChunk {
        text: String,
        /// The subagent whose transcript this belongs to: Claude's task
        /// id, or the subagent's Codex thread id. `None` for the main
        /// conversation, and in transcripts saved before subagents had
        /// transcripts of their own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_id: Option<String>,
    },
    /// A piece of the agent's visible reasoning.
    #[serde(rename_all = "camelCase")]
    ThoughtChunk {
        text: String,
        /// The subagent whose transcript this belongs to: Claude's task
        /// id, or the subagent's Codex thread id. `None` for the main
        /// conversation, and in transcripts saved before subagents had
        /// transcripts of their own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_id: Option<String>,
    },
    /// The agent called a tool.
    #[serde(rename_all = "camelCase")]
    ToolCall {
        tool_call_id: String,
        name: String,
        /// A short human-readable summary, such as the file path.
        title: String,
        /// The subagent whose transcript this belongs to: Claude's task
        /// id, or the subagent's Codex thread id. `None` for the main
        /// conversation, and in transcripts saved before subagents had
        /// transcripts of their own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_id: Option<String>,
    },
    /// A tool call finished.
    #[serde(rename_all = "camelCase")]
    ToolCallUpdate {
        tool_call_id: String,
        status: ToolStatus,
        output: String,
        /// The subagent whose transcript this belongs to: Claude's task
        /// id, or the subagent's Codex thread id. `None` for the main
        /// conversation, and in transcripts saved before subagents had
        /// transcripts of their own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_id: Option<String>,
    },
    /// What the main agent told a subagent: its brief, or a later message.
    /// Shown at the top of the subagent's own transcript.
    ///
    /// A variant of its own, not a tagged [`SessionEvent::UserPrompt`]:
    /// the user's prompt sets the session title, takes a session off hold,
    /// is what a restart sends again and starts each handover block. A
    /// subagent's brief must do none of those, and every match that does
    /// not know this variant passes over it.
    #[serde(rename_all = "camelCase")]
    SubagentPrompt { subagent_id: String, text: String },
    /// The agent started a subagent, or a subagent it started changed.
    /// The GUI keeps one entry per `subagent_id` and shows the latest
    /// state. A `None` field did not change.
    #[serde(rename_all = "camelCase")]
    SubagentUpdated {
        /// Claude's task id, or the subagent's Codex thread id.
        subagent_id: String,
        /// The tool call that started the subagent. The GUI shows the
        /// subagent in that call's place. Codex starts subagents without a
        /// tool call of its own.
        tool_call_id: Option<String>,
        /// What the subagent was asked to do, in a few words.
        title: Option<String>,
        /// The kind of subagent, such as Claude's `general-purpose`.
        agent_type: Option<String>,
        /// What the subagent is doing now, such as a command it runs.
        activity: Option<String>,
        /// The subagent's final reply.
        report: Option<String>,
        /// The tokens and tool calls the subagent has used so far. A
        /// newer value replaces the older one. `None` did not change.
        usage: Option<SubagentUsage>,
        /// The model the subagent ran on. Background subagents may never
        /// report one. `None` did not change.
        model: Option<String>,
        status: SubagentStatus,
        /// When this was reported, in milliseconds since the Unix epoch.
        /// Kept in the transcript so a saved session shows how long each
        /// subagent ran.
        at_ms: u64,
    },
    /// The number of background tasks that are not subagents, such as
    /// shell commands, changed. They can run on after a turn has ended,
    /// and the agent starts a turn by itself when one ends. Only true
    /// while the session runs: the tasks end with the CLI.
    BackgroundTasksChanged {
        count: usize,
        /// The open tasks, one per `count`. Empty in transcripts saved
        /// before Automatic kept them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tasks: Vec<BackgroundTask>,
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
        /// The subagent that asked: Claude's task id, or the subagent's
        /// Codex thread id. `None` when the main agent asked, and in
        /// transcripts saved before requests named their subagent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_id: Option<String>,
    },
    /// The agent asked the user one or more questions and waits for the
    /// answers. Answered with `agent_session_answer_question`, closed with
    /// [`SessionEvent::PermissionResolved`].
    #[serde(rename_all = "camelCase")]
    QuestionAsked {
        request_id: String,
        questions: Vec<Question>,
        /// The answer goes back as the user's next message, not as a reply
        /// to a request. Codex asks this way in its messages. The question
        /// stays open after the turn ends.
        answer_as_message: bool,
        /// The subagent that asked: Claude's task id, or the subagent's
        /// Codex thread id. `None` when the main agent asked, and in
        /// transcripts saved before requests named their subagent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subagent_id: Option<String>,
    },
    /// The user answered or skipped a question. Sent before the
    /// [`SessionEvent::PermissionResolved`] that closes it, so the
    /// transcript keeps what was asked and what the user chose after the
    /// question card goes away. Build it with [`question_answered`].
    #[serde(rename_all = "camelCase")]
    QuestionAnswered {
        request_id: String,
        /// One per question, in the order asked.
        questions: Vec<AnsweredQuestion>,
        /// The user skipped the questions. Every `answers` is empty then.
        skipped: bool,
    },
    /// A permission request or question was answered or withdrawn.
    #[serde(rename_all = "camelCase")]
    PermissionResolved { request_id: String },
    /// Automatic allowed an action itself, without asking the user,
    /// because the session runs in Allow all, or the tool is one of
    /// Automatic's own, and the agent still asked.
    /// Cursor asks in every mode, so Automatic answers for it. Kept in the
    /// transcript so the user can see what ran without a question.
    /// `detail` is the action, as for [`SessionEvent::PermissionRequested`].
    #[serde(rename_all = "camelCase")]
    PermissionAutoAllowed { title: String, detail: String },
    /// The session's permission mode changed. Sent once the CLI has taken
    /// the change, or when the CLI reports a mode change of its own.
    #[serde(rename_all = "camelCase")]
    ModeChanged {
        mode: PermissionMode,
        /// The change applies from the next message, not the turn that is
        /// running. Codex reads its mode only when a turn starts.
        next_turn: bool,
    },
    /// The session's model or effort changed. Sent once the CLI has taken
    /// the change. Both fields hold the whole choice after the change.
    /// `None` is the value the session started with.
    #[serde(rename_all = "camelCase")]
    ChoiceChanged {
        model: Option<String>,
        effort: Option<String>,
        /// The change applies from the next message, not the turn that is
        /// running. Codex reads its model and effort only when a turn starts.
        next_turn: bool,
    },
    /// The session moved to another agent CLI. The new one has none of the
    /// conversation; the user's next message carries it over as text.
    /// `model` and `effort` are the new agent's choice; `None` is its default.
    /// `plan` is the new agent's plan; `None` is its Default plan, as in
    /// events saved before plans existed.
    AgentChanged {
        agent: AgentKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plan: Option<String>,
        model: Option<String>,
        effort: Option<String>,
    },
    /// The user moved the session to another project. It now runs in
    /// `folder`, that project's folder, with a new CLI session; the user's
    /// next message carries the conversation over as text. `project_name`
    /// is the project's name when it moved, for the chat to show. `running`
    /// says the session was started again there. A stopped session stays
    /// stopped. Transcripts from before the field have it false.
    #[serde(rename_all = "camelCase")]
    ProjectMoved {
        project: String,
        project_name: String,
        folder: String,
        #[serde(default)]
        running: bool,
    },
    /// The user renamed the session. Automatic makes this event itself; the
    /// CLI never sees it. It goes through the session so the record the
    /// running session holds takes the new title.
    Renamed { title: String },
    /// A model named the session from its first message and the start of the
    /// agent's reply. The record takes `title` only while it still holds
    /// `replaces`, the title it got from that first message, and the user has
    /// not renamed it since. Automatic
    /// makes this event itself; the CLI never sees it, and the chat shows
    /// nothing for it.
    AutoNamed { title: String, replaces: String },
    /// The CLI reported plan limits or context use. A `None` field did not
    /// change. Only true while the session runs: a saved one is history.
    #[serde(rename_all = "camelCase")]
    UsageUpdated {
        plan: Option<String>,
        limits: Option<Vec<UsageLimit>>,
        context: Option<ContextUsage>,
    },
    /// The agent started or stopped compacting the conversation. An active
    /// one is also over at [`SessionEvent::Compacted`] and at the end of
    /// the turn, so no inactive event has to come before those.
    CompactingChanged { active: bool },
    /// The agent compacted the conversation: it replaced the messages so
    /// far with a summary. The token counts are the context size before
    /// and after, when the agent reports them. Codex does not.
    #[serde(rename_all = "camelCase")]
    Compacted {
        trigger: CompactTrigger,
        tokens_before: Option<u64>,
        tokens_after: Option<u64>,
    },
    /// The turn is over.
    #[serde(rename_all = "camelCase")]
    TurnEnded { stop: TurnStop, message: Option<String> },
    /// A failed turn is retried. Automatic waits `delay_ms`, then sends the
    /// agent a message to carry on. This is retry `attempt` of `max_retries`.
    #[serde(rename_all = "camelCase")]
    RetryScheduled { attempt: usize, max_retries: usize, delay_ms: u64 },
    /// A waiting retry was dropped: the user sent a message, compacted or
    /// stopped the session, or the agent started a turn of its own.
    RetryCancelled,
    /// The CLI is not signed in. `hint` says how to sign in.
    AuthRequired { hint: String },
    /// Something went wrong that the user should see. The session may go on.
    Error { message: String },
    /// Something about how Automatic started the CLI that the user should
    /// know. The start did not fail, so nothing takes this for a reason one
    /// did. Automatic makes this event itself; the CLI never sees it.
    LaunchNotice { message: String },
    /// The CLI process ended. The session cannot be used any more.
    /// `requested` is true when Automatic asked it to stop: the user ended,
    /// archived, deleted or switched the session, or it could not resume.
    /// A CLI that ended by itself stays resumable at the next app start.
    /// Transcripts saved before the field existed load it as false.
    Exited {
        code: Option<i32>,
        #[serde(default)]
        requested: bool,
    },
    /// Automatic quit or crashed while the session ran, and resumed it on
    /// its next start. A turn, permission request or question that was
    /// open then is gone. `interrupted_turn` is true when a turn was
    /// running: the user can restart it. Transcripts saved before the
    /// field existed load it as false.
    #[serde(rename_all = "camelCase")]
    ResumedAfterRestart {
        #[serde(default)]
        interrupted_turn: bool,
    },
    /// The user resumed a session that had ended. The CLI may not report
    /// its start until the first message, so this marks the new run.
    Resumed,
    /// The session's git work state, as the Next Step check last found it.
    /// Automatic makes this event itself, so the CLI never sees it. The
    /// running session holds the record, so the change goes through it.
    WorkStateChanged { state: NextStepState },
    /// The user marked the session complete (`Some(true)`) or not complete
    /// (`Some(false)`), or cleared the mark (`None`), so it follows the
    /// detected state again. Automatic makes this event itself.
    CompleteMarked { complete: Option<bool> },
    /// The user linked the session to a tracker task, or removed the link
    /// (`None`). Automatic makes this event itself, as
    /// [`SessionEvent::CompleteMarked`]. It holds no text of the task.
    TaskLinkChanged { link: Option<crate::core::tasks::TaskLink> },
    /// One step of a change of the status of the session's task in its
    /// tracker. Automatic makes this event itself. It holds ids and status
    /// names, and no other text of the task. See [`super::task_move_log`].
    TaskStatusUpdated(Box<super::task_move_log::TaskMove>),
    /// What the session waits for between turns changed: it messaged an
    /// orchestrator, or its agent called `set_waiting`. Automatic makes
    /// this event itself. The end of a wait has no event of its own: the
    /// reply and the next turn end it (see [`super::waiting`]).
    WaitChanged { wait: super::waiting::SessionWait },
    /// The session's worktree had been removed, and Automatic made it again
    /// at the same path so the session could resume. `branch` is the one
    /// checked out in it, which can be another than the session's own.
    /// `branch_recreated`:
    /// the branch was gone too, so it was made again from the main
    /// checkout's `HEAD`, and the work on the old branch is not in the
    /// worktree. `warnings` are setup steps that did not work.
    #[serde(rename_all = "camelCase")]
    WorktreeRestored {
        branch: String,
        branch_recreated: bool,
        #[serde(default)]
        warnings: Vec<String>,
    },
    /// The session was archived (`archived` true) or unarchived. `by` is
    /// what did it, so the transcript shows why a session closed. Automatic
    /// makes this event itself; the CLI never sees it.
    ArchiveChanged { archived: bool, by: ArchiveSource },
    /// An orchestrator acted in this session: it sent the message that
    /// follows, or answered a question. Automatic records it so the user
    /// can see who did what; the CLI never sees it.
    #[serde(rename_all = "camelCase")]
    OrchestratorActed {
        /// The orchestrator's name, as it was then.
        orchestrator: String,
        action: OrchestratorAction,
        /// The question answered, for [`OrchestratorAction::Answered`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
    },
    /// The agent asked the user to start a new session. Nothing starts
    /// until the user presses Start session. It stays open past the turn's
    /// end, the CLI's exit and a restart of Automatic, until a
    /// [`SessionEvent::SessionRequestClosed`].
    SessionRequested { request: SessionRequest },
    /// The user approved a session request, and the session could not
    /// start. The request stays open, so the user can try again.
    #[serde(rename_all = "camelCase")]
    SessionRequestFailed { request_id: String, error: String },
    /// The user approved a session request and its session runs, but the
    /// agent CLI had not opened a session of its own when Automatic stopped
    /// waiting. Not a start and not a failure: the request stays open until
    /// the CLI answers or fails.
    #[serde(rename_all = "camelCase")]
    SessionRequestStarting { request_id: String },
    /// The user answered a session request.
    #[serde(rename_all = "camelCase")]
    SessionRequestClosed { request_id: String, title: String, outcome: SessionRequestOutcome },
    /// The agent proposed to move this session to another project. Nothing
    /// moves until the user presses Move session. It stays open past the
    /// turn's end and a restart, until a [`SessionEvent::MoveDeclined`] or
    /// any [`SessionEvent::ProjectMoved`].
    MoveRequested { request: MoveRequest },
    /// The user declined a proposed move.
    #[serde(rename_all = "camelCase")]
    MoveDeclined { request_id: String, project: String, project_name: String },
    /// The agent asked to change this session's work type. Nothing changes
    /// until the user presses Change work type. It stays open past the
    /// turn's end and a restart, until a [`SessionEvent::WorkTypeDeclined`]
    /// or any message from [`PromptOrigin::WorkType`].
    WorkTypeRequested { request: WorkTypeRequest },
    /// The user declined a change of work type. `work_type` is its id.
    #[serde(rename_all = "camelCase")]
    WorkTypeDeclined { request_id: String, work_type: String, name: String },
    /// The agent asked to start a saved dev server. Nothing starts until the
    /// user presses Start server. It stays open past the turn's end and a
    /// restart, until a [`SessionEvent::ServerStartClosed`].
    ServerStartRequested { request: ServerStartRequest },
    /// The user answered a request to start a dev server. `started`: it
    /// runs. `false`: they declined.
    #[serde(rename_all = "camelCase")]
    ServerStartClosed { request_id: String, server_id: String, name: String, started: bool },
    /// The user ran a git action on the session's work from Automatic's
    /// own git panels, not through the agent. Automatic records it so the
    /// chat shows that it happened; the CLI never sees it.
    #[serde(rename_all = "camelCase")]
    GitActed {
        action: SessionGitAction,
        /// The branch committed on, the session's branch that was merged,
        /// or the remote branch pushed to. `None` for a commit on a
        /// detached HEAD.
        branch: Option<String>,
        /// The branch merged into, for [`SessionGitAction::Merge`], or the
        /// remote pushed to, for [`SessionGitAction::Push`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
        /// The commit the action left: the new commit, or the merged
        /// branch's new head. `None` for a push, which reports no commit.
        commit: Option<String>,
        /// What the user should know about the result, such as why Undo
        /// cannot reverse a merge. `None` when there is nothing to add.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The user started a git action on the session's work from
    /// Automatic's git panels, and it did not finish: it stopped, had
    /// nothing to do, or failed. Automatic records it so the chat keeps the
    /// result after the panel that showed it is gone; the CLI never sees it.
    #[serde(rename_all = "camelCase")]
    GitStopped {
        action: SessionGitAction,
        reason: GitStopReason,
        /// As for [`SessionEvent::GitActed`], when known. A failure found
        /// before the branch was read has none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        /// As for [`SessionEvent::GitActed`], when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
        /// How many files have conflicts, for [`GitStopReason::Conflicts`].
        #[serde(default, skip_serializing_if = "is_zero")]
        conflicts: usize,
        /// For [`GitStopReason::Conflicts`]: the merge was never started, or
        /// was undone, so no checkout holds conflicts to resolve. The merge
        /// queue stops this way.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        nothing_merged: bool,
        /// git's or Automatic's reason, for [`GitStopReason::Failed`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// `event`, about one repository of a session that works on several:
    /// a git action, or what happened to its worktree there.
    InRepository {
        repository: String,
        event: Box<SessionEvent>,
    },
    /// The user added repositories to a session that works on several. The
    /// record takes them from here.
    RepositoriesAdded { repositories: Vec<super::transcript::SessionRepository> },
    /// Archiving removed the worktree Automatic made for the session, or
    /// kept it, and deleted or kept its branch. Automatic records it so the
    /// chat keeps what happened to the work's folder; the CLI never sees it.
    #[serde(rename_all = "camelCase")]
    WorktreeCleanedUp {
        /// The session's branch.
        branch_name: String,
        worktree: WorktreeRemoval,
        branch: BranchRemoval,
        /// What went wrong, for the user. `None` when nothing did.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        problem: Option<String>,
        /// The first files that kept the worktree, for
        /// [`WorktreeRemoval::KeptChanges`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kept_files: Vec<String>,
        /// How many files kept it, those in `kept_files` included.
        #[serde(default, skip_serializing_if = "is_zero")]
        kept_file_count: usize,
        /// The branch checked out in the removed worktree when it was not
        /// the session's. It is kept.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other_branch: Option<String>,
    },
}

/// Serde's `skip_serializing_if` for a count that is left out at zero.
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What archived or unarchived a session, as
/// [`SessionEvent::ArchiveChanged`] records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArchiveSource {
    /// The user, from the chat.
    Chat,
    /// The user, from the session list.
    SessionList,
    /// Automatic, because the session's work was finished and the user's
    /// setting archives finished sessions.
    Finished,
    /// An orchestrator.
    Orchestrator,
    /// The merge queue, after it merged the session's branch, because the
    /// user queued the session to be archived then.
    MergeQueue,
    /// The user resumed the archived session, which unarchives it.
    Resume,
}

/// A git action [`SessionEvent::GitActed`] records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionGitAction {
    Commit,
    /// The last commit was changed.
    Amend,
    Merge,
    /// The session's branch was pushed.
    Push,
}

/// Why a git action [`SessionEvent::GitStopped`] records did not finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GitStopReason {
    /// A merge stopped on conflicts. Nothing is committed yet. See
    /// `nothing_merged` for one that left nothing in progress.
    Conflicts,
    /// A merge had nothing to bring in. Nothing changed.
    NothingToDo,
    /// A merge finished on a detached HEAD, so no branch moved.
    Detached,
    /// The remote refused a push, because it has commits the branch lacks.
    Rejected,
    /// git or Automatic refused or failed. `error` says why.
    Failed,
}

impl SessionEvent {
    /// This event, about repository `name` when there is one.
    pub fn in_repository(self, name: Option<&str>) -> SessionEvent {
        match name {
            Some(name) => SessionEvent::InRepository { repository: name.to_string(), event: Box::new(self) },
            None => self,
        }
    }

    /// The subagent whose own transcript this event belongs to, or `None`
    /// for an event of the main conversation. Code that reads the main
    /// conversation, such as a handover or an orchestrator's view of a
    /// worker, skips the events this names a subagent for.
    /// [`SessionEvent::SubagentUpdated`] is not counted: it describes the
    /// subagent to the main conversation.
    pub fn from_subagent(&self) -> Option<&str> {
        match self {
            SessionEvent::MessageChunk { subagent_id, .. }
            | SessionEvent::ThoughtChunk { subagent_id, .. }
            | SessionEvent::ToolCall { subagent_id, .. }
            | SessionEvent::ToolCallUpdate { subagent_id, .. }
            | SessionEvent::PermissionRequested { subagent_id, .. }
            | SessionEvent::QuestionAsked { subagent_id, .. } => subagent_id.as_deref(),
            SessionEvent::SubagentPrompt { subagent_id, .. } => Some(subagent_id),
            _ => None,
        }
    }
}

/// The main conversation's events in `events` as JSON, for comparing with a
/// saved copy: events tagged with a subagent are left out, and every
/// `atMs` is set to 0, since it is the time the test ran.
#[cfg(test)]
pub(super) fn main_transcript_json(events: &[SessionEvent]) -> serde_json::Value {
    let main: Vec<&SessionEvent> = events.iter().filter(|e| e.from_subagent().is_none()).collect();
    let mut value = serde_json::to_value(main).expect("events serialise");
    for event in value.as_array_mut().into_iter().flatten() {
        if event.get("atMs").is_some() {
            event["atMs"] = serde_json::json!(0);
        }
    }
    value
}

/// What an orchestrator did in a worker session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrchestratorAction {
    /// It sent a message.
    Sent,
    /// It answered a question.
    Answered,
    /// It put the session on hold with `orch_hold`. Older transcripts also
    /// use it for a hold the orchestrator's pause placed.
    Held,
    /// It took the session off its own hold and resumed it. Older
    /// transcripts also use it for the release after a pause.
    Resumed,
    /// The user paused the orchestrator, and the pause put the session on
    /// hold.
    HeldByPause,
    /// The user resumed the orchestrator, and the resume took the session
    /// off its pause's hold.
    ResumedAfterPause,
}

impl OrchestratorAction {
    /// The transcript notice for this action by orchestrator `name`, such
    /// as "Held by <name>", or "Held: <name> paused by the user" when the
    /// user's pause did it.
    pub fn notice(self, name: &str) -> String {
        match self {
            OrchestratorAction::Sent => format!("Sent by {}", name),
            OrchestratorAction::Answered => format!("Answered by {}", name),
            OrchestratorAction::Held => format!("Held by {}", name),
            OrchestratorAction::Resumed => format!("Resumed by {}", name),
            OrchestratorAction::HeldByPause => format!("Held: {} paused by the user", name),
            OrchestratorAction::ResumedAfterPause => format!("Resumed: {} resumed by the user", name),
        }
    }
}

/// Whether `c` is in Unicode general category Cf (format), Zl (line
/// separator) or Zp (paragraph separator), as of Unicode 16, or a variation
/// selector. Written out
/// because std has no category lookup.
pub fn is_format_or_separator(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
            // Variation selectors (category Mn) draw as nothing and can
            // carry hidden bytes in a label the user clicks.
            | 0xFE00..=0xFE0F
            | 0xE0100..=0xE01EF
    )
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

/// Where a subagent is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubagentStatus {
    Running,
    Completed,
    Failed,
    /// Interrupted or stopped before it finished.
    Stopped,
}

/// A subagent's running totals, as its protocol reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentUsage {
    /// Tokens the subagent has used so far.
    pub total_tokens: u64,
    /// Tool calls the subagent has made so far.
    pub tool_uses: u64,
}

/// A [`SessionEvent::SubagentUpdated`] being built by a protocol. Starts
/// as running with every other field unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentChange {
    pub subagent_id: String,
    pub tool_call_id: Option<String>,
    pub title: Option<String>,
    pub agent_type: Option<String>,
    pub activity: Option<String>,
    pub report: Option<String>,
    pub usage: Option<SubagentUsage>,
    pub model: Option<String>,
    pub status: SubagentStatus,
}

impl SubagentChange {
    pub fn new(subagent_id: impl Into<String>) -> Self {
        Self {
            subagent_id: subagent_id.into(),
            tool_call_id: None,
            title: None,
            agent_type: None,
            activity: None,
            report: None,
            usage: None,
            model: None,
            status: SubagentStatus::Running,
        }
    }

    /// The event, stamped with the time now.
    pub fn into_event(self) -> SessionEvent {
        SessionEvent::SubagentUpdated {
            subagent_id: self.subagent_id,
            tool_call_id: self.tool_call_id,
            title: self.title,
            agent_type: self.agent_type,
            activity: self.activity,
            report: self.report,
            usage: self.usage,
            model: self.model,
            status: self.status,
            at_ms: now_ms(),
        }
    }
}

/// The time now, in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        // A clock before 1970 is broken; zero shows as "no duration".
        .unwrap_or(0)
}

/// Who started a compaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompactTrigger {
    /// The user asked for it.
    Manual,
    /// The agent compacted on its own, because the context was nearly full.
    Auto,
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

/// One question the agent asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// Identifies the question in the answers the GUI sends back.
    pub id: String,
    /// A short label for the question. May be empty.
    pub header: String,
    pub question: String,
    /// The choices offered. Empty: the user types the answer.
    pub options: Vec<QuestionOption>,
    /// The user may pick more than one option.
    pub multi_select: bool,
    /// The user may type an answer of their own instead of an option.
    pub allow_other: bool,
    /// The answer is a secret, such as a password. The GUI hides it.
    pub secret: bool,
}

/// One choice offered for a [`Question`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    /// Shown to the user and sent back as the answer.
    pub label: String,
    pub description: Option<String>,
}

/// The user's answers, by [`Question::id`]. Each holds the chosen option
/// labels or the typed text.
pub type Answers = std::collections::HashMap<String, Vec<String>>;

/// One question and the answer the user gave, as the transcript keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnsweredQuestion {
    pub header: String,
    pub question: String,
    /// The chosen option labels or typed text, trimmed. Always empty for a
    /// secret question, so the secret never reaches the transcript file.
    pub answers: Vec<String>,
    /// The answer was a secret and is not kept.
    pub secret: bool,
}

/// The [`SessionEvent::QuestionAnswered`] for `questions`. `answers` is
/// `None` when the user skipped them. Call it only after
/// [`check_answers`] accepted the answers.
pub fn question_answered(request_id: &str, questions: &[Question], answers: Option<&Answers>) -> SessionEvent {
    let questions = questions
        .iter()
        .map(|question| AnsweredQuestion {
            header: question.header.clone(),
            question: question.question.clone(),
            answers: match answers.and_then(|a| a.get(&question.id)) {
                Some(given) if !question.secret => given
                    .iter()
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
                _ => Vec::new(),
            },
            secret: question.secret,
        })
        .collect();
    SessionEvent::QuestionAnswered {
        request_id: request_id.to_string(),
        questions,
        skipped: answers.is_none(),
    }
}

/// Check `answers` names only questions in `questions`, and that each
/// question has an answer. Returns an error message for the user.
pub fn check_answers(questions: &[Question], answers: &Answers) -> Result<(), String> {
    if let Some(unknown) = answers.keys().find(|id| !questions.iter().any(|q| &q.id == *id)) {
        return Err(format!("No question '{}' in this request", unknown));
    }
    for question in questions {
        let given = answers.get(&question.id).map(|a| a.iter().any(|s| !s.trim().is_empty()));
        if given != Some(true) {
            return Err(format!("Answer the question \"{}\" first", question.question));
        }
        if !question.multi_select && answers[&question.id].len() > 1 {
            return Err(format!("Pick one answer for \"{}\"", question.question));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::usage::{ContextPart, ContextPartKind};
    use serde_json::json;

    #[test]
    fn pause_holds_say_the_user_paused_and_old_actions_still_load() {
        let held = SessionEvent::OrchestratorActed { orchestrator: "Dispatcher".into(), action: OrchestratorAction::HeldByPause, request_id: None };
        assert_eq!(serde_json::to_value(&held).unwrap(), json!({ "type": "orchestratorActed", "orchestrator": "Dispatcher", "action": "heldByPause" }));
        assert_eq!(OrchestratorAction::HeldByPause.notice("Dispatcher"), "Held: Dispatcher paused by the user");
        assert_eq!(OrchestratorAction::ResumedAfterPause.notice("Dispatcher"), "Resumed: Dispatcher resumed by the user");
        assert_eq!(OrchestratorAction::Held.notice("Dispatcher"), "Held by Dispatcher");
        for (old, action) in [("held", OrchestratorAction::Held), ("resumed", OrchestratorAction::Resumed), ("sent", OrchestratorAction::Sent)] {
            let saved = json!({ "type": "orchestratorActed", "orchestrator": "D", "action": old });
            let loaded: SessionEvent = serde_json::from_value(saved).unwrap();
            assert_eq!(loaded, SessionEvent::OrchestratorActed { orchestrator: "D".into(), action, request_id: None });
        }
    }

    /// `src/lib/agentSessions.ts` mirrors these by hand, and transcripts
    /// keep an open request across restarts, so they must load again.
    #[test]
    fn session_requests_keep_their_shape() {
        let request = SessionRequest {
            request_id: "r1".into(),
            project: "shop-key".into(),
            project_name: "Shop".into(),
            folder: "/work/shop".into(),
            agent: AgentKind::Claude,
            plan: None,
            plan_label: None,
            model: Some("opus".into()),
            effort: None,
            model_unchecked: false,
            permission_mode: PermissionMode::AcceptEdits,
            worktree: true,
            repository: None,
            title: "T".into(),
            prompt: "P".into(),
            reason: "R".into(),
        };
        let closed = |outcome| SessionEvent::SessionRequestClosed { request_id: "r1".into(), title: "T".into(), outcome };
        let move_request = MoveRequest {
            request_id: "m1".into(),
            project: "shop-key".into(),
            project_name: "Shop".into(),
            folder: "/work/shop".into(),
            reason: "R".into(),
        };
        let work_type_request = WorkTypeRequest {
            request_id: "w1".into(),
            work_type: "bug-fix".into(),
            name: "Bug fix".into(),
            summary: "S".into(),
            current: "Explore".into(),
            reason: "R".into(),
        };
        let server_request = ServerStartRequest {
            request_id: "d1".into(),
            server_id: "web-id".into(),
            name: "web".into(),
            command: "npm run dev".into(),
            checkout: crate::agent_sessions::server_tools::ServerCheckout::Session,
            folder: "/work/shop".into(),
            reason: "R".into(),
        };
        let cases = [
            (
                SessionEvent::ServerStartRequested { request: server_request },
                json!({ "type": "serverStartRequested", "request": {
                    "requestId": "d1", "serverId": "web-id", "name": "web", "command": "npm run dev",
                    "checkout": "session", "folder": "/work/shop", "reason": "R",
                } }),
            ),
            (
                SessionEvent::ServerStartClosed { request_id: "d1".into(), server_id: "web-id".into(), name: "web".into(), started: true },
                json!({ "type": "serverStartClosed", "requestId": "d1", "serverId": "web-id", "name": "web", "started": true }),
            ),
            (
                SessionEvent::WorkTypeRequested { request: work_type_request },
                json!({ "type": "workTypeRequested", "request": {
                    "requestId": "w1", "workType": "bug-fix", "name": "Bug fix", "summary": "S", "current": "Explore", "reason": "R",
                } }),
            ),
            (
                SessionEvent::WorkTypeDeclined { request_id: "w1".into(), work_type: "bug-fix".into(), name: "Bug fix".into() },
                json!({ "type": "workTypeDeclined", "requestId": "w1", "workType": "bug-fix", "name": "Bug fix" }),
            ),
            (
                SessionEvent::MoveRequested { request: move_request },
                json!({ "type": "moveRequested", "request": {
                    "requestId": "m1", "project": "shop-key", "projectName": "Shop", "folder": "/work/shop", "reason": "R",
                } }),
            ),
            (
                SessionEvent::MoveDeclined { request_id: "m1".into(), project: "shop-key".into(), project_name: "Shop".into() },
                json!({ "type": "moveDeclined", "requestId": "m1", "project": "shop-key", "projectName": "Shop" }),
            ),
            (
                SessionEvent::SessionRequested { request },
                json!({ "type": "sessionRequested", "request": {
                    "requestId": "r1", "project": "shop-key", "projectName": "Shop", "folder": "/work/shop",
                    "agent": "claude", "plan": null, "planLabel": null, "model": "opus", "effort": null, "modelUnchecked": false,
                    "permissionMode": "acceptEdits", "worktree": true, "repository": null,
                    "title": "T", "prompt": "P", "reason": "R",
                } }),
            ),
            (
                SessionEvent::SessionRequestFailed { request_id: "r1".into(), error: "E".into() },
                json!({ "type": "sessionRequestFailed", "requestId": "r1", "error": "E" }),
            ),
            (
                SessionEvent::SessionRequestStarting { request_id: "r1".into() },
                json!({ "type": "sessionRequestStarting", "requestId": "r1" }),
            ),
            (
                closed(SessionRequestOutcome::Started { session_id: "r1".into() }),
                json!({ "type": "sessionRequestClosed", "requestId": "r1", "title": "T", "outcome": { "kind": "started", "sessionId": "r1" } }),
            ),
            (
                closed(SessionRequestOutcome::Kept { session_id: "r1".into(), note: "N".into() }),
                json!({ "type": "sessionRequestClosed", "requestId": "r1", "title": "T", "outcome": { "kind": "kept", "sessionId": "r1", "note": "N" } }),
            ),
            (
                closed(SessionRequestOutcome::Declined),
                json!({ "type": "sessionRequestClosed", "requestId": "r1", "title": "T", "outcome": { "kind": "declined" } }),
            ),
        ];
        for (event, shape) in cases {
            assert_eq!(serde_json::to_value(&event).unwrap(), shape);
            assert_eq!(serde_json::from_value::<SessionEvent>(shape).unwrap(), event);
        }
        let origin = PromptOrigin::Session { session_id: "s0".into(), title: Some("Checkout".into()) };
        let saved = serde_json::to_value(&origin).unwrap();
        assert_eq!(saved, json!({ "kind": "session", "sessionId": "s0", "title": "Checkout" }));
        assert_eq!(serde_json::from_value::<PromptOrigin>(saved).unwrap(), origin);
        let switched = PromptOrigin::WorkType { chosen: None };
        let saved = serde_json::to_value(&switched).unwrap();
        assert_eq!(saved, json!({ "kind": "workType", "chosen": null }));
        assert_eq!(serde_json::from_value::<PromptOrigin>(saved).unwrap(), switched);
    }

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
                SessionEvent::UserPrompt { text: "hi".into(), attachments: vec![], origin: None },
                json!({ "type": "userPrompt", "text": "hi" }),
            ),
            (
                SessionEvent::UserPrompt {
                    text: "hi".into(),
                    attachments: vec![AttachedFile { name: "a.png".into(), path: "/x/1-a.png".into() }],
                    origin: None,
                },
                json!({ "type": "userPrompt", "text": "hi", "attachments": [{ "name": "a.png", "path": "/x/1-a.png" }] }),
            ),
            (
                SessionEvent::UserPrompt {
                    text: "go".into(),
                    attachments: vec![],
                    origin: Some(PromptOrigin::Engine {
                        message: Some(EngineMessage {
                            kind: EngineMessageKind::Events,
                            events: vec![
                                EngineEventNote {
                                    kind: EngineEventKind::Question,
                                    session_id: Some("w1".into()),
                                    label: Some("App".into()),
                                    user_text: None,
                                    item_key: None,
                                    option: None,
                                    from_id: None,
                                    from_name: None,
                                    message_text: None,
                                },
                                EngineEventNote {
                                    kind: EngineEventKind::UserMessage,
                                    session_id: None,
                                    label: None,
                                    user_text: Some("Use main".into()),
                                    item_key: None,
                                    option: None,
                                    from_id: None,
                                    from_name: None,
                                    message_text: None,
                                },
                            ],
                        }),
                    }),
                },
                json!({ "type": "userPrompt", "text": "go", "origin": { "kind": "engine", "message": { "kind": "events", "events": [
                    { "kind": "question", "sessionId": "w1", "label": "App" },
                    { "kind": "userMessage", "userText": "Use main" },
                ] } } }),
            ),
            (
                SessionEvent::UserPrompt {
                    text: "brief".into(),
                    attachments: vec![],
                    origin: Some(PromptOrigin::Orchestrator { id: None, name: "Dispatcher".into() }),
                },
                json!({ "type": "userPrompt", "text": "brief", "origin": { "kind": "orchestrator", "name": "Dispatcher" } }),
            ),
            (
                SessionEvent::UserPrompt {
                    text: "done".into(),
                    attachments: Vec::new(),
                    origin: Some(PromptOrigin::Orchestrator { id: Some("o1".into()), name: "Dispatcher".into() }),
                },
                json!({ "type": "userPrompt", "text": "done", "origin": { "kind": "orchestrator", "id": "o1", "name": "Dispatcher" } }),
            ),
            (
                SessionEvent::UserPrompt { text: "conflict".into(), attachments: vec![], origin: Some(PromptOrigin::MergeQueue) },
                json!({ "type": "userPrompt", "text": "conflict", "origin": { "kind": "mergeQueue" } }),
            ),
            (
                SessionEvent::UserPrompt { text: "your turn".into(), attachments: vec![], origin: Some(PromptOrigin::Queue) },
                json!({ "type": "userPrompt", "text": "your turn", "origin": { "kind": "queue" } }),
            ),
            (
                SessionEvent::MessageChunk { text: "hi".into(), subagent_id: Some("a1".into()) },
                json!({ "type": "messageChunk", "text": "hi", "subagentId": "a1" }),
            ),
            (
                SessionEvent::MessageChunk { text: "hi".into(), subagent_id: None },
                json!({ "type": "messageChunk", "text": "hi" }),
            ),
            (
                SessionEvent::SubagentPrompt { subagent_id: "a1".into(), text: "Count files".into() },
                json!({ "type": "subagentPrompt", "subagentId": "a1", "text": "Count files" }),
            ),
            (
                SessionEvent::ToolCall { tool_call_id: "t".into(), name: "Glob".into(), title: "*.rs".into(), subagent_id: Some("a1".into()) },
                json!({ "type": "toolCall", "toolCallId": "t", "name": "Glob", "title": "*.rs", "subagentId": "a1" }),
            ),
            (
                SessionEvent::ToolCallUpdate { tool_call_id: "t".into(), status: ToolStatus::Declined, output: "".into(), subagent_id: None },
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
                    subagent_id: None,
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
                SessionEvent::AgentChanged { agent: AgentKind::Codex, plan: None, model: None, effort: Some("high".into()) },
                json!({ "type": "agentChanged", "agent": "codex", "model": null, "effort": "high" }),
            ),
            (
                SessionEvent::AgentChanged { agent: AgentKind::Claude, plan: Some("0123456789abcdef0123456789abcdef".into()), model: None, effort: None },
                json!({ "type": "agentChanged", "agent": "claude", "plan": "0123456789abcdef0123456789abcdef", "model": null, "effort": null }),
            ),
            (
                SessionEvent::ProjectMoved { project: "k1".into(), project_name: "Shop".into(), folder: "/work/shop".into(), running: true },
                json!({ "type": "projectMoved", "project": "k1", "projectName": "Shop", "folder": "/work/shop", "running": true }),
            ),
            (
                SessionEvent::Renamed { title: "Fix the build".into() },
                json!({ "type": "renamed", "title": "Fix the build" }),
            ),
            (
                SessionEvent::AutoNamed { title: "Fix the build".into(), replaces: "the build is broken again".into() },
                json!({ "type": "autoNamed", "title": "Fix the build", "replaces": "the build is broken again" }),
            ),
            (
                SessionEvent::BackgroundTasksChanged {
                    count: 1,
                    tasks: vec![BackgroundTask { id: "b1".into(), description: "Start the app".into() }],
                },
                json!({ "type": "backgroundTasksChanged", "count": 1, "tasks": [{ "id": "b1", "description": "Start the app" }] }),
            ),
            (
                SessionEvent::CompactingChanged { active: true },
                json!({ "type": "compactingChanged", "active": true }),
            ),
            (
                SessionEvent::ChoiceChanged { model: Some("opus".into()), effort: None, next_turn: false },
                json!({ "type": "choiceChanged", "model": "opus", "effort": null, "nextTurn": false }),
            ),
            (
                SessionEvent::QuestionAsked {
                    request_id: "q".into(),
                    questions: vec![Question {
                        id: "0".into(),
                        header: "H".into(),
                        question: "Q?".into(),
                        options: vec![QuestionOption { label: "A".into(), description: None }],
                        multi_select: false,
                        allow_other: true,
                        secret: false,
                    }],
                    answer_as_message: false,
                    subagent_id: None,
                },
                json!({ "type": "questionAsked", "requestId": "q", "answerAsMessage": false, "questions": [{
                    "id": "0", "header": "H", "question": "Q?",
                    "options": [{ "label": "A", "description": null }],
                    "multiSelect": false, "allowOther": true, "secret": false }] }),
            ),
            (
                SessionEvent::QuestionAnswered {
                    request_id: "q".into(),
                    questions: vec![AnsweredQuestion {
                        header: "H".into(),
                        question: "Q?".into(),
                        answers: vec!["A".into()],
                        secret: false,
                    }],
                    skipped: false,
                },
                json!({ "type": "questionAnswered", "requestId": "q", "skipped": false, "questions": [{
                    "header": "H", "question": "Q?", "answers": ["A"], "secret": false }] }),
            ),
            (
                SessionEvent::UsageUpdated {
                    plan: Some("Max".into()),
                    limits: Some(vec![UsageLimit {
                        label: "Weekly".into(),
                        percent: 84.0,
                        resets_at: Some(1),
                        window_minutes: Some(10080),
                        severity: crate::agent_sessions::usage::UsageSeverity::Warning,
                        model: None,
                    }]),
                    context: Some(ContextUsage {
                        used_tokens: 10,
                        max_tokens: 100,
                        parts: vec![ContextPart {
                            label: "Skills".into(),
                            tokens: 4,
                            kind: ContextPartKind::Reserved,
                        }],
                        auto_compact_at: Some(90),
                    }),
                },
                json!({ "type": "usageUpdated", "plan": "Max",
                        "limits": [{ "label": "Weekly", "percent": 84.0, "resetsAt": 1, "windowMinutes": 10080, "severity": "warning", "model": null }],
                        "context": { "usedTokens": 10, "maxTokens": 100,
                                     "parts": [{ "label": "Skills", "tokens": 4, "kind": "reserved" }],
                                     "autoCompactAt": 90 } }),
            ),
            (
                SessionEvent::Exited { code: Some(0), requested: true },
                json!({ "type": "exited", "code": 0, "requested": true }),
            ),
            (
                SessionEvent::ResumedAfterRestart { interrupted_turn: true },
                json!({ "type": "resumedAfterRestart", "interruptedTurn": true }),
            ),
            (SessionEvent::Resumed, json!({ "type": "resumed" })),
            (
                SessionEvent::WorktreeRestored {
                    branch: "session/x".into(),
                    branch_recreated: true,
                    warnings: vec!["w".into()],
                },
                json!({ "type": "worktreeRestored", "branch": "session/x",
                        "branchRecreated": true, "warnings": ["w"] }),
            ),
            (
                SessionEvent::WorkStateChanged { state: NextStepState::Finished },
                json!({ "type": "workStateChanged", "state": "finished" }),
            ),
            (
                SessionEvent::TaskLinkChanged {
                    link: Some(crate::core::tasks::TaskLink {
                        tracker: "linear".into(),
                        account: "a1".into(),
                        task_id: "t1".into(),
                        key: "SHOP-142".into(),
                    }),
                },
                json!({ "type": "taskLinkChanged",
                        "link": { "tracker": "linear", "account": "a1", "taskId": "t1", "key": "SHOP-142" } }),
            ),
            (SessionEvent::TaskLinkChanged { link: None }, json!({ "type": "taskLinkChanged", "link": null })),
            (
                SessionEvent::TaskStatusUpdated(Box::new(crate::agent_sessions::task_move_log::TaskMove {
                    id: "m1".into(),
                    trigger: crate::core::tasks::MoveTrigger::PullRequest,
                    link: crate::core::tasks::TaskLink {
                        tracker: "linear".into(),
                        account: "a1".into(),
                        task_id: "t1".into(),
                        key: "SHOP-142".into(),
                    },
                    step: crate::agent_sessions::task_move_log::MoveStep::Skipped,
                    reason: Some(crate::core::tasks::MoveReason::NotForward),
                    from: Some(crate::agent_sessions::task_move_log::StatusName { id: "s1".into(), name: "In Review".into() }),
                    to: None,
                    merge_commit: None,
                    commits: Vec::new(),
                    tick: None,
                    at_ms: 5,
                })),
                json!({ "type": "taskStatusUpdated", "id": "m1", "trigger": "pullRequest",
                        "link": { "tracker": "linear", "account": "a1", "taskId": "t1", "key": "SHOP-142" },
                        "step": "skipped", "reason": "notForward", "from": { "id": "s1", "name": "In Review" }, "atMs": 5 }),
            ),
            (
                SessionEvent::ArchiveChanged { archived: true, by: ArchiveSource::SessionList },
                json!({ "type": "archiveChanged", "archived": true, "by": "sessionList" }),
            ),
            (
                SessionEvent::ArchiveChanged { archived: true, by: ArchiveSource::MergeQueue },
                json!({ "type": "archiveChanged", "archived": true, "by": "mergeQueue" }),
            ),
            (
                SessionEvent::CompleteMarked { complete: None },
                json!({ "type": "completeMarked", "complete": null }),
            ),
            (
                SessionEvent::WaitChanged {
                    wait: crate::agent_sessions::waiting::SessionWait::User { reason: "Pick a colour".into() },
                },
                json!({ "type": "waitChanged", "wait": { "on": "user", "reason": "Pick a colour" } }),
            ),
            (
                SessionEvent::GitActed {
                    action: SessionGitAction::Merge,
                    branch: Some("session/x".into()),
                    into: Some("main".into()),
                    commit: Some("abc123".into()),
                    note: Some("Undo cannot reverse it.".into()),
                },
                json!({ "type": "gitActed", "action": "merge", "branch": "session/x", "into": "main", "commit": "abc123",
                        "note": "Undo cannot reverse it." }),
            ),
            (
                SessionEvent::GitActed { action: SessionGitAction::Commit, branch: None, into: None, commit: Some("def456".into()), note: None },
                json!({ "type": "gitActed", "action": "commit", "branch": null, "commit": "def456" }),
            ),
            (
                SessionEvent::GitActed {
                    action: SessionGitAction::Push,
                    branch: Some("session/x".into()),
                    into: Some("origin".into()),
                    commit: None,
                    note: None,
                },
                json!({ "type": "gitActed", "action": "push", "branch": "session/x", "into": "origin", "commit": null }),
            ),
            (
                SessionEvent::GitStopped {
                    action: SessionGitAction::Merge,
                    reason: GitStopReason::Conflicts,
                    branch: Some("session/x".into()),
                    into: Some("main".into()),
                    conflicts: 2,
                    nothing_merged: false,
                    error: None,
                },
                json!({ "type": "gitStopped", "action": "merge", "reason": "conflicts", "branch": "session/x", "into": "main",
                        "conflicts": 2 }),
            ),
            (
                SessionEvent::GitStopped {
                    action: SessionGitAction::Merge,
                    reason: GitStopReason::Conflicts,
                    branch: Some("session/x".into()),
                    into: Some("main".into()),
                    conflicts: 2,
                    nothing_merged: true,
                    error: None,
                },
                json!({ "type": "gitStopped", "action": "merge", "reason": "conflicts", "branch": "session/x", "into": "main",
                        "conflicts": 2, "nothingMerged": true }),
            ),
            (
                SessionEvent::GitStopped {
                    action: SessionGitAction::Push,
                    reason: GitStopReason::Failed,
                    branch: None,
                    into: None,
                    conflicts: 0,
                    nothing_merged: false,
                    error: Some("no network".into()),
                },
                json!({ "type": "gitStopped", "action": "push", "reason": "failed", "error": "no network" }),
            ),
            (
                SessionEvent::WorktreeCleanedUp {
                    branch_name: "session/x".into(),
                    worktree: WorktreeRemoval::Removed,
                    branch: BranchRemoval::KeptUnmerged,
                    problem: None,
                    kept_files: Vec::new(),
                    kept_file_count: 0,
                    other_branch: None,
                },
                json!({ "type": "worktreeCleanedUp", "branchName": "session/x", "worktree": "removed", "branch": "kept_unmerged" }),
            ),
            (
                SessionEvent::WorktreeCleanedUp {
                    branch_name: "session/x".into(),
                    worktree: WorktreeRemoval::KeptChanges,
                    branch: BranchRemoval::KeptWithWorktree,
                    problem: None,
                    kept_files: vec!["a.txt".into()],
                    kept_file_count: 1,
                    other_branch: None,
                },
                json!({ "type": "worktreeCleanedUp", "branchName": "session/x", "worktree": "kept_changes", "branch": "kept_with_worktree",
                        "keptFiles": ["a.txt"], "keptFileCount": 1 }),
            ),
            (
                SessionEvent::WorktreeCleanedUp {
                    branch_name: "session/x".into(),
                    worktree: WorktreeRemoval::Removed,
                    branch: BranchRemoval::Deleted,
                    problem: None,
                    kept_files: Vec::new(),
                    kept_file_count: 0,
                    other_branch: Some("feature/y".into()),
                },
                json!({ "type": "worktreeCleanedUp", "branchName": "session/x", "worktree": "removed", "branch": "deleted",
                        "otherBranch": "feature/y" }),
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(serde_json::to_value(&event).unwrap(), expected);
        }
        // A cleanup saved before it named files or another branch loads, and saves the same.
        let old = json!({ "type": "worktreeCleanedUp", "branchName": "session/x", "worktree": "kept_changes", "branch": "kept_with_worktree" });
        let loaded: SessionEvent = serde_json::from_value(old.clone()).unwrap();
        assert!(
            matches!(&loaded, SessionEvent::WorktreeCleanedUp { kept_files, kept_file_count: 0, other_branch: None, .. } if kept_files.is_empty()),
            "{loaded:?}"
        );
        assert_eq!(serde_json::to_value(&loaded).unwrap(), old);
        // A git event saved before notes and pushes existed loads unchanged.
        let old = json!({ "type": "gitActed", "action": "merge", "branch": "session/x", "into": "main", "commit": "abc123" });
        let loaded: SessionEvent = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(
            loaded,
            SessionEvent::GitActed {
                action: SessionGitAction::Merge,
                branch: Some("session/x".into()),
                into: Some("main".into()),
                commit: Some("abc123".into()),
                note: None,
            }
        );
        assert_eq!(serde_json::to_value(&loaded).unwrap(), old);
        // A count saved before the tasks were kept.
        let old = json!({ "type": "backgroundTasksChanged", "count": 2 });
        let loaded: SessionEvent = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(loaded, SessionEvent::BackgroundTasksChanged { count: 2, tasks: vec![] });
        assert_eq!(serde_json::to_value(&loaded).unwrap(), old);
        // A prompt saved before attachments or origins existed still loads, as the user's.
        let old: SessionEvent = serde_json::from_value(json!({ "type": "userPrompt", "text": "hi" })).unwrap();
        assert_eq!(old, SessionEvent::UserPrompt { text: "hi".into(), attachments: vec![], origin: None });
        // An engine prompt with no recorded message still loads.
        let engine: SessionEvent =
            serde_json::from_value(json!({ "type": "userPrompt", "text": "go", "origin": { "kind": "engine" } })).unwrap();
        assert_eq!(engine, SessionEvent::UserPrompt { text: "go".into(), attachments: vec![], origin: Some(PromptOrigin::Engine { message: None }) });
        // Events saved before subagents had transcripts load as the main
        // conversation's.
        for old in [
            json!({ "type": "messageChunk", "text": "a" }),
            json!({ "type": "thoughtChunk", "text": "a" }),
            json!({ "type": "toolCall", "toolCallId": "t", "name": "Bash", "title": "ls" }),
            json!({ "type": "toolCallUpdate", "toolCallId": "t", "status": "completed", "output": "" }),
            json!({ "type": "permissionRequested", "requestId": "p", "title": "T", "detail": "D", "reason": null,
                    "options": [], "complete": true }),
            json!({ "type": "questionAsked", "requestId": "q", "questions": [], "answerAsMessage": false }),
        ] {
            let loaded: SessionEvent = serde_json::from_value(old.clone()).unwrap();
            assert_eq!(loaded.from_subagent(), None, "{}", old);
            assert_eq!(serde_json::to_value(&loaded).unwrap(), old, "an old event saves unchanged");
        }
        // A restart notice saved before the interrupted turn was kept still loads.
        let old: SessionEvent = serde_json::from_value(json!({ "type": "resumedAfterRestart" })).unwrap();
        assert_eq!(old, SessionEvent::ResumedAfterRestart { interrupted_turn: false });
    }

    #[test]
    fn capped_detail_marks_cut_text_as_incomplete() {
        assert_eq!(capped_detail("ls".into()), ("ls".to_string(), true));
        let (text, complete) = capped_detail("e".repeat(MAX_ACTION_CHARS + 1));
        assert!(!complete);
        assert!(text.ends_with("(cut short)"));
    }

    fn one_question(multi_select: bool) -> Vec<Question> {
        vec![Question {
            id: "0".into(),
            header: String::new(),
            question: "Which?".into(),
            options: Vec::new(),
            multi_select,
            allow_other: true,
            secret: false,
        }]
    }

    #[test]
    fn check_answers_needs_every_question_and_no_strangers() {
        let answers = |pairs: &[(&str, &[&str])]| -> Answers {
            pairs.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
        };
        assert!(check_answers(&one_question(false), &answers(&[("0", &["A"])])).is_ok());
        assert!(check_answers(&one_question(false), &answers(&[])).is_err(), "missing");
        assert!(check_answers(&one_question(false), &answers(&[("0", &["  "])])).is_err(), "blank");
        assert!(check_answers(&one_question(false), &answers(&[("0", &["A"]), ("1", &["B"])])).is_err(), "unknown id");
        assert!(check_answers(&one_question(false), &answers(&[("0", &["A", "B"])])).is_err(), "two for single");
        assert!(check_answers(&one_question(true), &answers(&[("0", &["A", "B"])])).is_ok());
    }

    #[test]
    fn question_answered_keeps_answers_but_never_a_secret() {
        let mut questions = one_question(true);
        questions.push(Question {
            id: "1".into(),
            header: "Token".into(),
            question: "Paste it".into(),
            options: vec![],
            multi_select: false,
            allow_other: true,
            secret: true,
        });
        let given: Answers = [
            ("0".to_string(), vec![" A ".to_string(), "".to_string(), "B".to_string()]),
            ("1".to_string(), vec!["hunter2".to_string()]),
        ]
        .into_iter()
        .collect();
        let SessionEvent::QuestionAnswered { request_id, questions: kept, skipped } =
            question_answered("r", &questions, Some(&given))
        else {
            panic!("expected QuestionAnswered");
        };
        assert_eq!(request_id, "r");
        assert!(!skipped);
        assert_eq!(kept[0].question, "Which?");
        assert_eq!(kept[0].answers, vec!["A".to_string(), "B".to_string()], "trimmed, blanks dropped");
        assert!(kept[1].secret);
        assert!(kept[1].answers.is_empty(), "a secret is never kept");
        assert!(!serde_json::to_string(&kept).unwrap().contains("hunter2"));

        let SessionEvent::QuestionAnswered { questions: kept, skipped, .. } = question_answered("r", &questions, None) else {
            panic!("expected QuestionAnswered");
        };
        assert!(skipped);
        assert!(kept.iter().all(|q| q.answers.is_empty()));
    }
}
