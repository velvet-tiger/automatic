import { memo, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  AlertCircle,
  ArrowDown,
  Bot,
  Brain,
  Briefcase,
  CircleCheck,
  CircleHelp,
  CircleSlash,
  CircleX,
  ChevronRight,
  Folder,
  FolderInput,
  GitBranch,
  Loader2,
  PanelRight,
  Play,
  RotateCcw,
} from "lucide-react";
import { InlineMarkdown, LimitedMarkdown, MarkdownPreview } from "../../../components/MarkdownPreview";
import {
  answerableOptions,
  draftAnswers,
  splitQuestion,
  toggleChoice,
  typeOther,
  type Answers,
  type PendingQuestion,
  type QuestionDraft,
  agentChoices,
  canStartWith,
  choiceForModel,
  DEFAULT_MODE,
  groupSubagents,
  hasConversation,
  isEntryVisible,
  providerLabel,
  planSummaryFor,
  requestAskerLabel,
  runningSubagents,
  sidebarSubagents,
  savedQueueArchive,
  saveLastDefaultModel,
  saveQueueArchive,
  savedDetailsSidebarOpen,
  savedDetailsSidebarWidth,
  saveDetailsSidebarWidth,
  clampDetailsSidebarWidth,
  saveDetailsSidebarOpen,
  savedVerbosity,
  saveVerbosity,
  STEERS_MID_TURN,
  holdsMessage,
  queueMessage,
  queuedToSend,
  usageSupportFor,
  type QueuedMessage,
  type AgentId,
  type AgentSetup,
  type MergePress,
  type ModelChoice,
  type PendingPermission,
  type PermissionMode,
  isPaused,
  repositoryNames,
  sessionBranch,
  sessionDotState,
  awaitedTasks,
  type SessionRequest,
  type SessionRequestAnswerKind,
  type SessionSummary,
  type SessionView,
  type SubagentEntry,
  type ToolEntryStatus,
  type TranscriptEntry,
  type Verbosity,
} from "../../../lib/agentSessions";
import { useSessionStartLayers } from "../../../lib/sessionDefaultsSetting";
import BackgroundTasks from "./BackgroundTasks";
import SessionTitleInput from "./SessionTitleInput";
import DismissButton from "./DismissButton";
import SessionDot from "./SessionDot";
import EngineMessageCard, { OrchestratorMessageCard, SubagentMessageCard, type EngineLinks } from "./EngineMessageCard";
import UserBubble from "./UserBubble";
import NoticeLine from "./NoticeLine";
import MoveRequestCard from "./MoveRequestCard";
import SessionRequestCard from "./SessionRequestCard";
import ModelPicker, { useAgentModels } from "./ModelPicker";
import { addAttachments } from "./attachments";
import Composer, { DropOverlay, FooterLabel } from "./Composer";
import { confirmContextResend } from "./confirmContextResend";
import ModeSelect from "./ModeSelect";
import SessionSidebar from "./SessionSidebar";
import SkillsModal from "./SkillsModal";
import SessionFileRefActions from "./SessionFileRefActions";
import SubagentGroup, { revealSubagent } from "./SubagentGroup";
import UsageBars from "./UsageBars";
import VerbositySelect from "./VerbositySelect";
import ServerStartCard from "./ServerStartCard";
import WorkTypeRequestCard from "./WorkTypeRequestCard";
import WorkTypeSelect from "./WorkTypeSelect";
import { useFileDrop } from "./useFileDrop";
import { useSessionDraft } from "./useSessionDraft";
import { useFollowLatest } from "./useFollowLatest";
import NextStepBar, { MergeQueueCard, useNextStep } from "./NextStepBar";
import { asksToMerge, beforeSessionIn, commitRequest, directGitApplies, hasCommitsToMerge, mergeRequest, nextStepActions, withDirectGit, type NextStep, type NextStepAction } from "./nextStep";
import { MERGE_AND_ARCHIVE, offersMergeQueue, whileQueued, withMergeAndArchive, withMergeQueue } from "./mergeQueue";
import { useMergeQueue } from "./useMergeQueue";
import { renderPastSessionCodeBlock, renderSessionCodeBlock } from "./git/GitTaskCard";
import { keepFirstGitTask, liveGitCardReply, withNote } from "./git/sessionGitLogic";
import { SessionGitProvider } from "./git/SessionGit";
import { TaskMoveResults } from "./task/TaskMoveResults";
import { mergePressOf, TaskMovesProvider, useTaskMoves } from "./task/useTaskMoves";
import { useRefreshTick } from "../../workspace/projects/git/useRefreshTick";
import { usePlugin } from "../../../plugins/usePlugin";
import { requestOpenPull } from "../../../plugins/github-prs/openPull";
import { appendToMessage, quoteText, type ProjectEditorTab } from "../../../lib/contextRail";
import ColumnResizeHandle from "../../../components/ColumnResizeHandle";
import { useUi2 } from "../../../lib/ui2";
import ContextRail from "./rail/ContextRail";
import { RailProvider, useOptionalRail } from "./rail/RailContext";
import { PinnedPanels } from "./rail/RailPanel";
import { SaveMemoryDialog } from "./rail/SaveMemoryDialog";
import { ASSISTANT_REPLY_ATTR, SelectionMenu } from "./rail/SelectionMenu";
import { useDictation } from "../../../lib/dictation";
import { isAgentPrompt } from "./composerSend";
import { useOptionalTerminal } from "../../../components/terminal/TerminalContext";

/** How often the Next Step bar reads git again while it shows. */
const NEXT_STEP_REFRESH_MS = 15_000;

/**
 * One session, laid out like Claude Code: a slim title line, the
 * conversation, open permission requests, and the message box at the
 * bottom. A session that is not running can be resumed. Files dropped on
 * a running session are attached to the next message. A toggle in the
 * title line opens a right sidebar with the session's usage. Skills in
 * the message box runs one of the project's skills in the session. A
 * session in a known project shows the Context Rail under its title, and
 * text selected in a reply can be saved as a memory, quoted, or opened
 * in a new session.
 * Double-clicking the title renames the session.
 *
 * An orchestrator's run passes `aboveComposer`, which shows right above the
 * message box. `engineLinks` name and open the sessions that messages and
 * notices in the chat are about.
 */
export default function SessionPanel({
  session,
  agents,
  projectName,
  projectDirectory,
  taskProjectKey = session.project,
  orchestratorScope = null,
  onOpenProject,
  onShowInProject,
  view,
  loading,
  error,
  onDismissError,
  onSend,
  onCancel,
  onCompact,
  onAnswer,
  onAnswerQuestion,
  onAnswerSessionRequest,
  onSetMode,
  onSetChoice,
  onSwitchAgent,
  onResume,
  onRestartTurn,
  onSetPaused,
  onSetWorkType,
  onArchive,
  onRename,
  aboveComposer = null,
  engineLinks,
  onRunCommand,
  onOpenGitArea,
  onOpenServer,
  onOpenInNewSession,
  hasMergeQueue = true,
}: {
  session: SessionSummary;
  /** Every agent CLI and whether it can start, for the agent picker. */
  agents: AgentSetup[];
  projectName: string;
  /** The project's folder, or null when the session's project is not known.
   * The Context Rail shows only for a known project. */
  projectDirectory: string | null;
  /** The local_key of the session's project, whose tasks it can be linked to. An older session names its project by name. */
  taskProjectKey?: string;
  /** For an orchestrator run, the name of what the orchestrator works on.
   * A run works in Automatic's own folder and may cover several projects, so
   * this name stands in for the project's, Changes is hidden, and Skills
   * lists only the library. Null for any other session. */
  orchestratorScope?: string | null;
  /** Open the session's project in the project editor, at `tab` when given. */
  onOpenProject: (tab?: ProjectEditorTab) => void;
  /** Open the session's project in its Git area. Undefined hides the links to it. */
  onOpenGitArea?: () => void;
  /** Show a dev server in the project's Servers area. Undefined hides the links to it. */
  onOpenServer?: (serverId: string) => void;
  /** Open this session in its project's own Sessions area. Undefined hides
   * the button, as in a project's own area or for an unknown project. */
  onShowInProject?: () => void;
  view: SessionView;
  loading: boolean;
  error: string | null;
  /** Clear `error`. */
  onDismissError: () => void;
  /** Send a message with the absolute paths of its attached files.
   * `press` marks one of Automatic's own requests to merge.
   * Resolves true once it is sent, false when it failed. */
  onSend: (text: string, attachments: string[], press?: MergePress) => Promise<boolean>;
  /** Offer a reply's shell command in the terminal panel, which runs it only
   * when the user confirms. Resolves to why it was refused, or null.
   * Undefined hides the Run buttons. */
  onRunCommand?: (command: string) => Promise<string | null>;
  onCancel: () => void;
  /** Compact the conversation, from the sidebar's Usage section. */
  onCompact: () => void;
  onAnswer: (requestId: string, optionId: string) => void;
  /** The user answered a question. `answers` null: they skipped it. */
  onAnswerQuestion: (requestId: string, answers: Answers | null) => void;
  /** The user approved or declined a session the agent asked to start.
   * Rejects with why it could not start. */
  onAnswerSessionRequest: (shown: SessionRequest, answer: SessionRequestAnswerKind) => Promise<void>;
  /** The user picked a mode. The view changes once the agent confirms it. */
  onSetMode: (mode: PermissionMode) => void;
  /** The user picked a model or effort. The view changes once the agent
   * confirms it. */
  onSetChoice: (choice: ModelChoice) => void;
  /** The user picked another agent or plan. The view changes once it has started. */
  onSwitchAgent: (agent: AgentId, plan: string | null) => void;
  /** Settles once the resume has started or failed. */
  onResume: () => Promise<void>;
  /** Ask the agent to carry on with the turn Automatic stopped when it quit. */
  onRestartTurn: () => void;
  /** Pause the session (true), or ask a paused one to carry on (false).
   * Settles once that is done or has failed. Undefined hides both, as for
   * an orchestrator run. */
  onSetPaused?: (paused: boolean) => Promise<void>;
  /** Switch the session to the work type with this id, which sends its agent
   * the new instructions. Settles once that is done or has failed. Undefined
   * shows the type without a picker, as for an orchestrator run. */
  onSetWorkType?: (workType: string) => Promise<void>;
  /** Archive this session, from the Next Step bar. */
  onArchive: () => void;
  /** Give this session a new name. */
  onRename: (title: string) => void;
  /** Shown right above the message box, such as what an orchestrator waits on the user for. */
  aboveComposer?: ReactNode;
  /** Names and opens the sessions that messages and notices in the chat are about. */
  engineLinks?: EngineLinks;
  /** Open the new-session form with `text` as its message. Undefined hides
   * the item, as for a project that cannot take a new session. */
  onOpenInNewSession?: (text: string) => void;
  /** The session can join the project's merge queue. False for an
   * orchestrator run, which has no place in it. */
  hasMergeQueue?: boolean;
}) {
  const ui2 = useUi2();
  const { input, setInput, attachments, setAttachments, queued, setQueued, changeDraft, restore } = useSessionDraft(session.id);
  const dropZone = useRef<HTMLDivElement>(null);
  const [resuming, setResuming] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [verbosity, setVerbosity] = useState<Verbosity>(savedVerbosity);
  const [sidebarOpen, setSidebarOpen] = useState(savedDetailsSidebarOpen);
  const [sidebarWidth, setSidebarWidth] = useState(savedDetailsSidebarWidth);
  // The row the conversation and sidebar share, measured to clamp the sidebar.
  const layoutRef = useRef<HTMLDivElement>(null);
  const resizing = useRef(false);
  const [skillsOpen, setSkillsOpen] = useState(false);
  const [memoryText, setMemoryText] = useState<string | null>(null);
  const conversationRef = useRef<HTMLDivElement>(null);
  const { following, onScroll, onWheel, onKeyDown, follow, jumpToLatest, stopFollowing } = useFollowLatest(conversationRef);
  const running = session.running && !view.exited;
  // A session that moved project or switched agent has no CLI session yet;
  // Resume starts a new one, and the next message hands over.
  const canResume = Boolean(session.agentSessionId) || session.handoverPending === true;
  const dictation = useDictation({ value: input, onChange: setInput, enabled: running });
  const dotState = sessionDotState(session);
  const attach = (paths: string[]) => setAttachments((current) => addAttachments(current, paths));
  const dragOver = useFileDrop(dropZone, attach, running);
  const turnRunning = running && view.turnActive;
  // The last change in this session's events, else the saved record's.
  const mode = view.mode ?? session.permissionMode ?? DEFAULT_MODE;
  const choice = view.choice ?? { model: session.model ?? null, effort: session.effort ?? null };
  // The model the CLI reported at start is its default only when the
  // session started without a chosen model.
  const reportedModel = view.choice === null && !session.model ? view.model : null;
  // The model the footer shows: the chosen one, else the CLI's default.
  const selectedModel = choice.model ?? reportedModel;
  // A new chat in this project shows it before its own session starts.
  useEffect(() => {
    if (reportedModel) saveLastDefaultModel(session.project, view.agent ?? session.agent, reportedModel);
  }, [reportedModel, session.project, view.agent, session.agent]);
  // The last switch in this session's events, else the saved record's.
  const agent = view.agent ?? session.agent;
  const plan = view.agent !== null ? (view.agentPlan ?? null) : (session.plan ?? null);
  const models = useAgentModels(agent, plan);
  const startLayers = useSessionStartLayers();
  // A switch waits for the agent: no turn, and nothing waiting on the user.
  const canSwitchAgent = running && !view.turnActive && view.permissions.length === 0 && view.questions.length === 0;
  // The current agent, and the others that can start and are turned on in
  // Settings > Coding agents.
  const agentOptions = agentChoices(
    agents,
    (a) => (a.agent === agent && a.plan === plan) || (a.enabled && canStartWith(a)),
    providerLabel,
  );

  const pickAgent = async (next: AgentId, nextPlan: string | null) => {
    if (next === agent && nextPlan === plan) return;
    if (hasConversation(view) && !(await confirmContextResend("agent"))) return;
    onSwitchAgent(next, nextPlan);
  };

  // A new model must read the whole conversation again, so ask first.
  // An effort change keeps the model's cache. A new model starts at the
  // effort it last used in this project, else the new session defaults' one.
  const pickChoice = async (picked: ModelChoice) => {
    const next =
      picked.model === choice.model
        ? picked
        : choiceForModel(session.project, agent, picked.model, models, startLayers);
    if (next.model !== choice.model && hasConversation(view) && !(await confirmContextResend("model"))) return;
    onSetChoice(next);
  };

  const toggleSidebar = () => {
    const next = !sidebarOpen;
    setSidebarOpen(next);
    saveDetailsSidebarOpen(next);
  };

  const openSidebar = () => {
    setSidebarOpen(true);
    saveDetailsSidebarOpen(true);
  };

  /** Add text to the message box for the user to review. Nothing is sent. */
  const insert = (text: string) => setInput((current) => appendToMessage(current, text));
  const hasRail = projectDirectory !== null;

  // The terminal panel's "Send to chat" fills this message box while the
  // session can take messages. A message box that cannot send is no target.
  const registerChatTarget = useOptionalTerminal()?.registerChatTarget;
  const chatLabel = session.title ?? "New session";
  useEffect(() => {
    if (!registerChatTarget || !running) return;
    return registerChatTarget({
      label: chatLabel,
      insert: (text) => setInput((current) => appendToMessage(current, text)),
    });
  }, [chatLabel, registerChatTarget, running]);

  // A message sent while a turn runs, to an agent that would stop the turn
  // for it (Cursor). It goes when the turn ends, or now if the user says so.
  const holding = holdsMessage(agent, turnRunning);

  /** Send `message` to the agent. A failed one comes back to the message box. */
  const deliver = (message: QueuedMessage) => {
    void onSend(message.text, message.attachments).then((sent) => {
      if (!sent) restore(message);
    });
  };

  /** Move the held message back into the message box, to change or drop it. */
  const editQueued = () => {
    if (!queued) return;
    restore(queued);
    setQueued(null);
  };

  /** Send the held message now. Cursor stops the running turn for it. */
  const sendQueuedNow = () => {
    if (!queued) return;
    setQueued(null);
    jumpToLatest();
    deliver(queued);
  };

  const pickVerbosity = (next: Verbosity) => {
    setVerbosity(next);
    saveVerbosity(next);
  };

  /** Send `message`, the text typed so far unless given. */
  const send = (message: string = input) => {
    const text = message.trim();
    const files = attachments.map((a) => a.path);
    // Attached files alone make a message.
    if (!text && files.length === 0) return;
    setInput("");
    // Only a prompt waits: a `!` command or `/compact` acts at once.
    if (holding && isAgentPrompt(text, files.length)) {
      // Held until the turn ends. The files go with it.
      setQueued((current) => queueMessage(current, text, files));
      setAttachments((current) => current.filter((a) => !files.includes(a.path)));
      return;
    }
    // The user wants to see the reply to what they sent.
    jumpToLatest();
    // The files stay attached until the message is sent, and a message
    // that fails comes back, so a refused file can be removed and the
    // rest sent again.
    void onSend(text, files).then((sent) => {
      changeDraft((current) =>
        sent
          ? { ...current, files: current.files.filter((path) => !files.includes(path)) }
          : { ...current, text: current.text === "" ? text : current.text },
      );
    });
  };

  // A skill starts new work, so it waits for the turn. A message can join
  // the running turn when the agent takes one.
  const canStartTurn = running && !view.turnActive;
  const canSteer = turnRunning && STEERS_MID_TURN[agent];
  const canSend = canStartTurn || canSteer || holding;

  // A pause from the session list reaches this panel only as the pause
  // message. A message held at that point would end the pause, so it goes
  // back to the box. One the user holds after that is their own choice.
  const seenPaused = useRef(view.paused);
  const justPaused = view.paused && !seenPaused.current;
  useEffect(() => {
    if (justPaused) editQueued();
    seenPaused.current = view.paused;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view.paused]);

  // The held message goes once the turn has ended.
  const toSend = justPaused ? null : queuedToSend(queued, canStartTurn);
  useEffect(() => {
    if (!toSend) return;
    setQueued(null);
    jumpToLatest();
    deliver(toSend);
    // `deliver` and `jumpToLatest` change each render; the message is what matters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [toSend]);
  // A session that ended keeps nothing waiting: the text goes back to the box.
  useEffect(() => {
    if (!running && queued) editQueued();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [running]);
  const usageSupport = usageSupportFor(agent);
  const compactable = canStartTurn && usageSupport.compacts;

  // The Next Step bar: read from git each time a turn ends with nothing
  // waiting on the user. Closing it hides it until the next turn. A
  // background subagent is still changing the work, so the bar waits for it:
  // its buttons could delete the subagent's worktree or archive the chat.
  // A background task the agent may be waiting for holds the bar the same
  // way: the agent starts a turn by itself when it ends. A server it left
  // running does not.
  const [nextStepHidden, setNextStepHidden] = useState(false);
  const subagentsRunning = runningSubagents(view.entries);
  // The saved record says whether the session is paused: a hold ends a pause
  // without a word in the transcript.
  const paused = isPaused(session);
  const [settingPause, setSettingPause] = useState(false);
  const setPaused = (next: boolean) => {
    if (!onSetPaused || settingPause) return;
    // A message that waits for the turn would end the pause, so it goes back to the box.
    if (next) editQueued();
    jumpToLatest();
    setSettingPause(true);
    void onSetPaused(next).finally(() => setSettingPause(false));
  };
  const [settingWorkType, setSettingWorkType] = useState(false);
  const pickWorkType = (workType: string) => {
    if (!onSetWorkType || settingWorkType) return;
    jumpToLatest();
    setSettingWorkType(true);
    void onSetWorkType(workType).finally(() => setSettingWorkType(false));
  };
  // The switch is a message: it would end a pause, and stop a Cursor turn.
  const workTypeBlocked = !running
    ? "Resume the session to change its work type."
    : session.paused
      ? "The session is paused. Restart it to change its work type."
      : !canStartTurn && !canSteer
        ? "You can change the work type when the agent finishes its turn."
        : null;
  const canSetWorkType = workTypeBlocked === null && !settingWorkType;
  const hasWork = turnRunning || (running && (subagentsRunning.length > 0 || session.backgroundTasks > 0 || session.retryPending === true));
  const pausable = onSetPaused !== undefined && hasWork && !session.paused && !session.onHold && !settingPause;
  const nextStepWanted =
    canStartTurn &&
    !session.paused &&
    !loading &&
    view.permissions.length === 0 &&
    view.questions.length === 0 &&
    subagentsRunning.length === 0 &&
    awaitedTasks(session) === 0 &&
    hasConversation(view);
  useEffect(() => {
    if (turnRunning) setNextStepHidden(false);
  }, [turnRunning]);

  // The sidebar lists the session's subagents, so a session opened while one
  // runs shows it. Finished subagents alone do not open it. The panel mounts per session, so this checks once per switch,
  // after the transcript loads. It leaves the saved preference alone.
  const checkedSubagents = useRef(false);
  useEffect(() => {
    if (loading || checkedSubagents.current) return;
    checkedSubagents.current = true;
    if (subagentsRunning.length > 0) setSidebarOpen(true);
  }, [loading, subagentsRunning.length]);
  // With the Git plugin on, Commit and Merge open Automatic's own commit
  // box and merge preview, and each git action reads the step again.
  const directGit = usePlugin("git") && hasRail;
  const [gitVersion, setGitVersion] = useState(0);
  const gitChanged = useCallback(() => setGitVersion((v) => v + 1), []);
  // The chat records each git result, whichever way it ran. The merge queue
  // can finish before this panel ever sees the session in it.
  const gitResults = useMemo(
    () => view.entries.filter((e) => e.kind === "notice" && (e.topic === "git" || e.topic === "gitStopped")).length,
    [view.entries],
  );
  // A merge made in a terminal or another chat records nothing here.
  const gitTick = useRefreshTick(NEXT_STEP_REFRESH_MS, nextStepWanted && !nextStepHidden);
  const nextStep = useNextStep(session.id, nextStepWanted, `${gitVersion}:${gitResults}:${gitTick}`);
  const stepActions = nextStep && nextStepWanted && !nextStepHidden ? nextStepActions(nextStep) : null;
  // A session over several repositories in the project folder has no branch
  // of its own, so neither the merge preview nor the queue can merge it.
  const ownBranch = sessionBranch(session);
  const canMerge = ownBranch !== null || !session.repositories?.length;
  const stepInGitFolder = nextStep !== null && directGitApplies(nextStep, ownBranch !== null);
  // Read whatever the session does and whatever the Git plugin
  // says now: the queue merges in the background, so a session queued
  // before must show its place and be able to leave.
  const mergeQueue = useMergeQueue(session.project, session.id, hasRail && hasMergeQueue && canMerge, gitChanged);
  const directActions = stepActions && stepInGitFolder && directGit ? withDirectGit(stepActions, canMerge) : stepActions;
  const offerQueue = nextStep !== null && offersMergeQueue(nextStep.state, stepInGitFolder && directGit && canMerge);
  const mergeActions = directActions !== null && mergeQueue.known ? withMergeAndArchive(directActions) : directActions;
  const nextActions =
    mergeActions === null
      ? null
      : mergeQueue.place !== null
        ? whileQueued(mergeActions, mergeQueue.place)
        : mergeQueue.known && offerQueue
          ? withMergeQueue(mergeActions, savedQueueArchive(session.project))
          : mergeActions;
  // The files from before the session, kept from the last read for the
  // rail's commit box, which shows between turns too.
  const [beforeSession, setBeforeSession] = useState<readonly string[] | null>(null);
  const [mainBranch, setMainBranch] = useState<string | null>(null);
  // The last step read, for the rail's and the chat cards' Commit, which
  // asks the agent in the same words as the bar.
  const [lastStep, setLastStep] = useState<NextStep | null>(null);
  useEffect(() => {
    if (nextStep === null || !stepInGitFolder) return;
    setBeforeSession(nextStep.beforeSessionFiles);
    setMainBranch(nextStep.mainBranch);
    setLastStep(nextStep);
  }, [nextStep, stepInGitFolder]);
  // A session in the project folder lists the repositories it changed, once
  // that is known. One in its own folder of worktrees lists them all.
  const gitRepositories = useMemo(() => {
    const steps = lastStep?.repositories ?? [];
    const names = repositoryNames({ repositories: session.repositories });
    const shown = ownBranch === null && steps.length > 0 ? names.filter((name) => steps.some((s) => s.name === name)) : names;
    return shown.map((name) => {
      const step = steps.find((s) => s.name === name);
      return { name, beforeSession: beforeSessionIn(lastStep, name), uncommitted: step?.uncommittedFiles ?? 0 };
    });
  }, [session.repositories, ownBranch, lastStep]);
  // The box that moves the session's task, and what came of earlier changes.
  // The queue keeps the tick it got, so a queued session shows no box.
  const tasksPlugin = usePlugin("tasks");
  const knownStep = nextStep ?? lastStep;
  const mergeable = knownStep !== null && hasCommitsToMerge(knownStep) && mergeQueue.place === null;
  const taskMoves = useTaskMoves({
    sessionId: session.id,
    projectKey: taskProjectKey,
    link: session.taskLink ?? null,
    enabled: tasksPlugin && hasRail && orchestratorScope === null,
    mergeable,
    version: knownStep === null ? "" : `${gitVersion} ${knownStep.state} ${knownStep.head} ${knownStep.aheadOfMain} ${knownStep.uncommittedFiles}`,
  });
  const mergePress = useRef<MergePress | undefined>(undefined);
  mergePress.current = mergePressOf(taskMoves);
  /** Send `message` by itself. `press` marks a request to merge, and a message without one has no mark at all. */
  const sendAlone = (message: string, press?: MergePress) => {
    jumpToLatest();
    void (press === undefined ? onSend(message, []) : onSend(message, [], press));
  };
  // Kept in a ref so askCommit changes only with the step and canSend,
  // which keeps the git context, and every git card, from changing each render.
  const sendRequest = useRef(sendAlone);
  sendRequest.current = sendAlone;
  const askCommit = useMemo(
    () => (lastStep !== null && canSend ? () => sendRequest.current(commitRequest(lastStep).message) : null),
    [lastStep, canSend],
  );
  const askMerge = useMemo(
    () =>
      lastStep !== null && canSend
        ? (note: string | null) => sendRequest.current(withNote(mergeRequest(lastStep).message, note), mergePress.current)
        : null,
    [lastStep, canSend],
  );

  // New content shows only while the user is at the bottom, so reading
  // earlier text is not pulled away. The Next Step bar counts: its git read
  // settles after the turn's end has scrolled, so it would land out of view.
  useEffect(() => {
    follow();
  }, [follow, view.entries, view.permissions, view.questions, view.sessionRequests, view.moveRequest, view.workTypeRequest, view.serverStarts, view.turnActive, nextStep, taskMoves?.moves]);
  // An error answers something the user did, and shows below the last
  // message. Out of view, their click would seem to do nothing, so it is
  // shown even when they were reading earlier text.
  useEffect(() => {
    if (error) jumpToLatest();
  }, [error, jumpToLatest]);
  // The bar's commit box and merge preview load after they open, and a git
  // result shows after its action ends. None of that changes the transcript,
  // so the bar's own size changes keep the view at the bottom. Only the bar
  // is watched: a block expanded in the transcript must not pull the view down.
  const barObserver = useRef<ResizeObserver | null>(null);
  const nextStepRef = useCallback(
    (el: HTMLDivElement | null) => {
      barObserver.current?.disconnect();
      barObserver.current = null;
      if (!el || typeof ResizeObserver === "undefined") return;
      barObserver.current = new ResizeObserver(() => follow());
      barObserver.current.observe(el);
    },
    [follow],
  );
  // Offered only between turns, as the bar's own requests are. A session that
  // is paused or in a turn shows its place in the queue without it.
  const fixQueue = nextStepWanted ? (message: string) => sendRequest.current(message) : null;
  const runNextStep = (action: NextStepAction) => {
    switch (action.kind) {
      case "send":
        // Sent on its own: what the user typed or attached stays in the box.
        sendAlone(action.message, asksToMerge(action) ? mergePress.current : undefined);
        return;
      case "archive":
        onArchive();
        return;
      case "archiveWhenDone":
        if (!mergeQueue.busy) mergeQueue.archiveWhenDone();
        return;
      case "mergeQueue":
        if (mergeQueue.busy) return;
        // The saved choice is the queue button's own default.
        if (action.id !== MERGE_AND_ARCHIVE.id) saveQueueArchive(session.project, action.archiveAfter);
        mergeQueue.add(action.archiveAfter, taskMoves?.box?.moveTask);
        return;
      case "commitBox":
      case "mergePreview":
        // The bar opens its own commit box or merge preview below itself.
        // The user asked to see it, so the view follows again.
        jumpToLatest();
        return;
    }
  };
  const runSkill = (message: string) => {
    setSkillsOpen(false);
    send(message);
  };

  const last = view.entries[view.entries.length - 1];
  // Shown whatever the last entry is: `/compact` adds none of its own, so
  // the last one is usually the reply before it.
  const compacting = turnRunning && view.compacting;
  // Claude Code shows that the agent is busy until its reply starts.
  const working =
    turnRunning && !compacting && view.permissions.length === 0 && view.questions.length === 0 && last?.kind !== "assistant";

  const panel = (
    <div ref={layoutRef} className="flex-1 flex min-w-0">
      <div ref={dropZone} className="relative flex-1 flex flex-col min-w-0">
        <DropOverlay active={dragOver} />
        {/* ── Title line. In UI 2.0 it also holds the rail, whose panels open under it. ── */}
        <div
          data-rail-row={ui2 ? true : undefined}
          className="px-5 py-2 flex items-center gap-2 shrink-0 text-[13px] ui2:relative ui2:h-11 ui2:gap-1.5 ui2:border-b ui2:border-line ui2:py-0 ui2:pr-3"
        >
          {running && dotState !== null && (
            <span className="text-[10px]">
              <SessionDot state={dotState} />
            </span>
          )}
          {renaming ? (
            <SessionTitleInput
              title={session.title}
              className="max-w-md ui2:min-w-24 ui2:max-w-[50%]"
              onSave={onRename}
              onDone={() => setRenaming(false)}
            />
          ) : (
            <span
              onDoubleClick={() => setRenaming(true)}
              title="Double-click to rename"
              // The title takes up to half the row and keeps at least 96px. The branch gives up its space first. The rail gets the rest, and always has room for its menu button.
              className="truncate font-medium text-text-base cursor-text ui2:min-w-24 ui2:max-w-[50%]"
            >
              {session.title ?? "New session"}
            </span>
          )}
          {ownBranch !== null && <WorktreeLabel branch={ownBranch} folder={session.folder} />}
          {ui2 && hasRail && <ContextRail />}
          <div className="ml-auto shrink-0 flex items-center gap-1">
            {!running && canResume && (
              <button
                onClick={() => {
                  setResuming(true);
                  void onResume().finally(() => setResuming(false));
                }}
                disabled={resuming}
                className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40"
              >
                {resuming ? <Loader2 size={11} className="animate-spin" /> : <Play size={11} />}
                Resume
              </button>
            )}
            {onShowInProject && (
              <button
                type="button"
                onClick={onShowInProject}
                aria-label={`Show in ${projectName}`}
                title={`Show in ${projectName}`}
                className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted transition-colors hover:bg-surface-hover hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
              >
                <FolderInput size={14} />
              </button>
            )}
            <button
              type="button"
              onClick={toggleSidebar}
              aria-pressed={sidebarOpen}
              aria-label={sidebarOpen ? "Hide session details" : "Show session details"}
              title={sidebarOpen ? "Hide session details" : "Show session details"}
              className={`flex items-center justify-center w-[26px] h-[26px] rounded-md transition-colors hover:bg-surface-hover hover:text-text-base ${
                sidebarOpen ? "text-text-base ui2:bg-selected" : "text-text-muted ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
              }`}
            >
              <PanelRight size={14} />
            </button>
          </div>
        </div>
        {!ui2 && hasRail && <ContextRail />}

        {/* ── Conversation ── */}
        {/* The app body is select-none, so the conversation opts back in. */}
        <div className="relative flex-1 min-h-0 flex flex-col">
          <div
            ref={conversationRef}
            onScroll={onScroll}
            onWheel={onWheel}
            onKeyDown={onKeyDown}
            className="flex-1 overflow-y-auto custom-scrollbar select-text">
            <div className="max-w-[760px] mx-auto px-6 py-4 space-y-4">
              {loading && (
                <p className="flex items-center gap-2 text-[12px] text-text-muted">
                  <Loader2 size={12} className="animate-spin" />
                  Loading the conversation
                </p>
              )}
              {/* Keys stay the full-list index, so changing the verbosity keeps
                  each open or closed block with its own entry. Hidden entries
                  are left out before grouping, so they do not split a run of
                  subagents. */}
              <TranscriptEntries
                sessionId={session.id}
                entries={view.entries}
                verbosity={verbosity}
                engineLinks={engineLinks}
                onRunCommand={onRunCommand}
                liveGitCard={nextActions === null && awaitedTasks(session) === 0}
                requests={{
                  permissions: view.permissions,
                  questions: view.questions,
                  onAnswer,
                  onAnswerQuestion,
                }}
              />
              {view.permissions.map((permission) => (
                <PermissionCard
                  key={permission.requestId}
                  permission={permission}
                  asker={requestAskerLabel(view.entries, permission)}
                  onAnswer={(optionId) => onAnswer(permission.requestId, optionId)}
                />
              ))}
              {view.questions.map((pending) => (
                <QuestionCard
                  key={pending.requestId}
                  pending={pending}
                  asker={requestAskerLabel(view.entries, pending)}
                  summary={planSummaryFor(view.entries, pending)}
                  onAnswer={(answers) => onAnswerQuestion(pending.requestId, answers)}
                />
              ))}
              {view.sessionRequests.map((pending) => (
                <SessionRequestCard
                  key={pending.request.requestId}
                  pending={pending}
                  links={engineLinks}
                  onAnswer={(answer) => onAnswerSessionRequest(pending.request, answer)}
                />
              ))}
              {view.moveRequest && (
                <MoveRequestCard
                  key={view.moveRequest.requestId}
                  sessionId={session.id}
                  request={view.moveRequest}
                  mode={mode}
                  working={view.turnActive}
                />
              )}
              {view.workTypeRequest && (
                <WorkTypeRequestCard
                  key={view.workTypeRequest.requestId}
                  sessionId={session.id}
                  request={view.workTypeRequest}
                  blocked={workTypeBlocked}
                />
              )}
              {view.serverStarts.map((request) => (
                <ServerStartCard key={request.requestId} sessionId={session.id} request={request} />
              ))}
              {compacting && (
                <p className="flex items-center gap-2 text-[13px] text-text-muted">
                  <Loader2 size={13} className="animate-spin" />
                  Compacting the conversation
                </p>
              )}
              {working && (
                <p className="flex items-center gap-2 text-[13px] text-text-muted">
                  <Loader2 size={13} className="animate-spin" />
                  Working
                </p>
              )}
              {canStartTurn && <BackgroundTasks session={session} />}
              <TaskMoveResults />
              {nextStep && nextActions && (
                <div ref={nextStepRef}>
                  <NextStepBar
                    key={session.project}
                    project={session.project}
                    step={nextStep}
                    actions={nextActions}
                    sessionFolder={session.folder}
                    mergeQueue={mergeQueue}
                    onFixQueue={fixQueue}
                    onRun={runNextStep}
                    onOpenSidebar={openSidebar}
                    onClose={() => setNextStepHidden(true)}
                  />
                </div>
              )}
              {!(nextStep && nextActions) && mergeQueue.place !== null && <MergeQueueCard queue={mergeQueue} onFix={fixQueue} />}
              {error && (
                <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger">
                  <AlertCircle size={14} className="mt-0.5 shrink-0" />
                  <span className="min-w-0 flex-1 break-words">{error}</span>
                  <DismissButton onClick={onDismissError} />
                </div>
              )}
            </div>
          </div>
          {!following && (
            <button
              type="button"
              onClick={jumpToLatest}
              className="absolute bottom-3 left-1/2 -translate-x-1/2 flex items-center gap-1.5 px-3 py-1 rounded-full border border-border-strong/40 bg-bg-input text-[12px] text-text-muted hover:text-text-base shadow-sm transition-colors"
            >
              <ArrowDown size={12} />
              Jump to latest
            </button>
          )}
        </div>

        {/* ── Message box ── */}
        <div className="px-6 pb-5 pt-1 shrink-0">
          <div className="max-w-[760px] mx-auto">
            {aboveComposer}
            {paused && onSetPaused && (
              <div
                role="status"
                aria-label="Session paused"
                className="mb-2 flex items-center gap-3 rounded-md border border-border-strong/40 bg-bg-input px-3 py-2 text-[12px] text-text-muted"
              >
                <span className="flex-1">
                  {turnRunning || subagentsRunning.length > 0
                    ? "Pausing. The agent finishes its current step first."
                    : "Paused. Restart to carry on, or send a message."}
                </span>
                <button
                  type="button"
                  onClick={() => setPaused(false)}
                  disabled={settingPause}
                  className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40"
                >
                  <Play size={11} />
                  Restart
                </button>
              </div>
            )}
            {running && !session.paused && view.interruptedTurn && !view.turnActive && (
              <div className="mb-2 flex items-center gap-3 rounded-md border border-border-strong/40 bg-bg-input px-3 py-2 text-[12px] text-text-muted">
                <span className="flex-1">The agent's last turn stopped when Automatic restarted.</span>
                <button
                  type="button"
                  onClick={onRestartTurn}
                  className="flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] bg-brand hover:bg-brand-hover text-white transition-colors"
                >
                  <RotateCcw size={11} />
                  Restart turn
                </button>
              </div>
            )}
            {queued && (
              <div
                role="status"
                aria-label="Message waiting"
                className="mb-2 flex items-start gap-3 rounded-md border border-border-strong/40 bg-bg-input px-3 py-2 text-[12px] text-text-muted"
              >
                <span className="flex-1 min-w-0">
                  <span className="block text-text-base">
                    Your message waits until the agent finishes.
                    {queued.attachments.length > 0 &&
                      ` ${queued.attachments.length} file${queued.attachments.length === 1 ? "" : "s"} attached.`}
                  </span>
                  <span className="block truncate">{queued.text}</span>
                </span>
                <button
                  type="button"
                  onClick={editQueued}
                  className="shrink-0 px-2.5 py-1 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover transition-colors"
                >
                  Edit
                </button>
                <button
                  type="button"
                  onClick={sendQueuedNow}
                  title="Stops what the agent is doing and sends your message"
                  className="shrink-0 px-2.5 py-1 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors"
                >
                  Send now
                </button>
              </div>
            )}
            {running && <UsageBars usage={view.usage} selectedModel={selectedModel} />}
            <Composer
              value={input}
              onChange={setInput}
              onSubmit={() => send()}
              disabled={!running}
              canSend={canSend}
              attachments={attachments}
              onAttach={running ? attach : undefined}
              onRemoveAttachment={(path) => setAttachments((current) => current.filter((a) => a.path !== path))}
              onSkills={running ? () => setSkillsOpen(true) : undefined}
              onDictate={running && dictation.available ? dictation.toggle : undefined}
              dictating={dictation.listening}
              dictationNotice={dictation.notice}
              onDismissDictationNotice={dictation.dismissNotice}
              onStop={turnRunning ? onCancel : undefined}
              onPause={pausable ? () => setPaused(true) : undefined}
              placeholder={
                canSteer
                  ? "Add to what the agent is doing"
                  : holding
                    ? "Your message waits until the agent finishes"
                  : running
                    ? "Reply to the agent"
                    : canResume
                      ? "This session has ended. Resume it to continue."
                      : "This session has ended."
              }
              left={
                <>
                  <FooterLabel icon={<Folder size={13} className="shrink-0" />}>{orchestratorScope ?? projectName}</FooterLabel>
                  {onSetWorkType && (
                    <WorkTypeSelect name={session.workType?.name ?? null} onChange={pickWorkType} disabled={!canSetWorkType} />
                  )}
                  {!onSetWorkType && session.workType && (
                    <FooterLabel icon={<Briefcase size={13} className="shrink-0" />} title={`Work type: ${session.workType.name}`}>
                      {session.workType.name}
                    </FooterLabel>
                  )}
                </>
              }
              right={
                <>
                  <VerbositySelect value={verbosity} onChange={pickVerbosity} />
                  <ModeSelect
                    agent={agent}
                    value={mode}
                    onChange={onSetMode}
                    disabled={!running}
                    confirmed={session.permissionMode === "allowAll"}
                  />
                  <ModelPicker
                    agents={agentOptions}
                    agent={agent}
                    plan={plan}
                    onAgentChange={(next, nextPlan) => void pickAgent(next, nextPlan)}
                    agentDisabled={!canSwitchAgent}
                    models={models}
                    value={choice}
                    onChange={(next) => void pickChoice(next)}
                    disabled={!running}
                    reportedModel={reportedModel}
                  />
                </>
              }
            />
          </div>
        </div>
        <SelectionMenu
          container={dropZone}
          conversation={conversationRef}
          onSave={hasRail ? setMemoryText : null}
          onQuote={(text) => insert(quoteText(text))}
          onNewSession={onOpenInNewSession ?? null}
        />
      </div>
      {sidebarOpen && (
        <ColumnResizeHandle
          label="Resize the session details"
          width={sidebarWidth}
          grows="left"
          clamp={(width) => clampDetailsSidebarWidth(width, layoutRef.current?.clientWidth ?? Infinity)}
          onChange={(width) => {
            setSidebarWidth(width);
            // A drag saves once, when it ends. A key press saves at once.
            if (!resizing.current) saveDetailsSidebarWidth(width);
          }}
          onDragChange={(dragging) => {
            resizing.current = dragging;
            if (!dragging) saveDetailsSidebarWidth(sidebarWidth);
          }}
        />
      )}
      {sidebarOpen && (
        <SessionSidebar
          width={sidebarWidth}
          usage={{
            usage: view.usage,
            selectedModel,
            running,
            onCompact: compactable ? onCompact : undefined,
            support: usageSupport,
          }}
          changes={orchestratorScope === null ? { sessionId: session.id, projectKey: session.project, agent: session.agent, repositories: session.repositories, turnActive: turnRunning } : null}
          subagents={sidebarSubagents(view.entries)}
          onShowSubagent={(id) => {
            if (conversationRef.current && revealSubagent(conversationRef.current, id)) stopFollowing();
          }}
        >
          <PinnedPanels />
        </SessionSidebar>
      )}
      {memoryText !== null && <SaveMemoryDialog text={memoryText} onClose={() => setMemoryText(null)} />}
      {skillsOpen && (
        <SkillsModal
          project={orchestratorScope === null ? session.project : null}
          projectName={projectName}
          agent={agent}
          args={input}
          onArgsChange={setInput}
          canRun={canStartTurn}
          blockedReason={
            running ? "Wait for the agent to finish its turn, then run a skill." : "This session has ended."
          }
          onRun={runSkill}
          onClose={() => setSkillsOpen(false)}
        />
      )}
    </div>
  );

  // The provider stays mounted whether or not the project is known yet, so
  // a late project load does not remount the session panel.
  return (
    <RailProvider
      sessionId={session.id}
      projectKey={session.project}
      agent={session.agent}
      directory={projectDirectory}
      worktree={ownBranch !== null ? { branch: ownBranch, folder: session.folder } : null}
      task={
        // The engine refuses a link for an orchestrator's run.
        orchestratorScope === null
          ? { projectKey: taskProjectKey, projectName, sessionTitle: session.title ?? "New session", link: session.taskLink ?? null }
          : undefined
      }
      repositories={session.repositories}
      turnActive={turnRunning}
      running={running}
      changesOn={orchestratorScope === null}
      usage={view.usage}
      selectedModel={selectedModel}
      compact={compactable ? onCompact : undefined}
      usageSupport={usageSupport}
      insert={insert}
      attach={attach}
      openProject={onOpenProject}
      openServer={onOpenServer}
      openSkills={() => setSkillsOpen(true)}
      onPinned={openSidebar}
    >
      <TaskMovesProvider value={taskMoves}>
        <SessionGitProvider
          enabled={directGit}
          projectKey={session.project}
          sessionId={session.id}
          repositories={gitRepositories}
          inSet={ownBranch !== null}
          turnActive={turnRunning}
          beforeSession={beforeSession}
          mainBranch={mainBranch}
          openGitArea={onOpenGitArea}
          askCommit={askCommit}
          askMerge={askMerge}
          onChanged={gitChanged}
        >
          {panel}
        </SessionGitProvider>
      </TaskMovesProvider>
    </RailProvider>
  );
}

/**
 * The worktree branch in the title line. Hidden while the rail's Git chip
 * shows it, and shown again when that chip is turned off, when the rail
 * cannot read the project, or when the chip moved into the rail's menu. In
 * UI 2.0 the menu is enough, because this line has no room for both.
 */
function WorktreeLabel({ branch, folder }: { branch: string; folder: string }) {
  const rail = useOptionalRail();
  if (rail?.gitInRail) return null;
  return (
    <span className="flex items-center gap-1 min-w-0 shrink text-[11px] text-text-muted font-mono ui2:min-w-3 ui2:max-w-[30%] ui2:shrink-[3] ui2:overflow-hidden" title={`Worktree: ${folder}`}>
      <GitBranch size={11} className="shrink-0" />
      <span className="truncate">{branch}</span>
    </span>
  );
}

/**
 * The session's open requests and how to answer them, so a subagent's own
 * requests can be answered inside its row as well as below the chat.
 */
interface OpenRequests {
  permissions: PendingPermission[];
  questions: PendingQuestion[];
  onAnswer: (requestId: string, optionId: string) => void;
  onAnswerQuestion: (requestId: string, answers: Answers | null) => void;
}

/**
 * The conversation's entries at `verbosity`, with runs of subagents grouped.
 * File chips in replies and subagent reports open the session's files.
 * Each subagent row opens to its own transcript, and to the open
 * `requests` it raised. Only the newest reply's git card keeps its
 * buttons, and only while `liveGitCard` is true. Every other git card is a
 * one-line note. Pass false while the Next Step bar shows, so the card
 * does not repeat the bar's buttons.
 */
export function TranscriptEntries({ sessionId, entries, verbosity, engineLinks, onRunCommand, requests, liveGitCard = true }: {
  sessionId: string;
  entries: TranscriptEntry[];
  verbosity: Verbosity;
  engineLinks?: EngineLinks;
  onRunCommand?: (command: string) => Promise<string | null>;
  requests?: OpenRequests;
  liveGitCard?: boolean;
}) {
  // The parent passes new closures on every render. Stable ones let the
  // memoised entries skip a render when only another entry changed, such
  // as a subagent's streamed text.
  const runCommand = useLatestCallback((command: string) => onRunCommand?.(command) ?? Promise.resolve(null));
  const answer = useLatestCallback((requestId: string, optionId: string) => requests?.onAnswer(requestId, optionId));
  const answerQuestion = useLatestCallback((requestId: string, answers: Answers | null) =>
    requests?.onAnswerQuestion(requestId, answers),
  );
  const permissions = requests?.permissions;
  const questions = requests?.questions;
  const stableRequests = useMemo<OpenRequests | undefined>(
    () =>
      permissions === undefined || questions === undefined
        ? undefined
        : { permissions, questions, onAnswer: answer, onAnswerQuestion: answerQuestion },
    [permissions, questions, answer, answerQuestion],
  );
  return (
    <SessionFileRefActions sessionId={sessionId}>
      <EntryList
        entries={entries}
        verbosity={verbosity}
        engineLinks={engineLinks}
        onRunCommand={onRunCommand === undefined ? undefined : runCommand}
        requests={stableRequests}
        liveGitCard={liveGitCard}
      />
    </SessionFileRefActions>
  );
}

/**
 * A function with one identity for the component's life that calls the
 * latest `fn`. Only for handlers called after render, such as on a click.
 */
function useLatestCallback<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  const latest = useRef(fn);
  useLayoutEffect(() => {
    latest.current = fn;
  });
  return useCallback((...args: A) => latest.current(...args), []);
}


/**
 * The entries of one transcript: the main one, or a subagent's own. When
 * `liveGitCard`, the git card in the list's last reply keeps its buttons.
 */
function EntryList({ entries, verbosity, engineLinks, onRunCommand, requests, liveGitCard }: {
  entries: TranscriptEntry[];
  verbosity: Verbosity;
  engineLinks?: EngineLinks;
  onRunCommand?: (command: string) => Promise<string | null>;
  requests?: OpenRequests;
  liveGitCard: boolean;
}) {
  const waiting = useMemo(
    () =>
      new Set(
        [...(requests?.permissions ?? []), ...(requests?.questions ?? [])].flatMap((r) =>
          r.subagentId === undefined ? [] : [r.subagentId],
        ),
      ),
    [requests],
  );
  const renderDetail = useCallback(
    (subagent: SubagentEntry) => (
      <SubagentDetail
        subagent={subagent}
        verbosity={verbosity}
        onRunCommand={onRunCommand}
        requests={requests}
        liveGitCard={liveGitCard}
      />
    ),
    [verbosity, onRunCommand, requests, liveGitCard],
  );
  const lastReply = liveGitCard ? liveGitCardReply(entries) : -1;
  return (
    <>
      {groupSubagents(
        entries
          .map((entry, index) => ({ entry, index }))
          .filter(({ entry }) => isEntryVisible(entry, verbosity)),
      ).map((item) =>
        item.kind === "approvals" ? (
          <details key={item.key} className="group text-[12px] text-text-muted">
            <summary className="flex items-center gap-1.5 cursor-pointer select-none hover:text-text-base">
              <ChevronRight size={12} className="transition-transform group-open:rotate-90" />
              {item.actions.length} {item.actions.length === 1 ? "action" : "actions"} allowed without asking
            </summary>
            <ol className="mt-1 ml-5 list-decimal list-inside font-mono whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
              {item.actions.map((action, index) => <li key={index}>{action}</li>)}
            </ol>
          </details>
        ) : item.kind === "subagents" ? (
          <SubagentGroup key={item.key} subagents={item.subagents} renderDetail={renderDetail} waiting={waiting} />
        ) : (
          <Entry
            key={item.key}
            entry={item.entry}
            engineLinks={engineLinks}
            onRunCommand={onRunCommand}
            renderDetail={renderDetail}
            waiting={waiting}
            liveGitCard={item.key === lastReply}
          />
        ),
      )}
    </>
  );
}

/**
 * Inside an open subagent row: the requests the subagent raised, which
 * can be answered here or below the chat, and its own transcript behind a
 * toggle, drawn like the main one.
 */
function SubagentDetail({ subagent, verbosity, onRunCommand, requests, liveGitCard }: {
  subagent: SubagentEntry;
  verbosity: Verbosity;
  onRunCommand?: (command: string) => Promise<string | null>;
  requests?: OpenRequests;
  liveGitCard: boolean;
}) {
  const [open, setOpen] = useState(false);
  const permissions = requests?.permissions.filter((p) => p.subagentId === subagent.subagentId) ?? [];
  const questions = requests?.questions.filter((q) => q.subagentId === subagent.subagentId) ?? [];
  if (permissions.length === 0 && questions.length === 0 && subagent.entries.length === 0) return null;
  return (
    <div className="mt-3 space-y-3">
      {requests &&
        permissions.map((permission) => (
          <PermissionCard
            key={permission.requestId}
            permission={permission}
            onAnswer={(optionId) => requests.onAnswer(permission.requestId, optionId)}
          />
        ))}
      {requests &&
        questions.map((pending) => (
          <QuestionCard
            key={pending.requestId}
            pending={pending}
            summary={planSummaryFor(subagent.entries, {})}
            onAnswer={(answers) => requests.onAnswerQuestion(pending.requestId, answers)}
          />
        ))}
      {subagent.entries.length > 0 && (
        <>
          <button
            type="button"
            onClick={() => setOpen((o) => !o)}
            aria-expanded={open}
            className="flex items-center gap-1 text-text-muted hover:text-text-base transition-colors"
          >
            <ChevronRight size={12} className={`transition-transform ${open ? "rotate-90" : ""}`} />
            {open ? "Hide transcript" : "Show transcript"}
          </button>
          {open && (
            <div
              aria-label={`Transcript of ${subagent.title}`}
              className="space-y-3 border-l border-border-strong/40 pl-3 text-[13px]"
            >
              <EntryList entries={subagent.entries} verbosity={verbosity} onRunCommand={onRunCommand} liveGitCard={liveGitCard} />
            </div>
          )}
        </>
      )}
    </div>
  );
}

interface EntryProps {
  entry: TranscriptEntry;
  engineLinks?: EngineLinks;
  /** Offer a reply's shell command in the terminal panel. Undefined hides the Run buttons. */
  onRunCommand?: (command: string) => Promise<string | null>;
  renderDetail?: (subagent: SubagentEntry) => ReactNode;
  waiting?: ReadonlySet<string>;
  /** The reply's git card keeps its buttons. Otherwise it shows as a one-line note. */
  liveGitCard?: boolean;
}

/**
 * Whether an entry would draw the same. The reducer keeps an unchanged
 * entry's object, so identity says it did not change. `engineLinks` is a
 * new object on each render of the page, and only engine cards and the
 * notice of a started session read it.
 */
function sameEntryProps(before: EntryProps, after: EntryProps): boolean {
  return (
    before.entry === after.entry &&
    before.onRunCommand === after.onRunCommand &&
    before.renderDetail === after.renderDetail &&
    before.waiting === after.waiting &&
    before.liveGitCard === after.liveGitCard &&
    (!usesLinks(after.entry) || before.engineLinks === after.engineLinks)
  );
}

/** Whether `entry` has a link to another session. */
function usesLinks(entry: TranscriptEntry): boolean {
  return entry.kind === "engine" || (entry.kind === "notice" && (entry.topic === "sessionStarted" || entry.topic === "sessionKept"));
}

const Entry = memo(EntryView, sameEntryProps);

function EntryView({ entry, engineLinks, onRunCommand, renderDetail, waiting, liveGitCard }: EntryProps) {
  // With the Pull Requests plugin on, a github.com pull request link in a
  // reply opens Automatic's Pull Requests page instead of the browser.
  const pullsEnabled = usePlugin("github_prs");
  switch (entry.kind) {
    case "user":
      return <UserBubble text={entry.text} attachments={entry.attachments} />;
    case "engine":
      return <EngineMessageCard text={entry.text} message={entry.message} links={engineLinks} />;
    case "orchestrator":
      return <OrchestratorMessageCard text={entry.text} name={entry.name} />;
    case "brief":
      return <SubagentMessageCard text={entry.text} />;
    case "answers":
      return <AnswersEntry entry={entry} />;
    case "assistant":
      return (
        <div {...{ [ASSISTANT_REPLY_ATTR]: "" }}>
          <MarkdownPreview
            content={keepFirstGitTask(entry.text)}
            className="text-text-base break-words [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
            codeBlockActions
            onRunCommand={onRunCommand}
            renderCodeBlock={liveGitCard ? renderSessionCodeBlock : renderPastSessionCodeBlock}
            onOpenPullRequest={pullsEnabled ? requestOpenPull : undefined}
          />
        </div>
      );
    case "thought":
      return (
        <details className="text-[12px] text-text-muted">
          <summary className="flex items-center gap-1.5 cursor-pointer select-none hover:text-text-base">
            <Brain size={12} />
            Thinking
          </summary>
          <p className="mt-1 pl-5 whitespace-pre-wrap break-words">{entry.text}</p>
        </details>
      );
    case "tool":
      return (
        <details className="group text-[12px]">
          <summary className="flex items-center gap-2 cursor-pointer select-none text-text-muted hover:text-text-base">
            <ToolStatusIcon status={entry.status} />
            <span className="font-medium text-text-base">{entry.name}</span>
            <span className="truncate font-mono">{entry.title}</span>
          </summary>
          {entry.output && (
            <pre className="mt-1.5 ml-5 px-3 py-2 rounded-md border border-border-strong/40 bg-bg-input text-[11px] text-text-muted whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar">
              {entry.output}
            </pre>
          )}
        </details>
      );
    case "subagent":
      return <SubagentGroup subagents={[entry]} renderDetail={renderDetail} waiting={waiting} />;
    case "notice":
      return <NoticeLine entry={entry} links={engineLinks} />;
  }
}

/**
 * The agent's questions and the user's answers, kept in the transcript
 * after the question card closes. Drawn on the user's side, since the
 * answers are the user's input.
 */
function AnswersEntry({ entry }: { entry: Extract<TranscriptEntry, { kind: "answers" }> }) {
  const many = entry.questions.length > 1;
  const heading = entry.skipped
    ? many
      ? "You skipped the agent's questions"
      : "You skipped the agent's question"
    : many
      ? "You answered the agent's questions"
      : "You answered the agent's question";
  return (
    <div className="flex justify-end">
      <div className="max-w-[80%] rounded-2xl px-4 py-2.5 text-[13px] break-words bg-bg-input border border-border-strong text-text-base space-y-2">
        <p className="flex items-center gap-1.5 text-[12px] text-text-muted">
          <CircleHelp size={12} className="shrink-0" />
          {heading}
        </p>
        <dl className="space-y-1.5">
          {entry.questions.map((question, i) => (
            <div key={i}>
              <dt className="text-[12px] text-text-muted">
                {question.header && <span className="mr-1.5">{question.header}:</span>}
                <LimitedMarkdown
                  content={question.question}
                  className="inline break-words [&>p:first-child]:inline [&>*:last-child]:mb-0 [&_:not(pre)>code]:bg-bg-base [&_:is(p,li,strong,em)]:text-text-muted [&_:is(p,li)]:text-[12px]"
                />
              </dt>
              <dd className="whitespace-pre-wrap">
                {entry.skipped ? (
                  <span className="text-text-muted">Skipped</span>
                ) : question.secret ? (
                  <span className="text-text-muted">Hidden</span>
                ) : (
                  question.answers.join(", ")
                )}
              </dd>
            </div>
          ))}
        </dl>
      </div>
    </div>
  );
}

function ToolStatusIcon({ status }: { status: ToolEntryStatus }) {
  switch (status) {
    case "running":
      return <Loader2 size={12} className="animate-spin text-text-muted shrink-0" />;
    case "completed":
      return <CircleCheck size={12} className="text-success shrink-0" />;
    case "declined":
      return <CircleSlash size={12} className="text-text-muted shrink-0" />;
    case "failed":
      return <CircleX size={12} className="text-danger shrink-0" />;
  }
}

/** Which subagent asked, above a request card. */
function AskerLine({ label, className = "" }: { label: string; className?: string }) {
  return (
    <p className={`flex items-center gap-1.5 text-[12px] text-text-muted ${className}`}>
      <Bot size={12} className="shrink-0" />
      <span className="truncate">{label}</span>
    </p>
  );
}

/** `asker` names the subagent that asked, when one did. */
function PermissionCard({
  permission,
  asker = null,
  onAnswer,
}: {
  permission: PendingPermission;
  asker?: string | null;
  onAnswer: (optionId: string) => void;
}) {
  return (
    <div className="rounded-xl border border-border-strong/60 bg-bg-input px-4 py-3 text-[12px] space-y-2.5 shadow-sm">
      {asker && <AskerLine label={asker} />}
      <p className="text-[13px] font-medium text-text-base">{permission.title}</p>
      <pre className="font-mono text-[11px] text-text-base whitespace-pre-wrap break-words max-h-64 overflow-y-auto custom-scrollbar rounded-md bg-bg-base px-3 py-2">
        {permission.detail}
      </pre>
      {permission.reason && (
        <p className="text-[12px] text-text-muted">
          <span className="font-medium">The agent says:</span> {permission.reason}
        </p>
      )}
      {!permission.complete && (
        <p className="text-[12px] text-danger">This action is too long to show in full, so it can only be denied.</p>
      )}
      <div className="flex flex-wrap gap-2">
        {answerableOptions(permission).map((option) => (
          <button
            key={option.id}
            onClick={() => onAnswer(option.id)}
            className={`px-3 py-1.5 rounded-md transition-colors ${
              option.allows
                ? "bg-brand hover:bg-brand-hover text-white"
                : "border border-border-strong/40 text-text-base hover:bg-surface-hover"
            }`}
          >
            {option.label}
          </button>
        ))}
      </div>
    </div>
  );
}

/**
 * The agent's questions, one block each, with Submit and Skip. Submit is
 * ready once every question has an answer. `asker` names the subagent that
 * asked, when one did. `summary` is the Problem and Solution of the plan the
 * agent wrote just before asking, shown above the questions so a long plan
 * needs no scrolling back; null hides it. It looks like an orchestrator's
 * Waiting on you item: the ask as a title, its background, then the answers.
 */
function QuestionCard({
  pending,
  asker = null,
  summary = null,
  onAnswer,
}: {
  pending: PendingQuestion;
  asker?: string | null;
  summary?: string | null;
  onAnswer: (answers: Answers | null) => void;
}) {
  const cardId = useId();
  const [drafts, setDrafts] = useState<Record<string, QuestionDraft>>({});
  const answers = draftAnswers(pending.questions, drafts);
  const draftOf = (id: string): QuestionDraft => drafts[id] ?? { chosen: [], other: "" };
  const update = (id: string, next: QuestionDraft) => setDrafts((prev) => ({ ...prev, [id]: next }));

  return (
    <div className="rounded-xl border border-warning/40 bg-warning/5 text-[13px] overflow-hidden">
      <p className="flex items-center gap-2 px-4 py-2 border-b border-warning/20 font-semibold text-warning-text">
        <CircleHelp size={14} className="text-warning shrink-0" aria-hidden="true" />
        {pending.questions.length === 1 ? "The agent has a question" : "The agent has some questions"}
      </p>
      {asker && <AskerLine label={asker} className="px-4 pt-3" />}
      {summary && (
        <details open className="group mx-4 mt-3 rounded-md border border-border-strong/40 bg-bg-base">
          <summary className="flex items-center gap-1 cursor-pointer select-none px-3 py-1.5 text-[11px] uppercase tracking-wide text-text-muted hover:text-text-base">
            <ChevronRight size={12} className="shrink-0 transition-transform group-open:rotate-90" />
            Plan summary
          </summary>
          <div className="max-h-64 overflow-y-auto px-3 pb-2">
            <MarkdownPreview
              content={summary}
              className="text-[12px] text-text-base break-words [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
            />
          </div>
        </details>
      )}
      {pending.questions.map((question, i) => {
        const draft = draftOf(question.id);
        const { title, detail } = splitQuestion(question.question);
        const legendId = `${cardId}-question-${i}`;
        const detailId = detail ? `${legendId}-detail` : undefined;
        return (
          // A fieldset grows to fit its content by default, so a wide code block would stretch the card.
          <fieldset key={question.id} aria-describedby={detailId} className="min-w-0 border-b border-border-strong/30">
            <legend id={legendId} className="w-full px-4 pt-3 pb-2">
              {question.header && <span className="block mb-0.5 text-[12px] text-text-muted">{question.header}</span>}
              {title && (
                <LimitedMarkdown
                  content={title}
                  className="break-words [&_p]:my-0 [&_p]:text-[15px] [&_p]:leading-snug [&_p]:font-semibold [&_code]:text-[13px]"
                />
              )}
              {!title && !question.header && <span className="sr-only">Question {i + 1}</span>}
            </legend>
            {detail && (
              <div id={detailId}>
                <LimitedMarkdown
                  content={detail}
                  className="px-4 pb-2 text-text-muted break-words [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
                />
              </div>
            )}
            <div className="px-4 pt-2.5 pb-3.5 space-y-1.5 border-t border-border-strong/30">
              {question.options.length > 0 && (
                <div className="space-y-1.5">
                  {question.options.map((option) => {
                    const picked = draft.chosen.includes(option.label);
                    return (
                      <button
                        key={option.label}
                        type="button"
                        role={question.multiSelect ? "checkbox" : "radio"}
                        aria-checked={picked}
                        onClick={() => update(question.id, toggleChoice(question, draft, option.label))}
                        className={`w-full text-left px-3 py-2 rounded-lg border transition-colors ${
                          picked
                            ? "border-brand bg-brand/10"
                            : "border-border-strong/60 bg-bg-input hover:border-text-subtle hover:bg-surface-hover"
                        }`}
                      >
                        <InlineMarkdown content={option.label} className="block break-words font-medium text-text-base" />
                        {option.description && (
                          <InlineMarkdown content={option.description} className="block break-words text-[12px] text-text-muted" />
                        )}
                      </button>
                    );
                  })}
                </div>
              )}
              {question.allowOther && (
                <input
                  type={question.secret ? "password" : "text"}
                  value={draft.other}
                  onChange={(e) => update(question.id, typeOther(question, draft, e.target.value))}
                  placeholder={question.options.length > 0 ? "Or type your own answer" : "Type your answer"}
                  aria-labelledby={legendId}
                  aria-describedby={detailId}
                  autoComplete="off"
                  className="w-full px-3 py-2 rounded-lg border border-border-strong/60 bg-bg-input text-[13px] text-text-base placeholder:text-text-muted focus:outline-none focus:border-brand"
                />
              )}
              {question.multiSelect && <p className="text-[11px] text-text-muted">Pick one or more.</p>}
            </div>
          </fieldset>
        );
      })}
      {pending.answerAsMessage && (
        <p className="px-4 pt-3 text-[12px] text-text-muted">Your answer is sent to the agent as your reply.</p>
      )}
      <div className="flex flex-wrap gap-2 px-4 py-3">
        <button
          onClick={() => answers && onAnswer(answers)}
          disabled={answers === null}
          className="px-3 py-1.5 rounded-md bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-40"
        >
          Submit
        </button>
        <button
          onClick={() => onAnswer(null)}
          className="px-3 py-1.5 rounded-md border border-border-strong/40 text-text-base hover:bg-surface-hover transition-colors"
        >
          Skip
        </button>
      </div>
    </div>
  );
}
