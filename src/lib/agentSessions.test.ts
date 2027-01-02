import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { beforeEach, describe, expect, it } from "vitest";
import { agentSetup } from "../test/agentSetup";
import { orchestratorFixture, sessionFixture } from "../test/agentMapFixtures";
import modeFallback from "./modeFallback.fixture.json";
import {
  LIST_CHANGING_EVENTS,
  cursorBareModel,
  cursorBracketEffort,
  effortChoiceLabel,
  groupModels,
  lastDefaultModel,
  saveLastDefaultModel,
  savePins,
  savedPins,
  searchModels,
  startingPins,
  togglePin,
  defaultModeFor,
  holdsMessage,
  modeFor,
  startSession,
  modeNoteFor,
  modesFor,
  queueMessage,
  queuedToSend,
  usageSupportFor,
  agentChoices,
  agentChoicesIn,
  archiveChangedText,
  canPause,
  isSetAside,
  pauseLabel,
  knownPlan,
  setupFor,
  clampDetailsSidebarWidth,
  DETAILS_SIDEBAR_DEFAULT_WIDTH,
  DETAILS_SIDEBAR_MAX,
  DETAILS_SIDEBAR_MIN,
  saveDetailsSidebarWidth,
  savedDetailsSidebarWidth,
  SESSION_CONVERSATION_MIN,
  sessionsForProjects,
  answerableOptions,
  confirmsContextResend,
  hasConversation,
  stopConfirmingContextResend,
  applyEvent,
  engineEventText,
  compactInstructionsRefusal,
  isCompactCommand,
  attentionLabel,
  backgroundTasksLabel,
  countSessions,
  draftAnswers,
  groupSessions,
  groupSessionsByOrchestrator,
  groupSessionsByProject,
  linkedSessionIds,
  nestReviewers,
  WORK_STAGE_LABELS,
  isCompleteSession,
  projectPillClass,
  saveGrouping,
  savedGrouping,
  isArchivedSession,
  mostUrgentState,
  SESSION_GROUPS,
  sessionDotState,
  sessionState,
  toggleChoice,
  typeOther,
  type Question,
  type SessionSummary,
  type SessionWait,
  type WaitLoss,
  waitingSince,
  waitLabel,
  contextPercent,
  contextSegments,
  deferredParts,
  formatTokens,
  type ContextUsage,
  resetLabel,
  severityOf,
  effortLabel,
  effortShortLabel,
  modelFamily,
  modelShortLabel,
  limitApplies,
  limitBarClass,
  paceLabel,
  paceReading,
  type UsageLimit,
  providerLabel,
  effortsFor,
  EMPTY_SESSION,
  fitChoice,
  isEntryVisible,
  modeLabel,
  modeToneClass,
  PERMISSION_MODES,
  choiceForModel,
  saveEffort,
  savedEffort,
  saveDraft,
  saveMode,
  saveModel,
  savedDraft,
  savedMode,
  savedModel,
  startingChoice,
  savedVerbosity,
  saveVerbosity,
  newFeed,
  settingFiles,
  sortTrustSettings,
  whenLabel,
  withLiveEvent,
  withTranscript,
  type ModelOption,
  type RepoSetting,
  type SessionEvent,
  type SessionView,
  type TranscriptEntry,
  cliDefaultChoice,
  FALLBACK_SESSION_DEFAULTS,
  lastPickLayer,
  parseSessionDefaults,
  resolveStart,
  type SessionDefaults,
  archiveCleanupMessage,
  archiveCleanupsMessage,
  sessionBranch,
  parseArchiveCleanups,
  type ArchiveCleanup,
  type AgentId,
  type PermissionMode,
  bulkConfirmText,
  canStopTurn,
  pauseAllTargets,
  stopAllTargets,
} from "./agentSessions";

function replay(events: SessionEvent[], start: SessionView = EMPTY_SESSION): SessionView {
  return events.reduce(applyEvent, start);
}

describe("messages from the orchestrator engine and orchestrators", () => {
  it("keeps Automatic's and an orchestrator's prompts apart from the user's own, and counts them as conversation", () => {
    const message = { kind: "events" as const, events: [{ kind: "schedule" as const }] };
    const view = replay([
      { type: "userPrompt", text: "## New events\n", origin: { kind: "engine", message } },
      { type: "userPrompt", text: "old", origin: { kind: "engine" } },
      { type: "userPrompt", text: "Fix the build", origin: { kind: "orchestrator", name: "Dispatcher" } },
      { type: "userPrompt", text: "You were held and resumed.", origin: { kind: "automatic" } },
      { type: "userPrompt", text: "Your branch conflicts.", origin: { kind: "mergeQueue" } },
      { type: "userPrompt", text: "Your turn in Builds.", origin: { kind: "queue" } },
      { type: "userPrompt", text: "The work type changed.", origin: { kind: "workType", chosen: null } },
      { type: "userPrompt", text: "Status?" },
    ]);
    expect(view.entries).toEqual([
      { kind: "engine", text: "## New events\n", message },
      { kind: "engine", text: "old", message: null },
      { kind: "orchestrator", text: "Fix the build", name: "Dispatcher" },
      { kind: "orchestrator", text: "You were held and resumed.", name: "Automatic" },
      { kind: "orchestrator", text: "Your branch conflicts.", name: "Automatic" },
      { kind: "orchestrator", text: "Your turn in Builds.", name: "Automatic" },
      { kind: "orchestrator", text: "The work type changed.", name: "Automatic" },
      { kind: "user", text: "Status?", attachments: [] },
    ]);
    expect(hasConversation(replay([{ type: "userPrompt", text: "go", origin: { kind: "engine" } }]))).toBe(true);
  });

  it("words each recorded event, and leaves the user's own messages to show as theirs", () => {
    const label = (e: { sessionId?: string }) => `Task ${e.sessionId}`;
    const words = (
      [
        { kind: "question", sessionId: "w1" },
        { kind: "approval", sessionId: "w2" },
        { kind: "turnEnded", sessionId: "w3" },
        { kind: "ended", sessionId: "w4" },
        { kind: "enteredReview", sessionId: "w5" },
        { kind: "enteredMergeQueue", sessionId: "w6" },
        { kind: "stalled", sessionId: "w7" },
        { kind: "schedule" },
        { kind: "runNow" },
        { kind: "userMessage", userText: "Use main" },
        { kind: "sessionMessage", fromId: "s1", fromName: "Checkout", messageText: "Run the tests" },
      ] as const
    ).map((e) => engineEventText(e, label));
    expect(words).toEqual([
      "Task w1 asked a question",
      "Task w2 is waiting for you to approve an action",
      "Task w3 finished a turn",
      "Task w4 ended",
      "The work of Task w5 is ready for review",
      "The work of Task w6 is ready to merge",
      "Task w7 has stalled",
      "The schedule came round",
      "You asked it to run now",
      null,
      null,
    ]);
  });
});

describe("retry notices", () => {
  it.each([
    [10_000, "10 s"],
    [30_000, "30 s"],
    [60_000, "1 min"],
    [300_000, "5 min"],
    [600_000, "10 min"],
    [3_600_000, "60 min"],
  ])("says a %i ms wait as %s", (delayMs, wait) => {
    const view = replay([
      { type: "turnEnded", stop: "failed", message: "API Error: 503" },
      { type: "retryScheduled", attempt: 1, maxRetries: 6, delayMs },
    ]);
    expect(view.entries.slice(-1)).toEqual([
      { kind: "notice", topic: "retry", text: `Retrying in ${wait} (retry 1 of 6).` },
    ]);
    expect(view.turnActive).toBe(false);
  });

  it("numbers each retry and keeps the failed turn's error above it", () => {
    const view = replay([
      { type: "turnEnded", stop: "failed", message: "API Error: Can't reach the API server (ENOTFOUND)" },
      { type: "retryScheduled", attempt: 1, maxRetries: 6, delayMs: 10_000 },
      { type: "retryScheduled", attempt: 2, maxRetries: 6, delayMs: 30_000 },
    ]);
    expect(view.entries).toEqual([
      { kind: "notice", topic: "problem", text: "API Error: Can't reach the API server (ENOTFOUND)" },
      { kind: "notice", topic: "retry", text: "Retrying in 10 s (retry 1 of 6)." },
      { kind: "notice", topic: "retry", text: "Retrying in 30 s (retry 2 of 6)." },
    ]);
  });

  it("says a dropped retry was cancelled", () => {
    const view = replay([
      { type: "turnEnded", stop: "failed", message: "API Error: 503" },
      { type: "retryScheduled", attempt: 1, maxRetries: 6, delayMs: 600_000 },
      { type: "retryCancelled" },
    ]);
    expect(view.entries.slice(-1)).toEqual([{ kind: "notice", topic: "retry", text: "Retry cancelled." }]);
  });
});

describe("applyEvent", () => {
  it("shows nothing in the chat for a name a model gave, and reads the list again", () => {
    const before = replay([{ type: "userPrompt", text: "the build is broken" }]);
    expect(replay([{ type: "autoNamed", title: "Fix the build", replaces: "the build is broken" }], before)).toEqual(before);
    expect(LIST_CHANGING_EVENTS.has("autoNamed")).toBe(true);
    // Both can change what an idle session waits for.
    expect(LIST_CHANGING_EVENTS.has("waitChanged")).toBe(true);
    expect(LIST_CHANGING_EVENTS.has("modeChanged")).toBe(true);
  });

  it("leaves the conversation alone for the work state and the complete mark", () => {
    const before = replay([{ type: "userPrompt", text: "codeword?" }]);
    const after = replay(
      [
        { type: "workStateChanged", state: "finished" },
        { type: "completeMarked", complete: true },
      ],
      before,
    );
    expect(after).toEqual(before);
  });

  it("leaves the conversation alone for a linked task, and reads the list again", () => {
    const before = replay([{ type: "userPrompt", text: "codeword?" }]);
    const link = { tracker: "linear", account: "a1", taskId: "t1", key: "SHOP-142" };
    expect(replay([{ type: "taskLinkChanged", link }, { type: "taskLinkChanged", link: null }], before)).toEqual(before);
    expect(LIST_CHANGING_EVENTS.has("taskLinkChanged")).toBe(true);
  });

  it("leaves the conversation alone when a task's status changes", () => {
    const before = replay([{ type: "userPrompt", text: "codeword?" }]);
    const link = { tracker: "linear", account: "a1", taskId: "t1", key: "SHOP-142" };
    const change = { type: "taskStatusUpdated" as const, id: "m1", trigger: "merge" as const, link, step: "done" as const, atMs: 1 };
    expect(replay([change], before)).toEqual(before);
  });

  it("joins streamed chunks into one reply and keeps thoughts apart", () => {
    const view = replay(
      [
        { type: "turnStarted" },
        { type: "thoughtChunk", text: "Look" },
        { type: "thoughtChunk", text: "ing" },
        { type: "messageChunk", text: "PELI" },
        { type: "messageChunk", text: "CAN" },
        { type: "turnEnded", stop: "completed", message: null },
      ],
      replay([{ type: "userPrompt", text: "codeword?" }]),
    );
    expect(view.entries).toEqual([
      { kind: "user", text: "codeword?", attachments: [] },
      { kind: "thought", text: "Looking" },
      { kind: "assistant", text: "PELICAN", closed: true },
    ]);
    expect(view.turnActive).toBe(false);
  });

  it("keeps text sent after a turn ended apart when no turn start comes first", () => {
    const view = replay([
      { type: "turnStarted" },
      { type: "messageChunk", text: "```automatic-git\nmerge\n```" },
      { type: "turnEnded", stop: "completed", message: null },
      { type: "messageChunk", text: "The automated " },
      { type: "messageChunk", text: "review ran." },
    ]);
    expect(view.entries).toEqual([
      { kind: "assistant", text: "```automatic-git\nmerge\n```", closed: true },
      { kind: "assistant", text: "The automated review ran." },
    ]);
  });

  it("keeps the replies of two turns apart when no message comes between them", () => {
    const view = replay([
      { type: "turnStarted" },
      { type: "messageChunk", text: "```automatic-git\nmerge\n```" },
      { type: "turnEnded", stop: "completed", message: null },
      { type: "turnStarted" },
      { type: "messageChunk", text: "There is nothing " },
      { type: "messageChunk", text: "left." },
    ]);
    expect(view.entries).toEqual([
      { kind: "assistant", text: "```automatic-git\nmerge\n```", closed: true },
      { kind: "assistant", text: "There is nothing left." },
    ]);
  });

  it("keeps the names and copies of a message's attached files", () => {
    const view = replay([
      {
        type: "userPrompt",
        text: "Look",
        attachments: [
          { name: "shot.png", path: "/x/1-shot.png" },
          { name: "notes.txt", path: "/x/2-notes.txt" },
        ],
      },
    ]);
    expect(view.entries).toEqual([{ kind: "user", text: "Look", attachments: [
      { name: "shot.png", path: "/x/1-shot.png" },
      { name: "notes.txt", path: "/x/2-notes.txt" },
    ] }]);
  });

  it("tracks a tool call through a permission round trip", () => {
    const options = [{ id: "allow", label: "Allow", allows: true }];
    const asking = replay([
      { type: "turnStarted" },
      { type: "toolCall", toolCallId: "t1", name: "Bash", title: "touch spike.txt" },
      { type: "permissionRequested", requestId: "p1", title: "Run?", detail: "touch spike.txt", reason: null, options, complete: true },
    ]);
    expect(asking.permissions).toHaveLength(1);
    expect(asking.entries[0]).toMatchObject({ kind: "tool", status: "running" });

    const done = replay(
      [
        { type: "permissionResolved", requestId: "p1" },
        { type: "toolCallUpdate", toolCallId: "t1", status: "completed", output: "exit code 0" },
      ],
      asking,
    );
    expect(done.permissions).toEqual([]);
    expect(done.entries[0]).toMatchObject({ kind: "tool", status: "completed", output: "exit code 0" });
  });

  it("keeps the latest mode and notes each change", () => {
    const view = replay([
      { type: "modeChanged", mode: "auto", nextTurn: false },
      { type: "turnStarted" },
      { type: "modeChanged", mode: "plan", nextTurn: true },
    ]);
    expect(view.mode).toBe("plan");
    expect(view.entries).toEqual([
      { kind: "notice", topic: "permission", text: "Permission mode: Auto." },
      { kind: "notice", topic: "permission", text: "Permission mode: Plan. It applies from your next message." },
    ]);
    expect(EMPTY_SESSION.mode).toBeNull();
  });

  it("moves to the new agent, folding the switch's own end into one note", () => {
    const view = replay([
      { type: "started", agentSessionId: "c1", model: "claude-opus-5-5" },
      { type: "userPrompt", text: "Fix it" },
      { type: "exited", code: 0 },
      { type: "agentChanged", agent: "codex", model: "gpt-b", effort: null },
    ]);
    expect(view).toMatchObject({ agent: "codex", choice: { model: "gpt-b", effort: null }, model: null, exited: false });
    expect(view.entries.map((e) => (e.kind === "notice" ? e.text : e.kind))).toEqual([
      "user",
      "Switched to Codex. Your next message sends it the conversation so far.",
    ]);
    expect(EMPTY_SESSION.agent).toBeNull();
  });

  it("keeps the latest model and effort and notes only what changed", () => {
    const view = replay([
      { type: "choiceChanged", model: "claude-sonnet-5-5", effort: null, nextTurn: false },
      { type: "choiceChanged", model: "claude-sonnet-5-5", effort: "xhigh", nextTurn: false },
      { type: "turnStarted" },
      { type: "choiceChanged", model: null, effort: "xhigh", nextTurn: true },
    ]);
    expect(view.choice).toEqual({ model: null, effort: "xhigh" });
    expect(view.entries.map((e) => (e.kind === "notice" ? e.text : e.kind))).toEqual([
      "Model: Sonnet 5.5. Effort: the session's default.",
      "Effort: XHigh.",
      "Model: the session's default. It applies from your next message.",
    ]);
    expect(EMPTY_SESSION.choice).toBeNull();
  });

  it("merges usage updates and forgets them when the session ends", () => {
    const weekly = { label: "Weekly", percent: 84, resetsAt: 1, windowMinutes: 10080, severity: "warning" as const, model: null };
    const view = replay([
      { type: "usageUpdated", plan: "Max", limits: [weekly], context: null },
      { type: "usageUpdated", plan: null, limits: null, context: bare(5, 10) },
    ]);
    expect(view.usage).toEqual({ plan: "Max", limits: [weekly], context: bare(5, 10) });
    expect(view.entries).toEqual([]);
    expect(applyEvent(view, { type: "exited", code: 0 }).usage).toBeNull();
    expect(EMPTY_SESSION.usage).toBeNull();
  });

  it("notes a cancelled turn and an exit, and drops open permissions on exit", () => {
    const options = [{ id: "allow", label: "Allow", allows: true }];
    const view = replay([
      { type: "turnStarted" },
      { type: "turnEnded", stop: "cancelled", message: null },
      { type: "permissionRequested", requestId: "p1", title: "Run?", detail: "", reason: null, options, complete: true },
      { type: "exited", code: 0 },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? e.text : e.kind))).toEqual([
      "Stopped.",
      "The session has ended.",
    ]);
    expect(view.permissions).toEqual([]);
    expect(view.exited).toBe(true);
  });

  it("clears the ended state on resume, before the CLI reports its start", () => {
    const ended = replay([{ type: "exited", code: 0 }]);
    expect(ended.exited).toBe(true);
    const resumed = applyEvent(ended, { type: "resumed" });
    expect(resumed.exited).toBe(false);
    expect(resumed.entries[resumed.entries.length - 1]).toMatchObject({
      kind: "notice",
      topic: "resumed",
      text: "Resumed this session.",
    });
  });

  it("says when a removed worktree was made again, and how", () => {
    const kept = replay([
      { type: "exited", code: 0 },
      { type: "resumed" },
      { type: "worktreeRestored", branch: "session/x", branchRecreated: false, warnings: [] },
    ]);
    expect(kept.exited).toBe(false);
    expect(kept.entries[kept.entries.length - 1]).toMatchObject({
      kind: "notice",
      topic: "worktree",
      text: "Made the removed worktree again on branch session/x.",
    });

    const remade = replay([
      { type: "worktreeRestored", branch: "session/x", branchRecreated: true, warnings: ["config not copied"] },
    ]);
    expect(remade.entries.map((e) => (e.kind === "notice" ? [e.topic, e.text] : e.kind))).toEqual([
      ["worktree", "Made the removed worktree again. Branch session/x was gone too, so it starts again from the main checkout's HEAD."],
      ["problem", "config not copied"],
    ]);
  });

  it("says in the chat what archived or unarchived the session", () => {
    const view = replay([
      { type: "archiveChanged", archived: true, by: "sessionList" },
      { type: "archiveChanged", archived: false, by: "resume" },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? [e.topic, e.text] : e.kind))).toEqual([
      ["archive", "Archived from the session list."],
      ["archive", "Unarchived, because this session was resumed."],
    ]);
  });

  it("names each source of an archive", () => {
    expect(archiveChangedText(true, "chat")).toBe("Archived from this chat.");
    expect(archiveChangedText(true, "finished")).toBe("Archived by Automatic, because its work was finished.");
    expect(archiveChangedText(true, "orchestrator")).toBe("Archived by an orchestrator.");
    expect(archiveChangedText(true, "mergeQueue")).toBe("Archived by the merge queue, after its branch merged.");
    expect(archiveChangedText(false, "sessionList")).toBe("Unarchived from the session list.");
  });

  it("records a commit or merge the user made from the git panels in the chat", () => {
    const view = replay([
      { type: "gitActed", action: "commit", branch: "session/x", commit: "0123456789abcdef" },
      { type: "gitActed", action: "amend", branch: null, commit: "fedcba9876543210" },
      { type: "gitActed", action: "merge", branch: "session/x", into: "main", commit: "c13f579a00000000" },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? [e.topic, e.text] : e.kind))).toEqual([
      ["git", "Committed on session/x · 0123456"],
      ["git", "Changed the last commit · fedcba9"],
      ["git", "Merged session/x into main · c13f579"],
    ]);
    // The chat draws the branches and hash as chips, so they travel apart too.
    expect(view.entries.map((e) => (e.kind === "notice" && e.topic === "git" ? e.git : null))).toEqual([
      { action: "commit", branch: "session/x", into: null, hash: "0123456", note: null },
      { action: "amend", branch: null, into: null, hash: "fedcba9", note: null },
      { action: "merge", branch: "session/x", into: "main", hash: "c13f579", note: null },
    ]);
  });

  it("keeps a merge's note and a push, which has no commit", () => {
    const view = replay([
      { type: "gitActed", action: "merge", branch: "session/x", into: "main", commit: "c13f579a00000000", note: "Undo cannot reverse it." },
      { type: "gitActed", action: "push", branch: "session/x", into: "origin", commit: null },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? [e.topic, e.text] : e.kind))).toEqual([
      ["git", "Merged session/x into main · c13f579. Undo cannot reverse it."],
      ["git", "Pushed session/x to origin"],
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" && e.topic === "git" ? e.git : null))).toEqual([
      { action: "merge", branch: "session/x", into: "main", hash: "c13f579", note: "Undo cannot reverse it." },
      { action: "push", branch: "session/x", into: "origin", hash: null, note: null },
    ]);
  });

  it("keeps the result of a git action that did not finish", () => {
    const view = replay([
      { type: "gitStopped", action: "merge", reason: "conflicts", branch: "session/x", into: "main", conflicts: 2 },
      { type: "gitStopped", action: "merge", reason: "conflicts", branch: "session/x", into: "main", conflicts: 1 },
      { type: "gitStopped", action: "merge", reason: "nothingToDo", branch: "session/x", into: "main" },
      { type: "gitStopped", action: "merge", reason: "detached", branch: "session/x", into: "main" },
      { type: "gitStopped", action: "push", reason: "rejected", branch: "session/x", into: "origin" },
      { type: "gitStopped", action: "commit", reason: "failed", error: "nothing to commit" },
      { type: "gitStopped", action: "merge", reason: "failed" },
    ]);
    expect(view.entries).toEqual([
      {
        kind: "notice",
        topic: "gitStopped",
        action: "merge",
        text: "The merge of session/x into main stopped on 2 files with conflicts. Nothing is committed yet. Resolve them in the Changes tab, then continue.",
      },
      {
        kind: "notice",
        topic: "gitStopped",
        action: "merge",
        text: "The merge of session/x into main stopped on 1 file with conflicts. Nothing is committed yet. Resolve them in the Changes tab, then continue.",
      },
      { kind: "notice", topic: "gitStopped", action: "merge", text: "The merge of session/x into main had nothing to bring in. Nothing changed." },
      { kind: "notice", topic: "gitStopped", action: "merge", text: "The merge of session/x into main finished on a detached HEAD, so no branch moved." },
      {
        kind: "notice",
        topic: "gitStopped",
        action: "push",
        text: "The push of session/x to origin was refused, because origin has commits this branch does not have.",
      },
      { kind: "notice", topic: "gitStopped", action: "commit", text: "The commit failed: nothing to commit." },
      { kind: "notice", topic: "gitStopped", action: "merge", text: "The merge of this session's branch into the main branch failed." },
    ]);
  });

  it("says a merge queue conflict merged nothing", () => {
    const view = replay([
      { type: "gitStopped", action: "merge", reason: "conflicts", branch: "session/x", into: "main", conflicts: 2, nothingMerged: true },
    ]);
    expect(view.entries).toEqual([
      {
        kind: "notice",
        topic: "gitStopped",
        action: "merge",
        text: "The merge of session/x into main did not happen, because 2 files would conflict. Nothing was merged. Bring main into the session's branch, resolve the conflicts and commit, then add this session to the merge queue again.",
      },
    ]);
  });

  it("keeps what archiving did with the worktree, and shows a problem as one", () => {
    const view = replay([
      { type: "worktreeCleanedUp", branchName: "session/x", worktree: "removed", branch: "deleted" },
      { type: "worktreeCleanedUp", branchName: "session/x", worktree: "failed", branch: "kept_with_worktree", problem: "git said no" },
      { type: "worktreeCleanedUp", branchName: "session/x", worktree: "already_gone", branch: "already_gone" },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? e.topic : e.kind))).toEqual(["worktree", "problem"]);
    expect(view.entries[0]).toMatchObject({ text: expect.stringContaining("Deleted branch session/x.") });
    expect(view.entries[1]).toMatchObject({ text: expect.stringContaining("git said no.") });
  });

  it("names the other branch a removed worktree was on", () => {
    const view = replay([
      { type: "worktreeCleanedUp", branchName: "session/x", worktree: "removed", branch: "deleted", otherBranch: "feature/y" },
    ]);
    expect(view.entries[0]).toMatchObject({ topic: "worktree", text: expect.stringContaining("Branch feature/y was checked out in it and is kept.") });
  });

  it("names the files that kept a worktree, and still reads a cleanup saved without them", () => {
    const kept = { type: "worktreeCleanedUp", branchName: "session/x", worktree: "kept_changes", branch: "kept_with_worktree" } as const;
    const view = replay([kept, { ...kept, keptFiles: ["a.txt"], keptFileCount: 2 }]);
    expect(view.entries.map((e) => (e.kind === "notice" ? e.text : e.kind))).toEqual([
      "Kept the worktree because it has changes that are not committed.",
      "Kept the worktree because it has changes that are not committed: a.txt and 1 more.",
    ]);
  });

  it("says which orchestrator acted, and when the user's pause or resume held or released the session", () => {
    const view = replay([
      { type: "orchestratorActed", orchestrator: "Question helper", action: "answered", requestId: "r1" },
      { type: "orchestratorActed", orchestrator: "Question helper", action: "sent" },
      { type: "orchestratorActed", orchestrator: "Question helper", action: "held" },
      { type: "orchestratorActed", orchestrator: "Question helper", action: "resumed" },
      { type: "orchestratorActed", orchestrator: "Question helper", action: "heldByPause" },
      { type: "orchestratorActed", orchestrator: "Question helper", action: "resumedAfterPause" },
    ]);
    expect(view.entries.map((e) => (e.kind === "notice" ? e.text : e.kind))).toEqual([
      "Answered by Question helper",
      "Sent by Question helper",
      "Held by Question helper",
      "Resumed by Question helper",
      "Held: Question helper paused by the user",
      "Resumed: Question helper resumed by the user",
    ]);
  });

  it("clears the ended state when the app resumes a session after a restart", () => {
    const view = replay([{ type: "exited", code: 0 }, { type: "resumedAfterRestart" }]);
    expect(view.exited).toBe(false);
  });

  it("shows one restart notice for a run of restarts with nothing between them", () => {
    const view = replay([
      { type: "resumedAfterRestart" },
      { type: "started", agentSessionId: "a", model: null },
      { type: "resumedAfterRestart" },
      { type: "resumedAfterRestart" },
    ]);
    const notices = view.entries.filter((e) => e.kind === "notice" && e.text.startsWith("Automatic restarted"));
    expect(notices).toHaveLength(1);
  });

  it("offers to restart a turn the restart stopped, until the user moves on", () => {
    const stopped = replay([
      { type: "userPrompt", text: "fix it" },
      { type: "turnStarted" },
      { type: "resumedAfterRestart", interruptedTurn: true },
    ]);
    expect(stopped.interruptedTurn).toBe(true);
    expect(stopped.turnActive).toBe(false);
    const notice = stopped.entries[stopped.entries.length - 1];
    expect(notice.kind === "notice" && notice.text).toBe(
      "Automatic restarted and resumed this session. The turn that was in progress was stopped.",
    );
    expect(replay([{ type: "userPrompt", text: "carry on" }], stopped).interruptedTurn).toBe(false);
    expect(replay([{ type: "turnStarted" }], stopped).interruptedTurn).toBe(false);
    expect(replay([{ type: "exited", code: 0 }], stopped).interruptedTurn).toBe(false);
  });

  it("does not offer a restart when no turn was running, or for an old transcript", () => {
    expect(replay([{ type: "resumedAfterRestart", interruptedTurn: false }]).interruptedTurn).toBe(false);
    expect(replay([{ type: "resumedAfterRestart" }]).interruptedTurn).toBe(false);
  });

  it("shows the restart notice again after the conversation moved on", () => {
    const view = replay([
      { type: "resumedAfterRestart" },
      { type: "userPrompt", text: "hi" },
      { type: "resumedAfterRestart" },
    ]);
    const notices = view.entries.filter((e) => e.kind === "notice" && e.text.startsWith("Automatic restarted"));
    expect(notices).toHaveLength(2);
  });
});

describe("usage display", () => {
  it("grades context use like the CLI grades limits", () => {
    expect(contextPercent(bare(50, 200))).toBe(25);
    expect(contextPercent(bare(1, 0))).toBe(0);
    expect([10, 75, 90].map(severityOf)).toEqual(["normal", "warning", "danger"]);
  });

  it("splits the context window into parts, reserved space and free space", () => {
    const context: ContextUsage = {
      usedTokens: 300,
      maxTokens: 1000,
      autoCompactAt: 900,
      parts: [
        { label: "System tools", tokens: 200, kind: "used" },
        { label: "MCP tools (deferred)", tokens: 50, kind: "deferred" },
        { label: "Autocompact buffer", tokens: 100, kind: "reserved" },
        { label: "Messages", tokens: 100, kind: "used" },
      ],
    };
    expect(contextSegments(context).map((s) => [s.label, s.tokens, s.percent])).toEqual([
      ["System tools", 200, 20],
      ["Messages", 100, 10],
      ["Autocompact buffer", 100, 10],
      ["Free space", 600, 60],
    ]);
    expect(new Set(contextSegments(context).map((s) => s.barClass)).size).toBe(4);
    expect(deferredParts(context).map((p) => p.label)).toEqual(["MCP tools (deferred)"]);
  });

  it("has no segments without a breakdown, and never negative free space", () => {
    expect(contextSegments(bare(5, 10))).toEqual([]);
    const over: ContextUsage = { ...bare(990, 1000), parts: [{ label: "Buffer", tokens: 50, kind: "reserved" }] };
    expect(contextSegments(over)[1]).toMatchObject({ label: "Free space", tokens: 0, percent: 0 });
  });

  it("shortens token counts", () => {
    expect([950, 1000, 12_340, 201_500, 1_000_000, 1_250_000].map(formatTokens)).toEqual([
      "950",
      "1K",
      "12.3K",
      "201.5K",
      "1M",
      "1.3M",
    ]);
  });

  it("labels reset times by how far away they are", () => {
    const now = new Date(2026, 11, 8, 9, 0);
    const at = (d: Date) => d.getTime() / 1000;
    expect(resetLabel(at(new Date(2026, 11, 8, 15, 40)), now)).toMatch(/^today /);
    const weekday = new Date(2026, 11, 10, 13, 0).toLocaleDateString(undefined, { weekday: "short" });
    expect(resetLabel(at(new Date(2026, 11, 10, 13, 0)), now).startsWith(weekday)).toBe(true);
    expect(resetLabel(at(new Date(2026, 11, 20, 13, 0)), now)).toContain("20");
  });
});

describe("plan pace", () => {
  const now = new Date(2026, 11, 9, 8, 27);

  /** A limit at `used` percent, with `passed` of its window gone at `now`. */
  const limit = (used: number, passed: number, overrides: Partial<UsageLimit> = {}): UsageLimit => {
    const windowMinutes = overrides.windowMinutes ?? 10080;
    return {
      label: "Weekly",
      percent: used,
      resetsAt: (now.getTime() + (1 - passed) * windowMinutes * 60_000) / 1000,
      windowMinutes,
      severity: "normal",
      model: null,
      ...overrides,
    };
  };

  it("reads the share of the window passed against the share used", () => {
    expect(paceReading(limit(6, 0.11), now)).toEqual({ evenPercent: 11, usedPercent: 6, gap: 5 });
    expect(paceReading(limit(40, 0.11), now)).toEqual({ evenPercent: 11, usedPercent: 40, gap: -29 });
  });

  it("reads a five-hour window from its own length", () => {
    expect(paceReading(limit(20, 0.5, { label: "5-hour", windowMinutes: 300 }), now)).toEqual({
      evenPercent: 50,
      usedPercent: 20,
      gap: 30,
    });
  });

  it("clamps the even pace to the window", () => {
    expect(paceReading(limit(10, 1.2), now)?.evenPercent).toBe(100);
    expect(paceReading(limit(10, -0.2), now)?.evenPercent).toBe(0);
  });

  it("has no pace without a reset time or a window length", () => {
    expect(paceReading(limit(6, 0.11, { resetsAt: null }), now)).toBeNull();
    expect(paceReading(limit(6, 0.11, { windowMinutes: null }), now)).toBeNull();
    expect(paceReading(limit(6, 0.11, { windowMinutes: 0 }), now)).toBeNull();
  });

  it("labels the pace by which side of it the limit is on", () => {
    expect(paceLabel({ evenPercent: 11, usedPercent: 6, gap: 5 })).toBe("Even pace 11% · 5 under pace");
    expect(paceLabel({ evenPercent: 11, usedPercent: 40, gap: -29 })).toBe("Even pace 11% · 29 over pace");
    expect(paceLabel({ evenPercent: 11, usedPercent: 11, gap: 0 })).toBe("Even pace 11% · on pace");
  });

  it("colours the bar green on or under pace and orange over it, whatever the severity", () => {
    expect(limitBarClass(limit(6, 0.11), now)).toBe("bg-success");
    expect(limitBarClass(limit(11, 0.11), now)).toBe("bg-success");
    expect(limitBarClass(limit(40, 0.11), now)).toBe("bg-warning");
    expect(limitBarClass(limit(94, 0.97, { severity: "danger" }), now)).toBe("bg-success");
    expect(limitBarClass(limit(95, 0.5, { severity: "danger" }), now)).toBe("bg-warning");
  });

  it("keeps the severity colour when there is no pace", () => {
    expect(limitBarClass(limit(84, 0.11, { resetsAt: null, severity: "warning" }), now)).toBe("bg-warning");
    expect(limitBarClass(limit(6, 0.11, { resetsAt: null }), now)).toBe("bg-text-muted");
    expect(limitBarClass(limit(95, 0.99, { resetsAt: null, severity: "danger" }), now)).toBe("bg-danger");
  });
});

describe("answerableOptions", () => {
  it("offers only refusing options when the action was cut short", () => {
    const options = [
      { id: "allow", label: "Allow", allows: true },
      { id: "deny", label: "Deny", allows: false },
    ];
    const base = { requestId: "p", title: "T", detail: "D", reason: null, options };
    expect(answerableOptions({ ...base, complete: true }).map((o) => o.id)).toEqual(["allow", "deny"]);
    expect(answerableOptions({ ...base, complete: false }).map((o) => o.id)).toEqual(["deny"]);
  });
});

describe("session feed", () => {
  const live = (seq: number, event: SessionEvent) => ({ sessionId: "s1", seq, event });

  it("applies the transcript, then only the live events after it", () => {
    let feed = newFeed("s1");
    // Live events arrive while the transcript loads; seq 2 is in both.
    feed = withLiveEvent(feed, live(2, { type: "messageChunk", text: "B" }));
    feed = withLiveEvent(feed, live(3, { type: "messageChunk", text: "C" }));
    expect(feed.view.entries).toEqual([]);
    feed = withTranscript(feed, [
      { seq: 1, event: { type: "userPrompt", text: "hi" } },
      { seq: 2, event: { type: "messageChunk", text: "B" } },
    ]);
    expect(feed.lastSeq).toBe(3);
    expect(feed.view.entries).toEqual([
      { kind: "user", text: "hi", attachments: [] },
      { kind: "assistant", text: "BC" },
    ]);
    feed = withLiveEvent(feed, live(3, { type: "messageChunk", text: "C" }));
    feed = withLiveEvent(feed, live(4, { type: "messageChunk", text: "D" }));
    expect(feed.view.entries[1]).toEqual({ kind: "assistant", text: "BCD" });
  });

  it("ignores other sessions' events", () => {
    const feed = withTranscript(newFeed("s1"), []);
    expect(withLiveEvent(feed, { sessionId: "s2", seq: 1, event: { type: "turnStarted" } })).toBe(feed);
  });

  it("shows a resumed session as running again", () => {
    const ended = replay([{ type: "exited", code: 0 }]);
    expect(applyEvent(ended, { type: "started", agentSessionId: "a", model: null }).exited).toBe(false);
  });
});

describe("trust settings", () => {
  const setting = (kind: RepoSetting["kind"], file: string, addedByAutomatic = false): RepoSetting => ({
    file,
    kind,
    detail: kind,
    addedByAutomatic,
  });

  it("puts riskier settings first and never hides hooks marked as Automatic's", () => {
    const sorted = sortTrustSettings([
      setting("other", ".claude/settings.json"),
      setting("mcpServer", ".mcp.json"),
      setting("hook", ".claude/settings.json", true),
      setting("allowedTool", ".claude/settings.json"),
    ]);
    expect(sorted.map((s) => s.kind)).toEqual(["hook", "allowedTool", "mcpServer", "other"]);
  });

  it("names each file once", () => {
    expect(settingFiles([setting("hook", "a"), setting("env", "b"), setting("other", "a")])).toEqual(["a", "b"]);
  });
});

describe("whenLabel", () => {
  const now = new Date("2026-12-07T12:00:00Z");
  it("uses short relative labels", () => {
    expect(whenLabel("2026-12-07T11:59:40Z", now)).toBe("just now");
    expect(whenLabel("2026-12-07T11:55:00Z", now)).toBe("5 min ago");
    expect(whenLabel("2026-12-07T09:00:00Z", now)).toBe("3 h ago");
    expect(whenLabel("2026-12-06T09:00:00Z", now)).toBe("yesterday");
    expect(whenLabel("not a date", now)).toBe("");
  });
});

describe("model choice", () => {
  const opus: ModelOption = { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null };
  const haiku: ModelOption = { id: "haiku", label: "Haiku", group: null, effortKind: "effort", efforts: ["low"], isDefault: false, defaultEffort: null };
  const gpt: ModelOption = { id: "gpt", label: "GPT", group: null, effortKind: "effort", efforts: ["ultra"], isDefault: true, defaultEffort: null };

  it("offers the chosen model's efforts, or the default model's", () => {
    expect(effortsFor([opus, haiku], "opus")).toEqual(["low", "high"]);
    expect(effortsFor([opus, gpt], null)).toEqual(["ultra"]);
    // No default named: only the efforts every model accepts.
    expect(effortsFor([opus, haiku], null)).toEqual(["low"]);
    expect(effortsFor([], null)).toEqual([]);
    expect(effortsFor([opus], "gone")).toEqual([]);
  });

  it("resets the parts of a choice the models no longer offer", () => {
    expect(fitChoice({ model: "opus", effort: "high" }, [opus, haiku])).toEqual({ model: "opus", effort: "high" });
    expect(fitChoice({ model: "gone", effort: "low" }, [opus, haiku])).toEqual({ model: null, effort: "low" });
    expect(fitChoice({ model: "haiku", effort: "high" }, [opus, haiku])).toEqual({ model: "haiku", effort: null });
    expect(fitChoice({ model: "opus", effort: "high" }, [])).toEqual({ model: null, effort: null });
  });

  it("remembers each model's effort for each project and agent", () => {
    localStorage.clear();
    saveEffort("key-app", "claude", "opus", "medium");
    saveEffort("key-app", "claude", "haiku", "xhigh");
    expect(savedEffort("key-app", "claude", "opus")).toBe("medium");
    expect(savedEffort("key-app", "claude", "haiku")).toBe("xhigh");
    // Another project, another agent, and the CLI's default model each have their own.
    expect(savedEffort("key-site", "claude", "opus")).toBeNull();
    expect(savedEffort("key-app", "codex", "opus")).toBeNull();
    expect(savedEffort("key-app", "claude", null)).toBeNull();
    // Default effort forgets the saved one.
    saveEffort("key-app", "claude", "opus", null);
    expect(savedEffort("key-app", "claude", "opus")).toBeNull();
    localStorage.clear();
  });

  it("remembers the model for each project and agent, including the CLI's default", () => {
    localStorage.clear();
    expect(savedModel("key-app", "claude")).toBeNull();
    saveModel("key-app", "claude", "haiku");
    saveModel("key-site", "claude", "opus");
    expect(savedModel("key-app", "claude")).toBe("haiku");
    expect(savedModel("key-site", "claude")).toBe("opus");
    expect(savedModel("key-app", "codex")).toBeNull();
    saveModel("key-app", "claude", null);
    expect(savedModel("key-app", "claude")).toBeNull();
    localStorage.clear();
  });

  it("gives a picked model its own effort in the project, not the previous model's", () => {
    localStorage.clear();
    const opusFull: ModelOption = { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["medium", "xhigh"], isDefault: false, defaultEffort: null };
    const haikuFull: ModelOption = { id: "haiku", label: "Haiku", group: null, effortKind: "effort", efforts: ["low", "xhigh"], isDefault: false, defaultEffort: null };
    const models = [opusFull, haikuFull];

    // A model's first use in a project starts at Default effort.
    expect(choiceForModel("key-app", "claude", "opus", models)).toEqual({ model: "opus", effort: null });
    saveEffort("key-app", "claude", "opus", "medium");
    expect(choiceForModel("key-app", "claude", "haiku", models)).toEqual({ model: "haiku", effort: null });
    saveEffort("key-app", "claude", "haiku", "xhigh");
    // Back to Opus: its medium is still there.
    expect(choiceForModel("key-app", "claude", "opus", models)).toEqual({ model: "opus", effort: "medium" });
    // A saved effort the model no longer offers reads as Default.
    saveEffort("key-app", "claude", "opus", "gone");
    expect(choiceForModel("key-app", "claude", "opus", models)).toEqual({ model: "opus", effort: null });
    localStorage.clear();
  });

  it("starts a chat on the project's last model with that model's effort", () => {
    localStorage.clear();
    const opusFull: ModelOption = { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["medium", "xhigh"], isDefault: false, defaultEffort: null };
    const haikuFull: ModelOption = { id: "haiku", label: "Haiku", group: null, effortKind: "effort", efforts: ["low", "xhigh"], isDefault: false, defaultEffort: null };
    const models = [opusFull, haikuFull];
    saveEffort("key-app", "claude", "opus", "medium");
    saveEffort("key-app", "claude", "haiku", "xhigh");
    saveModel("key-app", "claude", "haiku");
    expect(startingChoice("key-app", "claude", models)).toEqual({ model: "haiku", effort: "xhigh" });
    // A project with no saved model starts on the CLI's default.
    expect(startingChoice("key-site", "claude", models)).toEqual({ model: null, effort: null });
    // Until the model list loads, the chat starts on the CLI's default.
    expect(startingChoice("key-app", "claude", [])).toEqual({ model: null, effort: null });
    localStorage.clear();
  });

  it("labels efforts", () => {
    expect(effortLabel("xhigh")).toBe("XHigh");
    expect(effortLabel("medium")).toBe("Medium");
    expect(effortLabel("none")).toBe("None");
    expect(effortLabel("minimal")).toBe("Minimal");
    expect(effortLabel("extra-high")).toBe("Extra high");
    expect(effortLabel("true")).toBe("On");
    expect(effortLabel("false")).toBe("Off");
    // Names of Object members are efforts like any other.
    expect(effortLabel("constructor")).toBe("Constructor");
    expect(effortLabel("__proto__")).toBe("__proto__");
    expect(effortShortLabel("toString")).toBe("ToString");
  });

  it("checks an effort with no model chosen against the model the session will use", () => {
    const auto: ModelOption = { ...opus, id: "default", efforts: [] };
    const sol: ModelOption = { ...opus, id: "gpt-6.2-sol", efforts: ["none", "high"] };
    expect(fitChoice({ model: null, effort: "none" }, [auto, sol])).toEqual({ model: null, effort: null });
    expect(fitChoice({ model: null, effort: "none" }, [auto, sol], "gpt-6.2-sol")).toEqual({ model: null, effort: "none" });
    expect(effortsFor([auto, sol], null, "gone")).toEqual([]);
  });

  it("names a thinking setting as thinking on or off", () => {
    const thinking: ModelOption = { ...opus, effortKind: "thinking", efforts: ["false", "true"] };
    expect(effortChoiceLabel("true", thinking)).toBe("Thinking On");
    expect(effortChoiceLabel("high", opus)).toBe("High");
    expect(effortChoiceLabel("high", undefined)).toBe("High");
    expect(effortShortLabel("extra-high")).toBe("XL");
  });

  it("gives efforts a size in the footer", () => {
    expect(["minimal", "low", "medium", "high", "xhigh", "max"].map(effortShortLabel)).toEqual([
      "XS",
      "S",
      "M",
      "L",
      "XL",
      "Max",
    ]);
    expect(effortShortLabel("none")).toBe("None");
  });

  it("shortens model ids and names providers for the footer", () => {
    expect(modelShortLabel("claude-opus-5-5")).toBe("Opus 5.5");
    expect(modelShortLabel("claude-sonnet-5-5-20261101")).toBe("Sonnet 5.5");
    expect(modelShortLabel("claude-fable-5")).toBe("Fable 5");
    expect(modelShortLabel("opus")).toBe("Opus");
    expect(modelShortLabel("gpt-5.5-codex")).toBe("gpt-5.5-codex");
    expect(providerLabel("claude")).toBe("Claude");
    expect(providerLabel("codex")).toBe("Codex");
  });

  it("names a model's family, and shows a model limit only for that family", () => {
    expect(modelFamily("fable")).toBe("fable");
    expect(modelFamily("claude-fable-5")).toBe("fable");
    expect(modelFamily("claude-opus-5-5-20261201")).toBe("opus");
    expect(modelFamily("gpt-5.5-codex")).toBeNull();

    const everyModel = { label: "Weekly", percent: 1, resetsAt: null, windowMinutes: 10080, severity: "normal" as const, model: null };
    const fable = {
      label: "Weekly · Fable",
      percent: 0,
      resetsAt: null,
      windowMinutes: 10080,
      severity: "normal" as const,
      model: "Fable",
    };
    expect(limitApplies(everyModel, "haiku")).toBe(true);
    expect(limitApplies(everyModel, null)).toBe(true);
    expect(limitApplies(fable, "fable")).toBe(true);
    expect(limitApplies(fable, "claude-fable-5")).toBe(true);
    expect(limitApplies(fable, "haiku")).toBe(false);
    expect(limitApplies(fable, "claude-opus-5-5")).toBe(false);
    expect(limitApplies(fable, null)).toBe(false);
  });
});

describe("permission modes", () => {
  it("labels every mode and colours the risky ones", () => {
    expect(PERMISSION_MODES.map(modeLabel)).toEqual(["Ask", "Accept edits", "Auto", "Plan", "Read only", "Allow all"]);
    expect(modeToneClass("auto")).toBe("text-warning");
    expect(modeToneClass("allowAll")).toBe("text-danger");
    expect(modeToneClass("ask")).toBe("");
  });

  it("remembers the last mode for each project, but never Allow all", () => {
    localStorage.clear();
    expect(savedMode("key-app")).toBe("ask");
    saveMode("key-app", "acceptEdits");
    saveMode("key-site", "plan");
    expect(savedMode("key-app")).toBe("acceptEdits");
    expect(savedMode("key-site")).toBe("plan");
    // Allow all keeps the mode saved before it.
    saveMode("key-app", "allowAll");
    expect(savedMode("key-app")).toBe("acceptEdits");
  });

  it("starts in Ask when the saved mode is unknown or Allow all", () => {
    localStorage.clear();
    localStorage.setItem("automatic.agentSessions.mode.key-app", "yolo");
    expect(savedMode("key-app")).toBe("ask");
    localStorage.setItem("automatic.agentSessions.mode.key-app", "allowAll");
    expect(savedMode("key-app")).toBe("ask");
  });
});

describe("verbosity", () => {
  const tool: TranscriptEntry = {
    kind: "tool",
    toolCallId: "t1",
    name: "Bash",
    title: "ls",
    status: "failed",
    output: "",
  };
  const others: TranscriptEntry[] = [
    { kind: "user", text: "hi", attachments: [] },
    { kind: "assistant", text: "hello" },
    { kind: "thought", text: "hmm" },
    { kind: "notice", topic: "problem", text: "The turn failed." },
    { kind: "answers", questions: [{ header: "", question: "Go?", answers: ["Yes"], secret: false }], skipped: false },
  ];

  it("shows every entry at All messages", () => {
    for (const entry of [tool, ...others]) expect(isEntryVisible(entry, "all")).toBe(true);
  });

  it("hides only tool calls, failed ones included, at Hide tool calls", () => {
    expect(isEntryVisible(tool, "hideTools")).toBe(false);
    for (const entry of others) expect(isEntryVisible(entry, "hideTools")).toBe(true);
  });

  it("remembers the chosen verbosity", () => {
    expect(savedVerbosity()).toBe("all");
    saveVerbosity("hideTools");
    expect(savedVerbosity()).toBe("hideTools");
    localStorage.clear();
  });

  it("reads an unknown saved verbosity as All messages", () => {
    localStorage.setItem("automatic.agentSessions.verbosity", "loud");
    expect(savedVerbosity()).toBe("all");
    localStorage.clear();
  });
});

describe("session groups", () => {
  const session = (id: string, running: boolean, activity: SessionSummary["activity"]): SessionSummary => ({
    id,
    agent: "claude",
    project: "p",
    folder: "/p",
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running,
    activity,
    activitySince: running ? "2026-12-07T00:00:00Z" : null,
    backgroundTasks: 0,
  });

  it("shows the groups as needs you, your turn, working, waiting on others, paused, on hold, complete, then earlier", () => {
    expect(SESSION_GROUPS.map((group) => group.key)).toEqual([
      "needsYou",
      "waiting",
      "working",
      "onOthers",
      "paused",
      "onHold",
      "complete",
      "earlier",
    ]);
  });

  it("puts open questions and approvals first, then working, waiting and ended", () => {
    const groups = groupSessions([
      session("ended", false, null),
      session("busy", true, "working"),
      session("ask", true, "question"),
      session("idle", true, "waiting"),
      session("approve", true, "needsApproval"),
    ]);
    const ids = (list: SessionSummary[]) => list.map((s) => s.id);
    expect(ids(groups.needsYou)).toEqual(["ask", "approve"]);
    expect(ids(groups.working)).toEqual(["busy"]);
    expect(ids(groups.waiting)).toEqual(["idle"]);
    expect(ids(groups.earlier)).toEqual(["ended"]);
  });

  it("gives a running session one state, and an ended session none", () => {
    expect(sessionState(session("ended", false, null))).toBeNull();
    expect(sessionState(session("ask", true, "question"))).toBe("needsYou");
    expect(sessionState(session("approve", true, "needsApproval"))).toBe("needsYou");
    expect(sessionState(session("busy", true, "working"))).toBe("working");
    expect(sessionState(session("idle", true, "waiting"))).toBe("waiting");
  });

  it("counts a session with background tasks open as working, unless it needs the user or is set aside", () => {
    const background = { ...session("build", true, "waiting"), backgroundTasks: 1 };
    expect(sessionState(background)).toBe("working");
    expect(sessionDotState(background)).toBe("working");
    expect(groupSessions([background]).working).toEqual([background]);
    expect(countSessions([background])).toEqual({ needsYou: 0, working: 1, waiting: 0, onOthers: 0, total: 1 });
    expect(sessionState({ ...background, awaitedBackgroundTasks: 0 })).toBe("waiting");
    expect(canPause({ ...background, awaitedBackgroundTasks: 0 })).toBe(true);
    expect(sessionState({ ...background, activity: "question" })).toBe("needsYou");
    expect(sessionDotState({ ...background, paused: true })).toBe("paused");
    expect(sessionDotState({ ...background, onHold: true })).toBe("onHold");
    expect(sessionState({ ...background, running: false, activity: null })).toBeNull();
  });

  it("sets a session that awaits an orchestrator's reply apart from the user's turn", () => {
    const asked: SessionSummary = {
      ...session("asked", true, "waiting"),
      wait: { on: "orchestrator", orchestratorId: "o", name: "Test Manager", since: "2026-12-07T01:00:00Z" },
    };
    expect(sessionState(asked)).toBe("onOthers");
    expect(sessionDotState(asked)).toBe("onOthers");
    expect(groupSessions([asked, session("idle", true, "waiting")])).toMatchObject({ onOthers: [asked], waiting: [{ id: "idle" }] });
    expect(countSessions([asked])).toEqual({ needsYou: 0, working: 0, waiting: 0, onOthers: 1, total: 1 });
    expect(waitLabel(asked)).toBe("Waiting on Test Manager");
    expect(waitingSince(asked)).toBe("2026-12-07T01:00:00Z");
    // What the session does now, and what the user set, still win.
    expect(sessionState({ ...asked, activity: "working" })).toBe("working");
    expect(sessionState({ ...asked, activity: "question" })).toBe("needsYou");
    expect(sessionState({ ...asked, backgroundTasks: 1 })).toBe("working");
    expect(sessionDotState({ ...asked, onHold: true })).toBe("onHold");
    expect(sessionDotState({ ...asked, paused: true })).toBe("paused");
    expect(sessionState({ ...asked, running: false, activity: null })).toBeNull();
    expect(waitLabel({ ...asked, activity: "working" })).toBeNull();
  });

  it("gives a session back to the user when the reply can no longer come, and says why", () => {
    const wait: SessionWait = { on: "orchestrator", orchestratorId: "o", name: "Test Manager", since: "2026-12-07T01:00:00Z", reason: "Second in the queue" };
    const asked = { ...session("asked", true, "waiting"), wait };
    expect(waitLabel(asked)).toBe("Waiting on Test Manager. Agent: “Second in the queue”");
    const texts: Record<WaitLoss, string> = {
      paused: "Test Manager is paused",
      wasPaused: "Test Manager was paused before it replied",
      deleted: "Test Manager was deleted",
      cannotReply: "Test Manager may not message this session",
      off: "Orchestrators were turned off before Test Manager replied",
      overdue: "Test Manager has not replied for 30 minutes",
      missed: "A message from Test Manager could not be delivered",
      restarted: "Automatic restarted before Test Manager replied",
    };
    for (const loss of Object.keys(texts) as WaitLoss[]) {
      const lost = { ...asked, waitLost: loss };
      expect(sessionState(lost)).toBe("waiting");
      expect(waitLabel(lost)).toBe(texts[loss]);
      expect(waitingSince(lost)).toBe("2026-12-07T00:00:00Z");
    }
  });

  it("sets a session that waits for its turn in a queue apart from the user's turn, with its place", () => {
    const queued: SessionSummary = {
      ...session("queued", true, "waiting"),
      wait: { on: "queue", queueId: "q1", name: "Tests and builds", since: "2026-12-07T01:00:00Z" },
      queuePlace: 1,
    };
    expect(sessionState(queued)).toBe("onOthers");
    expect(groupSessions([queued]).onOthers).toEqual([queued]);
    expect(waitLabel(queued)).toBe("First in Tests and builds");
    expect(waitLabel({ ...queued, queuePlace: null })).toBe("Waiting in Tests and builds");
    expect(waitingSince(queued)).toBe("2026-12-07T01:00:00Z");
    // What the session does now, and what the user set, still win.
    expect(sessionState({ ...queued, activity: "working" })).toBe("working");
    expect(sessionState({ ...queued, activity: "question" })).toBe("needsYou");
    expect(sessionDotState({ ...queued, paused: true })).toBe("paused");
    expect(sessionState({ ...queued, running: false, activity: null })).toBeNull();
    expect(waitLabel({ ...queued, activity: "working" })).toBeNull();
  });

  it("believes an agent that says it needs the user, also while a task runs", () => {
    const asks = { ...session("asks", true, "waiting"), wait: { on: "user", reason: "Pick a colour" } as const };
    expect(sessionState(asks)).toBe("waiting");
    expect(sessionState({ ...asks, backgroundTasks: 1 })).toBe("waiting");
    expect(sessionState({ ...asks, activity: "working" })).toBe("working");
    expect(waitLabel(asks)).toBe("Agent: “Pick a colour”");
    expect(waitLabel(session("idle", true, "waiting"))).toBeNull();
  });

  it("gives the dot the session's state, or On hold when the user held it", () => {
    expect(sessionDotState(session("busy", true, "working"))).toBe("working");
    expect(sessionDotState(session("ask", true, "question"))).toBe("needsYou");
    expect(sessionDotState(session("idle", true, "waiting"))).toBe("waiting");
    expect(sessionDotState(session("ended", false, null))).toBeNull();
    expect(sessionDotState({ ...session("held", true, "working"), onHold: true })).toBe("onHold");
    expect(sessionDotState({ ...session("held-ended", false, null), onHold: true })).toBe("onHold");
  });

  it("picks the most urgent state, with waiting above working and waiting on others last", () => {
    expect(mostUrgentState(["onOthers", "working"])).toBe("working");
    expect(mostUrgentState(["onOthers", null])).toBe("onOthers");
    expect(mostUrgentState(["working", "waiting"])).toBe("waiting");
    expect(mostUrgentState(["working", null, "needsYou"])).toBe("needsYou");
    expect(mostUrgentState(["working"])).toBe("working");
    expect(mostUrgentState([null, null])).toBeNull();
    expect(mostUrgentState([])).toBeNull();
  });

  it("labels only what needs the user", () => {
    expect(attentionLabel("question")).toBe("Question");
    expect(attentionLabel("needsApproval")).toBe("Approval needed");
    expect(attentionLabel("working")).toBeNull();
    expect(attentionLabel(null)).toBeNull();
  });
});

describe("orchestrated work in the session list", () => {
  const session = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
    id,
    agent: "claude",
    project: "k1",
    folder: "/k1",
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running: true,
    activity: "waiting",
    activitySince: "2026-12-07T00:00:00Z",
    backgroundTasks: 0,
    ...over,
  });
  const ids = (list: SessionSummary[]) => list.map((s) => s.id);

  it("lists work waiting on review or a merge as working, unless it needs the user or is held", () => {
    const groups = groupSessions([
      session("in-review", { workStage: "review" }),
      session("queued", { workStage: "mergeQueue" }),
      session("merged-idle", { workStage: "done" }),
      session("asks", { workStage: "review", activity: "question" }),
      session("held", { workStage: "mergeQueue", onHold: true }),
      session("ended", { workStage: "review", running: false, activity: null }),
      session("idle"),
    ]);
    expect(ids(groups.working)).toEqual(["in-review", "queued"]);
    expect(ids(groups.waiting)).toEqual(["merged-idle", "idle"]);
    expect(ids(groups.needsYou)).toEqual(["asks"]);
    expect(ids(groups.onHold)).toEqual(["held"]);
    expect(ids(groups.earlier)).toEqual(["ended"]);
  });

  it("gives staged work the Working state everywhere: dot, counts and project ranking", () => {
    const staged = session("staged", { workStage: "review" });
    expect(sessionState(staged)).toBe("working");
    expect(sessionDotState(staged)).toBe("working");
    expect(sessionState(session("queued", { workStage: "mergeQueue" }))).toBe("working");
    expect(sessionState(session("merged", { workStage: "done" }))).toBe("waiting");
    expect(sessionState(session("asks", { workStage: "review", activity: "needsApproval" }))).toBe("needsYou");
    expect(countSessions([staged, session("idle")])).toEqual({ needsYou: 0, working: 1, waiting: 1, onOthers: 0, total: 2 });
    const ranked = groupSessionsByProject(
      [session("a", { project: "k1", workStage: "review" }), session("b", { project: "k2" })],
      (key) => key,
    );
    expect(ranked.map((g) => [g.project, g.state])).toEqual([
      ["k2", "waiting"],
      ["k1", "working"],
    ]);
  });

  it("labels each stage for its badge", () => {
    expect(WORK_STAGE_LABELS).toEqual({ review: "In review", mergeQueue: "Ready to merge", done: "Merged" });
  });

  it("groups by orchestrator in first-seen order, then removed orchestrators together, then the user's own", () => {
    const names: Record<string, string> = { a: "Alpha", b: "Beta" };
    const groups = groupSessionsByOrchestrator(
      [
        session("mine-1"),
        session("b-1", { orchestratorId: "b" }),
        session("gone-1", { orchestratorId: "gone-1" }),
        session("a-1", { orchestratorId: "a" }),
        session("b-2", { orchestratorId: "b" }),
        session("gone-2", { orchestratorId: "gone-2" }),
        session("mine-2", { orchestratorId: null }),
      ],
      (id) => names[id] ?? null,
    );
    expect(groups.map((g) => [g.kind, g.kind === "orchestrator" ? g.name : null, ids(g.sessions)])).toEqual([
      ["orchestrator", "Beta", ["b-1", "b-2"]],
      ["orchestrator", "Alpha", ["a-1"]],
      ["removed", null, ["gone-1", "gone-2"]],
      ["user", null, ["mine-1", "mine-2"]],
    ]);
    expect(groupSessionsByOrchestrator([session("x", { orchestratorId: "a" })], (id) => names[id] ?? null).map((g) => g.kind)).toEqual([
      "orchestrator",
    ]);
  });

  it("nests a reviewer under its author, and leaves an orphan reviewer on its own", () => {
    const { top, reviewersOf } = nestReviewers([
      session("review-1", { reviews: "author" }),
      session("author"),
      session("orphan", { reviews: "archived-author" }),
      session("review-2", { reviews: "author" }),
      session("self", { reviews: "self" }),
    ]);
    expect(ids(top)).toEqual(["author", "orphan", "self"]);
    expect(ids(reviewersOf.get("author") ?? [])).toEqual(["review-1", "review-2"]);
    expect(reviewersOf.has("archived-author")).toBe(false);
  });

  it("links an author with every reviewer of its work, from either end", () => {
    const list = [session("author"), session("r1", { reviews: "author" }), session("r2", { reviews: "author" }), session("other")];
    expect([...linkedSessionIds(list[0]!, list)].sort()).toEqual(["author", "r1", "r2"]);
    expect([...linkedSessionIds(list[1]!, list)].sort()).toEqual(["author", "r1", "r2"]);
    expect([...linkedSessionIds(list[3]!, list)]).toEqual(["other"]);
  });
});

describe("grouping by project", () => {
  const session = (id: string, project: string, running = false, activity: SessionSummary["activity"] = null): SessionSummary => ({
    id,
    agent: "claude",
    project,
    folder: `/${project}`,
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running,
    activity,
    activitySince: running ? "2026-12-07T00:00:00Z" : null,
    backgroundTasks: 0,
  });
  const names: Record<string, string> = { k1: "Zeta", k2: "Alpha", k3: "Mid", k4: "Beta" };
  const name = (key: string) => names[key] ?? key;

  it("ranks projects by their most urgent session, then by name, keeping session order", () => {
    const groups = groupSessionsByProject(
      [
        session("a1", "k2"),
        session("z1", "k1", true, "working"),
        session("m1", "k3", true, "question"),
        session("z2", "k1", true, "waiting"),
        session("a2", "k2"),
        session("b1", "k4"),
      ],
      name,
    );
    expect(groups.map((g) => [g.name, g.state])).toEqual([
      ["Mid", "needsYou"],
      ["Zeta", "waiting"],
      ["Alpha", null],
      ["Beta", null],
    ]);
    expect(groups[1]!.sessions.map((s) => s.id)).toEqual(["z1", "z2"]);
    expect(groups[2]!.sessions.map((s) => s.id)).toEqual(["a1", "a2"]);
  });

  it("does not rank a project by its paused sessions", () => {
    const paused = { ...session("p1", "k2", true, "waiting"), paused: true };
    const groups = groupSessionsByProject([paused, session("w1", "k1", true, "working")], name);
    expect(groups.map((g) => [g.name, g.state, g.sessions.length])).toEqual([
      ["Zeta", "working", 1],
      ["Alpha", null, 1],
    ]);
  });

  it("returns no groups for no sessions", () => {
    expect(groupSessionsByProject([], name)).toEqual([]);
  });

  it("gives a project the same pill colour every time, and uses all twelve colours", () => {
    expect(projectPillClass("automatic-app")).toBe(projectPillClass("automatic-app"));
    const colours = new Set(Array.from({ length: 200 }, (_, i) => projectPillClass(`project-${i}`)));
    expect(colours.size).toBe(12);
    for (const colour of colours) expect(colour).toMatch(/^bg-(chart-[a-z]+|project-[1-6])\/20$/);
  });

  it("remembers the grouping, and reads an unknown one as Status", () => {
    localStorage.clear();
    expect(savedGrouping()).toBe("status");
    saveGrouping("project");
    expect(savedGrouping()).toBe("project");
    localStorage.setItem("automatic.agentSessions.grouping", "agent");
    expect(savedGrouping()).toBe("status");
    localStorage.clear();
  });
});

describe("archived sessions", () => {
  const listed = (running: boolean, activity: SessionSummary["activity"]): SessionSummary => ({
    id: "0e3f5a52-6d7a-4a43-9c3c-0b3a8f1f2c11",
    agent: "claude",
    project: "p",
    folder: "/p",
    title: "t",
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running,
    activity,
    activitySince: null,
    backgroundTasks: 0,
  });

  it("keeps an ended archived session under Archived", () => {
    expect(isArchivedSession({ ...listed(false, null), archived: true })).toBe(true);
  });

  it("never keeps a running session out of view, archived or not", () => {
    expect(isArchivedSession({ ...listed(true, "question"), archived: true })).toBe(false);
  });

  it("treats a session saved before archiving existed as not archived", () => {
    expect(isArchivedSession(listed(false, null))).toBe(false);
  });
});

describe("paused sessions", () => {
  const base: SessionSummary = {
    id: "s", agent: "claude", project: "p", folder: "/p", title: null, agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z", updatedAt: "2026-12-07T00:00:00Z",
    running: true, activity: "waiting", activitySince: null, backgroundTasks: 0, paused: true,
  };

  it("puts a paused session in Paused, running or ended, unless it needs the user or is held", () => {
    const groups = groupSessions([
      { ...base, id: "idle" },
      { ...base, id: "pausing", activity: "working" },
      { ...base, id: "ended", running: false, activity: null, completeOverride: true },
      { ...base, id: "asks", activity: "needsApproval" },
      { ...base, id: "held", onHold: true },
    ]);
    expect(groups.paused.map((s) => s.id)).toEqual(["idle", "pausing", "ended"]);
    expect(groups.needsYou.map((s) => s.id)).toEqual(["asks"]);
    expect(groups.onHold.map((s) => s.id)).toEqual(["held"]);
  });

  it("shows the Paused dot, says Pausing while work goes on, and leaves the state counts", () => {
    expect(sessionDotState(base)).toBe("paused");
    expect(sessionDotState({ ...base, activity: "question" })).toBe("needsYou");
    expect(sessionDotState({ ...base, onHold: true })).toBe("onHold");
    expect(pauseLabel(base)).toBe("Paused");
    expect(pauseLabel({ ...base, activity: "working" })).toBe("Pausing");
    expect(countSessions([base])).toEqual({ needsYou: 0, working: 0, waiting: 0, onOthers: 0, total: 1 });
    expect(isSetAside({ ...base, activity: "question" })).toBe(false);
  });

  it("offers Pause only for a session with work that is not set aside", () => {
    const working: SessionSummary = { ...base, paused: false, activity: "working" };
    expect(canPause(working)).toBe(true);
    expect(canPause({ ...working, activity: "waiting", backgroundTasks: 1 })).toBe(true);
    expect(canPause({ ...working, activity: "waiting" })).toBe(false);
    expect(canPause({ ...working, activity: "waiting", retryPending: true })).toBe(true);
    expect(canPause({ ...working, paused: true })).toBe(false);
    expect(canPause({ ...working, onHold: true })).toBe(false);
    expect(canPause({ ...working, running: false })).toBe(false);
  });

  it("shows the pause message as Automatic's", () => {
    const view = applyEvent(EMPTY_SESSION, { type: "userPrompt", text: "Pause", origin: { kind: "pause" } });
    expect(view.entries).toEqual([{ kind: "orchestrator", text: "Pause", name: "Automatic" }]);
    expect(view.paused).toBe(true);
    expect(applyEvent(view, { type: "turnStarted" }).paused).toBe(true);
    expect(applyEvent(view, { type: "userPrompt", text: "hi" }).paused).toBe(false);
  });
});

describe("bulk pause and stop", () => {
  it("stops a session with a turn in progress or a retry waiting, and no other", () => {
    expect(canStopTurn(sessionFixture("a", "app", { turnActive: true }))).toBe(true);
    expect(canStopTurn(sessionFixture("b", "app", { activity: "waiting" }))).toBe(false);
    expect(canStopTurn(sessionFixture("c", "app", { running: false }))).toBe(false);
    expect(canStopTurn(sessionFixture("d", "app", { activity: "waiting", retryPending: true }))).toBe(true);
  });

  it("leaves out a session whose turn has ended while a subagent still runs", () => {
    expect(canStopTurn(sessionFixture("e", "app", { turnActive: false, runningSubagents: ["s1"] }))).toBe(false);
  });

  it("pauses only the sessions Pause offers", () => {
    const shown = [
      sessionFixture("a", "app"),
      sessionFixture("b", "app", { paused: true }),
      sessionFixture("c", "app", { activity: "waiting" }),
      sessionFixture("d", "app", { onHold: true }),
    ];
    expect(pauseAllTargets(shown, [], null)).toEqual({ sessionIds: ["a"], orchestratorIds: [] });
  });

  it("stops only the sessions with a turn running", () => {
    const shown = [
      sessionFixture("a", "app", { turnActive: true }),
      sessionFixture("b", "app", { activity: "waiting" }),
      sessionFixture("c", "app", { paused: true, turnActive: true }),
    ];
    expect(stopAllTargets(shown, [], null)).toEqual({ sessionIds: ["a", "c"], orchestratorIds: [] });
  });

  it("pauses the running orchestrators in scope, and leaves their workers to the orchestrator", () => {
    const orchestrators = [
      orchestratorFixture("o1", ["app"]),
      orchestratorFixture("o2", ["docs"]),
      orchestratorFixture("o3", ["app"], { paused: true }),
    ];
    const shown = [sessionFixture("a", "app", { orchestratorId: "o1" }), sessionFixture("b", "app")];
    expect(pauseAllTargets(shown, orchestrators, new Set(["app"]))).toEqual({ sessionIds: ["b"], orchestratorIds: ["o1"] });
  });

  it("pauses every running orchestrator when there is no scope", () => {
    const orchestrators = [orchestratorFixture("o1", ["app"]), orchestratorFixture("o2", ["docs"])];
    expect(stopAllTargets([], orchestrators, null)).toEqual({ sessionIds: [], orchestratorIds: ["o1", "o2"] });
  });

  it("says what a bulk action does and how many it reaches", () => {
    const pause = bulkConfirmText("pause", { sessionIds: ["a", "b"], orchestratorIds: ["o1"] });
    expect(pause.title).toBe("Pause 2 sessions and 1 orchestrator?");
    expect(pause.okLabel).toBe("Pause all");
    expect(pause.message).toContain("Each session finishes its current step, then waits.");
    expect(pause.message).toContain("Each orchestrator ends its run");
    const stop = bulkConfirmText("stop", { sessionIds: ["a"], orchestratorIds: [] });
    expect(stop.title).toBe("Stop 1 session?");
    expect(stop.okLabel).toBe("Stop all");
    expect(stop.message).toBe("Each running turn is cut off. The sessions stay open.");
  });
});

describe("sessions on hold", () => {
  const session = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
    id,
    agent: "claude",
    project: "p",
    folder: "/p",
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
    backgroundTasks: 0,
    ...over,
  });
  const ids = (list: SessionSummary[]) => list.map((s) => s.id);

  it("keeps a held session in On hold, whether or not it is running", () => {
    const groups = groupSessions([
      session("parked", { onHold: true }),
      session("parked-running", {
        onHold: true,
        running: true,
        activity: "waiting",
        activitySince: "2026-12-07T00:00:00Z",
        backgroundTasks: 0,
      }),
      session("ended"),
    ]);
    expect(ids(groups.onHold)).toEqual(["parked", "parked-running"]);
    expect(ids(groups.waiting)).toEqual([]);
    expect(ids(groups.earlier)).toEqual(["ended"]);
  });

  it("treats a session saved before holds existed as not held", () => {
    expect(ids(groupSessions([session("old")]).earlier)).toEqual(["old"]);
  });
});

describe("complete sessions", () => {
  const session = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
    id,
    agent: "claude",
    project: "p",
    folder: "/p",
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
    backgroundTasks: 0,
    ...over,
  });
  const ids = (list: SessionSummary[]) => list.map((s) => s.id);
  const running = { running: true, activity: "waiting" as const, activitySince: "2026-12-07T00:00:00Z" };

  it("counts a session as complete when its work is merged or finished, unless marked otherwise", () => {
    expect(isCompleteSession(session("merged", { workState: "merged" }))).toBe(true);
    expect(isCompleteSession(session("finished", { workState: "finished" }))).toBe(true);
    expect(isCompleteSession(session("unmerged", { workState: "unmerged" }))).toBe(false);
    expect(isCompleteSession(session("none"))).toBe(false);
    expect(isCompleteSession(session("reopened", { workState: "merged", completeOverride: false }))).toBe(false);
    expect(isCompleteSession(session("marked", { workState: "unmerged", completeOverride: true }))).toBe(true);
  });

  it("groups an ended complete session under Complete, above Earlier", () => {
    const groups = groupSessions([
      session("done", { workState: "finished" }),
      session("open", { workState: "unmerged" }),
    ]);
    expect(ids(groups.complete)).toEqual(["done"]);
    expect(ids(groups.earlier)).toEqual(["open"]);
  });

  it("keeps a running complete session in its running group", () => {
    const groups = groupSessions([session("busy", { workState: "merged", ...running, activity: "working" })]);
    expect(ids(groups.working)).toEqual(["busy"]);
    expect(ids(groups.complete)).toEqual([]);
  });

  it("keeps a held complete session on hold", () => {
    const groups = groupSessions([session("parked", { workState: "finished", onHold: true })]);
    expect(ids(groups.onHold)).toEqual(["parked"]);
    expect(ids(groups.complete)).toEqual([]);
  });

  it("moves a complete session back to Earlier when the user marks it not complete", () => {
    const groups = groupSessions([session("reopened", { workState: "finished", completeOverride: false })]);
    expect(ids(groups.earlier)).toEqual(["reopened"]);
    expect(ids(groups.complete)).toEqual([]);
  });
});

describe("questions", () => {
  const single: Question = {
    id: "0",
    header: "Colour",
    question: "Which colour?",
    options: [
      { label: "Red", description: null },
      { label: "Blue", description: null },
    ],
    multiSelect: false,
    allowOther: true,
    secret: false,
  };
  const multi: Question = { ...single, id: "1", question: "Which days?", multiSelect: true };
  const empty = { chosen: [], other: "" };

  it("drops what was open when the app restarted, but keeps a question answered by message", () => {
    const options = [{ id: "allow", label: "Allow", allows: true }];
    const view = replay([
      { type: "turnStarted" },
      { type: "permissionRequested", requestId: "p1", title: "Run?", detail: "", reason: null, options, complete: true },
      { type: "questionAsked", requestId: "q1", questions: [single], answerAsMessage: false },
      { type: "questionAsked", requestId: "q2", questions: [single], answerAsMessage: true },
      { type: "resumedAfterRestart" },
      { type: "started", agentSessionId: "a", model: null },
    ]);
    expect(view.turnActive).toBe(false);
    expect(view.exited).toBe(false);
    expect(view.permissions).toEqual([]);
    expect(view.questions.map((q) => q.requestId)).toEqual(["q2"]);
    expect(view.entries[view.entries.length - 1]).toMatchObject({ kind: "notice", topic: "resumed" });
  });

  it("opens a card on questionAsked and closes it on permissionResolved or exit", () => {
    let view = applyEvent(EMPTY_SESSION, { type: "questionAsked", requestId: "q1", questions: [single], answerAsMessage: true });
    expect(view.questions).toEqual([{ requestId: "q1", questions: [single], answerAsMessage: true }]);
    // A question answered by message stays open after the turn.
    expect(applyEvent(view, { type: "turnEnded", stop: "completed", message: null }).questions).toHaveLength(1);
    expect(applyEvent(view, { type: "permissionResolved", requestId: "q1" }).questions).toEqual([]);
    view = applyEvent(view, { type: "exited", code: 0 });
    expect(view.questions).toEqual([]);
  });

  it("keeps the questions and answers in the transcript after the card closes", () => {
    const answered = { header: "Colour", question: "Which colour?", answers: ["Red"], secret: false };
    const view = replay([
      { type: "messageChunk", text: "Before. " },
      { type: "questionAsked", requestId: "q1", questions: [single], answerAsMessage: false },
      { type: "questionAnswered", requestId: "q1", questions: [answered], skipped: false },
      { type: "permissionResolved", requestId: "q1" },
      { type: "messageChunk", text: "After." },
    ]);
    expect(view.questions).toEqual([]);
    expect(view.entries).toEqual([
      { kind: "assistant", text: "Before. " },
      { kind: "answers", questions: [answered], skipped: false },
      { kind: "assistant", text: "After." },
    ]);
  });

  it("keeps one choice for a single-select question and several for multi-select", () => {
    let draft = toggleChoice(single, empty, "Red");
    draft = toggleChoice(single, draft, "Blue");
    expect(draft.chosen).toEqual(["Blue"]);
    expect(typeOther(single, draft, "Green")).toEqual({ chosen: [], other: "Green" });

    let many = toggleChoice(multi, empty, "Red");
    many = toggleChoice(multi, many, "Blue");
    many = toggleChoice(multi, many, "Red");
    expect(many.chosen).toEqual(["Blue"]);
    expect(typeOther(multi, many, "Green")).toEqual({ chosen: ["Blue"], other: "Green" });
  });

  it("is ready to send only when every question has an answer", () => {
    expect(draftAnswers([single, multi], { "0": { chosen: ["Red"], other: "" } })).toBeNull();
    expect(draftAnswers([single], { "0": { chosen: [], other: "  " } })).toBeNull();
    expect(
      draftAnswers([single, multi], {
        "0": { chosen: [], other: " Green " },
        "1": { chosen: ["Red"], other: "Blue" },
      }),
    ).toEqual({ "0": ["Green"], "1": ["Red", "Blue"] });
  });
});

describe("model switch confirmation", () => {
  beforeEach(() => localStorage.clear());

  it("asks until turned off, and only once the session has a message", () => {
    expect(confirmsContextResend()).toBe(true);
    stopConfirmingContextResend();
    expect(confirmsContextResend()).toBe(false);
    expect(hasConversation(EMPTY_SESSION)).toBe(false);
    expect(hasConversation(replay([{ type: "userPrompt", text: "hi" }]))).toBe(true);
  });
});

/** A context use with no breakdown. */
function bare(usedTokens: number, maxTokens: number): ContextUsage {
  return { usedTokens, maxTokens, parts: [], autoCompactAt: null };
}

describe("the CLI's default choice", () => {
  const sol: ModelOption = { id: "sol", label: "Sol", group: null, effortKind: "effort", efforts: ["low", "medium"], isDefault: true, defaultEffort: "medium" };
  const astra: ModelOption = { id: "astra", label: "Astra", group: null, effortKind: "effort", efforts: ["high"], isDefault: false, defaultEffort: "high" };
  const opus: ModelOption = { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null };
  const none = { model: null, effort: null };

  it("prefers the settings, then the marked default, then the last reported model", () => {
    expect(cliDefaultChoice([opus], { model: "sonnet", effort: "high" }, "claude-opus-5-5", null)).toEqual({
      model: "sonnet",
      effort: "high",
    });
    expect(cliDefaultChoice([sol, astra], none, "astra", null)).toEqual({ model: "sol", effort: "medium" });
    expect(cliDefaultChoice([opus], none, "claude-opus-5-5", null)).toEqual({ model: "claude-opus-5-5", effort: null });
    expect(cliDefaultChoice([opus], none, null, null)).toEqual(none);
  });

  it("takes the default effort of the chosen model", () => {
    expect(cliDefaultChoice([sol, astra], none, null, "astra")).toEqual({ model: "sol", effort: "high" });
  });
});

describe("new session defaults", () => {
  beforeEach(() => localStorage.clear());

  const opus: ModelOption = { id: "opus", label: "Opus", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null };
  const haiku: ModelOption = { id: "haiku", label: "Haiku", group: null, effortKind: "effort", efforts: ["low", "high"], isDefault: false, defaultEffort: null };
  const models = [opus, haiku];
  const global: SessionDefaults = {
    agent: "codex",
    claude: { model: "opus", effort: "high" },
    codex: { model: "gpt", effort: null },
    cursor: { model: null, effort: null },
    permission_mode: "plan",
    worktree: true,
  };

  it("falls back to the CLI's default, Ask, Claude Code and the project folder", () => {
    expect(resolveStart([])).toEqual(FALLBACK_SESSION_DEFAULTS);
    expect(resolveStart([{}, {}])).toEqual(FALLBACK_SESSION_DEFAULTS);
  });

  it("takes each value from the first layer that sets it", () => {
    const resolved = resolveStart([{ permission_mode: "acceptEdits", claude: { model: "haiku" } }, global]);
    expect(resolved.permission_mode).toBe("acceptEdits");
    expect(resolved.agent).toBe("codex");
    expect(resolved.worktree).toBe(true);
    expect(resolved.claude.model).toBe("haiku");
    expect(resolved.codex).toEqual({ model: "gpt", effort: null });
  });

  it("lets a layer between the last pick and the global default take over", () => {
    const project = { claude: { model: "haiku", effort: "low" }, worktree: false };
    const resolved = resolveStart([{}, project, global]);
    expect(resolved.claude).toEqual({ model: "haiku", effort: "low" });
    expect(resolved.worktree).toBe(false);
    expect(resolved.agent).toBe("codex");
  });

  it("keeps an effort with its own model", () => {
    // The last pick names Haiku with no effort: Opus's high must not carry over.
    expect(resolveStart([{ claude: { model: "haiku" } }, global]).claude).toEqual({ model: "haiku", effort: null });
    // The same model in a later layer gives its effort.
    expect(resolveStart([{ claude: { model: "opus" } }, global]).claude).toEqual({ model: "opus", effort: "high" });
    // A chosen "CLI default" model is a choice too.
    expect(resolveStart([{ claude: { model: null } }, global]).claude).toEqual({ model: null, effort: null });
  });

  it("never starts in Allow all", () => {
    expect(resolveStart([{ permission_mode: "allowAll" }, global]).permission_mode).toBe("plan");
    expect(resolveStart([{ permission_mode: "allowAll" }]).permission_mode).toBe("ask");
  });

  it("starts a project with no last pick on the global default", () => {
    expect(startingChoice("key-app", "claude", models, [global])).toEqual({ model: "opus", effort: "high" });
    expect(savedMode("key-app", [global])).toBe("plan");
    // Without the global layer, the old fallbacks hold.
    expect(startingChoice("key-app", "claude", models)).toEqual({ model: null, effort: null });
    expect(savedMode("key-app")).toBe("ask");
  });

  it("lets the project's last pick win over the global default", () => {
    saveModel("key-app", "claude", "haiku");
    saveEffort("key-app", "claude", "haiku", "low");
    saveMode("key-app", "acceptEdits");
    expect(startingChoice("key-app", "claude", models, [global])).toEqual({ model: "haiku", effort: "low" });
    expect(savedMode("key-app", [global])).toBe("acceptEdits");
    // Another project still starts on the global default.
    expect(startingChoice("key-site", "claude", models, [global])).toEqual({ model: "opus", effort: "high" });
  });

  it("keeps a picked Default effort over the global default's effort", () => {
    saveModel("key-app", "claude", "opus");
    saveEffort("key-app", "claude", "opus", null);
    expect(startingChoice("key-app", "claude", models, [global])).toEqual({ model: "opus", effort: null });
    expect(savedEffort("key-app", "claude", "opus")).toBeNull();
  });

  it("reads a Default effort saved the old way, by a removed entry, as Default", () => {
    saveModel("key-app", "claude", "opus");
    localStorage.removeItem(`automatic.agentSessions.effort:${JSON.stringify(["key-app", "claude", "opus"])}`);
    expect(startingChoice("key-app", "claude", models, [global])).toEqual({ model: "opus", effort: null });
  });

  it("passes over a last pick the model list no longer offers", () => {
    saveModel("key-app", "claude", "gone");
    saveEffort("key-app", "claude", "gone", "low");
    expect(startingChoice("key-app", "claude", models, [global])).toEqual({ model: "opus", effort: "high" });
    // Until the list loads, nothing is offered, so the chat starts on the CLI's default.
    expect(startingChoice("key-app", "claude", [], [global])).toEqual({ model: null, effort: null });
  });

  it("gives a picked model the global default's effort when the project has none for it", () => {
    expect(choiceForModel("key-app", "claude", "opus", models, [global])).toEqual({ model: "opus", effort: "high" });
    expect(choiceForModel("key-app", "claude", "haiku", models, [global])).toEqual({ model: "haiku", effort: null });
    saveEffort("key-app", "claude", "opus", "low");
    expect(choiceForModel("key-app", "claude", "opus", models, [global])).toEqual({ model: "opus", effort: "low" });
  });

  it("reads a project's last picks as a layer, leaving agent and Where to later layers", () => {
    expect(lastPickLayer("key-app")).toEqual({});
    saveModel("key-app", "codex", null);
    saveMode("key-app", "auto");
    expect(lastPickLayer("key-app")).toEqual({ codex: { model: null, effort: null }, permission_mode: "auto" });
  });

  it("parses the stored defaults, replacing anything unexpected", () => {
    expect(parseSessionDefaults(undefined)).toEqual(FALLBACK_SESSION_DEFAULTS);
    expect(parseSessionDefaults("claude")).toEqual(FALLBACK_SESSION_DEFAULTS);
    expect(parseSessionDefaults(global)).toEqual(global);
    expect(parseSessionDefaults({ ...global, work_type: "bug-fix" })).toEqual({ ...global, work_type: "bug-fix" });
    expect(
      parseSessionDefaults({
        agent: "gemini",
        claude: { model: 4, effort: "" },
        codex: null,
        permission_mode: "allowAll",
        worktree: "yes",
        work_type: "../Bug fix",
      }),
    ).toEqual(FALLBACK_SESSION_DEFAULTS);
  });
});

describe("unsent messages", () => {
  beforeEach(() => {
    localStorage.clear();
    sessionStorage.clear();
  });

  it("keeps each project's text and files apart", () => {
    expect(savedDraft("key-app")).toEqual({ text: "", files: [] });
    saveDraft("key-app", { text: "fix the build", files: ["/tmp/log.txt"] });
    saveDraft("key-site", { text: "new page", files: [] });
    expect(savedDraft("key-app")).toEqual({ text: "fix the build", files: ["/tmp/log.txt"] });
    expect(savedDraft("key-site")).toEqual({ text: "new page", files: [] });
  });

  it("keeps the text for good and the files for this run of the app", () => {
    saveDraft("key-app", { text: "fix the build", files: ["/tmp/log.txt"] });
    expect(localStorage.getItem("automatic.agentSessions.draft.key-app")).toBe("fix the build");
    expect(sessionStorage.getItem("automatic.agentSessions.draftFiles.key-app")).toBe('["/tmp/log.txt"]');
    expect(localStorage.getItem("automatic.agentSessions.draftFiles.key-app")).toBeNull();
  });

  it("forgets an empty message", () => {
    saveDraft("key-app", { text: "fix the build", files: ["/tmp/log.txt"] });
    saveDraft("key-app", { text: "", files: [] });
    expect(localStorage.getItem("automatic.agentSessions.draft.key-app")).toBeNull();
    expect(sessionStorage.getItem("automatic.agentSessions.draftFiles.key-app")).toBeNull();
  });

  it("ignores saved files it cannot read", () => {
    sessionStorage.setItem("automatic.agentSessions.draftFiles.key-app", "not json");
    sessionStorage.setItem("automatic.agentSessions.draftFiles.key-site", '[1, "/tmp/a"]');
    expect(savedDraft("key-app").files).toEqual([]);
    expect(savedDraft("key-site").files).toEqual([]);
  });
});

describe("sessionsForProjects", () => {
  const session = (id: string, project: string): SessionSummary => ({
    id,
    agent: "claude",
    project,
    folder: "/p",
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
    backgroundTasks: 0,
  });
  const names: Record<string, string> = { "key-a": "Alpha", "key-b": "Beta" };
  const projectName = (key: string) => names[key] ?? key;

  it("keeps the sessions of the given projects, by key or by the name a legacy session saved", () => {
    const sessions = [session("1", "key-a"), session("2", "Alpha"), session("3", "key-b"), session("4", "Gone")];
    const ids = sessionsForProjects(sessions, new Set(["key-a"]), projectName).map((s) => s.id);
    expect(ids).toEqual(["1", "2"]);
  });

  it("keeps nothing for no projects", () => {
    expect(sessionsForProjects([session("1", "key-a")], new Set(), projectName)).toEqual([]);
  });
});

describe("countSessions", () => {
  const session = (id: string, over: Partial<SessionSummary> = {}): SessionSummary => ({
    id,
    agent: "claude",
    project: "p",
    folder: "/p",
    title: id,
    agentSessionId: null,
    startedAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    running: false,
    activity: null,
    activitySince: null,
    backgroundTasks: 0,
    ...over,
  });
  const live = (id: string, activity: SessionSummary["activity"], over: Partial<SessionSummary> = {}) =>
    session(id, { running: true, activity, activitySince: "2026-12-07T00:00:00Z", ...over });

  it("says what a session between turns waits on while its background tasks run", () => {
    expect(backgroundTasksLabel(live("one", "waiting", { backgroundTasks: 1 }))).toBe("Waiting on background task");
    expect(backgroundTasksLabel(live("two", "waiting", { backgroundTasks: 2 }))).toBe("Waiting on 2 background tasks");
    expect(backgroundTasksLabel(live("none", "waiting"))).toBeNull();
    // Tasks the agent does not wait for, such as a dev server.
    const servers = { backgroundTasks: 2, awaitedBackgroundTasks: 0 };
    expect(backgroundTasksLabel(live("servers", "waiting", servers))).toBe("2 background tasks running");
    expect(backgroundTasksLabel(live("server", "waiting", { ...servers, backgroundTasks: 1 }))).toBe("1 background task running");
    expect(backgroundTasksLabel(live("both", "waiting", { ...servers, awaitedBackgroundTasks: 1 }))).toBe("Waiting on background task");
    // Mid-turn or asking, the row already says what the session does.
    expect(backgroundTasksLabel(live("busy", "working", { backgroundTasks: 1 }))).toBeNull();
    expect(backgroundTasksLabel(live("ask", "question", { backgroundTasks: 1 }))).toBeNull();
    expect(backgroundTasksLabel(session("ended", { backgroundTasks: 1 }))).toBeNull();
  });

  it("counts running sessions by state and every session in the total", () => {
    expect(
      countSessions([
        live("ask", "question"),
        live("approve", "needsApproval"),
        live("busy", "working"),
        live("idle", "waiting"),
        session("ended"),
      ]),
    ).toEqual({ needsYou: 2, working: 1, waiting: 1, onOthers: 0, total: 5 });
  });

  it("leaves held sessions out of the state counts but keeps them in the total", () => {
    expect(countSessions([live("parked", "question", { onHold: true })])).toEqual({
      needsYou: 0,
      working: 0,
      waiting: 0,
      onOthers: 0,
      total: 1,
    });
  });

  it("counts nothing for no sessions", () => {
    expect(countSessions([])).toEqual({ needsYou: 0, working: 0, waiting: 0, onOthers: 0, total: 0 });
  });
});

describe("compaction", () => {
  it("adds a notice with the sizes when the agent reports both", () => {
    const manual = applyEvent(EMPTY_SESSION, { type: "compacted", trigger: "manual", tokensBefore: 19_691, tokensAfter: 6_267 });
    expect(manual.entries).toEqual([
      { kind: "notice", topic: "compacted", text: "Compacted the conversation from 19.7K to 6.3K tokens." },
    ]);
    const auto = applyEvent(EMPTY_SESSION, { type: "compacted", trigger: "auto", tokensBefore: null, tokensAfter: null });
    expect(auto.entries).toEqual([{ kind: "notice", topic: "compacted", text: "The agent compacted the conversation." }]);
  });

  it("is compacting until anything ends the compaction or its turn", () => {
    const active = [{ type: "turnStarted" } as const, { type: "compactingChanged", active: true } as const].reduce(applyEvent, EMPTY_SESSION);
    expect(active.compacting).toBe(true);
    const ends: SessionEvent[] = [
      { type: "compactingChanged", active: false },
      { type: "compacted", trigger: "manual", tokensBefore: null, tokensAfter: null },
      { type: "turnEnded", stop: "cancelled", message: null },
      { type: "exited", code: 0 },
      { type: "resumedAfterRestart", interruptedTurn: true },
    ];
    for (const end of ends) expect(applyEvent(active, end).compacting, end.type).toBe(false);
  });

  it("takes only the bare command with no files as a compaction", () => {
    expect(isCompactCommand(" /compact\n", 0)).toBe(true);
    expect(isCompactCommand("/compact", 1)).toBe(false);
    expect(isCompactCommand("/compact keep the plan", 0)).toBe(false);
    expect(isCompactCommand("/compacted", 0)).toBe(false);
  });

  it("refuses compaction instructions for Codex only", () => {
    expect(compactInstructionsRefusal("codex", "/compact keep the plan")).toMatch(/Codex cannot/);
    expect(compactInstructionsRefusal("codex", "/compact")).toBeNull();
    expect(compactInstructionsRefusal("claude", "/compact keep the plan")).toBeNull();
  });
});

describe("details sidebar width", () => {
  beforeEach(() => localStorage.clear());

  it("clamps to its limits and leaves the conversation its minimum", () => {
    expect(clampDetailsSidebarWidth(100, Infinity)).toBe(DETAILS_SIDEBAR_MIN);
    expect(clampDetailsSidebarWidth(5000, Infinity)).toBe(DETAILS_SIDEBAR_MAX);
    expect(clampDetailsSidebarWidth(900, 1000)).toBe(1000 - SESSION_CONVERSATION_MIN);
    // A row too narrow for both still gives the sidebar its minimum.
    expect(clampDetailsSidebarWidth(500, 500)).toBe(DETAILS_SIDEBAR_MIN);
  });

  it("saves and reads the width, falling back on the default", () => {
    expect(savedDetailsSidebarWidth()).toBe(DETAILS_SIDEBAR_DEFAULT_WIDTH);
    saveDetailsSidebarWidth(640.4);
    expect(savedDetailsSidebarWidth()).toBe(640);
    localStorage.setItem("automatic.agentSessions.detailsSidebarWidth", "wide");
    expect(savedDetailsSidebarWidth()).toBe(DETAILS_SIDEBAR_DEFAULT_WIDTH);
    localStorage.setItem("automatic.agentSessions.detailsSidebarWidth", "99999");
    expect(savedDetailsSidebarWidth()).toBe(DETAILS_SIDEBAR_MAX);
  });
});

describe("archive cleanup", () => {
  const cleanup = (over: Partial<ArchiveCleanup> = {}): ArchiveCleanup => ({
    repository: null,
    folder: "/work/app/.automatic/worktrees/session-x",
    branchName: "session/x",
    worktree: "removed",
    branch: "deleted",
    problem: null,
    keptFiles: [],
    keptFileCount: 0,
    otherBranch: null,
    ...over,
  });

  const wire = {
    folder: "/work/app/.automatic/worktrees/session-x",
    branchName: "session/x",
    worktree: "kept_changes",
    branch: "kept_with_worktree",
    problem: null,
    keptFiles: ["a.txt"],
    keptFileCount: 1,
  };

  const one = (raw: unknown) => parseArchiveCleanups([raw])[0];

  it("reads the flat object the backend sends", () => {
    expect(one(wire)).toEqual(cleanup({ worktree: "kept_changes", branch: "kept_with_worktree", keptFiles: ["a.txt"], keptFileCount: 1 }));
  });

  it("reads the other branch the worktree was on, and refuses one that is not a name", () => {
    expect(one({ ...wire, otherBranch: "feature/y" })?.otherBranch).toBe("feature/y");
    expect(one({ ...wire, otherBranch: null })?.otherBranch).toBeNull();
    expect(() => one({ ...wire, otherBranch: 3 })).toThrow(/not a name/);
  });

  it("reads an empty list as archiving that left the worktree alone, and refuses anything but a list", () => {
    expect(parseArchiveCleanups([])).toEqual([]);
    expect(() => parseArchiveCleanups(null)).toThrow(/not a list/);
    expect(() => parseArchiveCleanups(wire)).toThrow(/not a list/);
  });

  it("reads which repository each worktree belongs to", () => {
    const read = parseArchiveCleanups([{ ...wire, repository: "api" }, { ...wire, repository: "web" }]);
    expect(read.map((c) => c.repository)).toEqual(["api", "web"]);
    expect(() => parseArchiveCleanups([{ ...wire, repository: 3 }])).toThrow(/not a name/);
  });

  it("accepts every worktree and branch outcome, and a problem", () => {
    const worktrees = [
      "removed",
      "already_gone",
      "kept_changes",
      "kept_off_branch",
      "kept_operation",
      "kept_unpushed_submodule",
      "kept_nested_repository",
      "gone_kept_unpushed_submodule",
      "gone_kept_record",
      "kept_in_use",
      "stopped_part_way",
      "failed",
    ] as const;
    const branches = ["deleted", "already_gone", "kept_unmerged", "kept_with_worktree", "failed"] as const;
    for (const worktree of worktrees) {
      for (const branch of branches) {
        expect(one({ ...wire, worktree, branch, problem: "git said no" })).toEqual(
          cleanup({ worktree, branch, problem: "git said no", keptFiles: ["a.txt"], keptFileCount: 1 }),
        );
      }
    }
  });

  it("rejects an unknown worktree or branch outcome", () => {
    expect(() => one({ ...wire, worktree: "wiped" })).toThrow(/unknown worktree outcome wiped/);
    expect(() => one({ ...wire, branch: "gone" })).toThrow(/unknown branch outcome gone/);
  });

  it("rejects a value that is not an object, a missing folder, or a problem that is not text", () => {
    expect(() => one("removed")).toThrow(/not an object/);
    expect(() => one({ ...wire, folder: undefined })).toThrow(/no folder or branch name/);
    expect(() => one({ ...wire, problem: 3 })).toThrow(/not text/);
  });

  it("rejects kept files that are not names, or a count that is not a number", () => {
    expect(() => one({ ...wire, keptFiles: undefined })).toThrow(/not a list of names/);
    expect(() => one({ ...wire, keptFiles: [3] })).toThrow(/not a list of names/);
    expect(() => one({ ...wire, keptFileCount: "1" })).toThrow(/not a number/);
  });
});

describe("sessions over several repositories", () => {
  it("names the repository on a git result, and leaves the other notices alone", () => {
    const first = applyEvent(EMPTY_SESSION, { type: "repositoriesAdded", repositories: [{ name: "crm", folder: "/k/crm" }] });
    const view = applyEvent(first, {
      type: "inRepository",
      repository: "web",
      event: { type: "gitActed", action: "commit", branch: "session/x", commit: "0123456789abcdef" },
    });
    expect(view.entries).toHaveLength(2);
    expect(view.entries[0]).toMatchObject({ topic: "worktree", text: "Added crm to this session." });
    expect(view.entries[1]).toMatchObject({ topic: "git", text: expect.stringMatching(/^web: /), git: { repository: "web", branch: "session/x" } });
  });

  it("finds the branch of its worktrees, and none for a session in the project folder", () => {
    const repositories = [{ name: "crm", folder: "/k/crm" }];
    expect(sessionBranch({ worktreeBranch: "session/x" })).toBe("session/x");
    expect(sessionBranch({ worktreeBranch: null, repositories })).toBeNull();
    expect(sessionBranch({ worktreeBranch: null, repositories: [{ ...repositories[0]!, branch: "session/y" }] })).toBe("session/y");
  });
});

describe("archive cleanup message", () => {
  const REMOVED = "Removed the worktree. Files git ignores in it, such as build output, went with it.";
  const cleanup = (over: Partial<ArchiveCleanup>): ArchiveCleanup => ({
    repository: null,
    folder: "/work/app/.automatic/worktrees/session-x",
    branchName: "session/x",
    worktree: "removed",
    branch: "deleted",
    problem: null,
    keptFiles: [],
    keptFileCount: 0,
    otherBranch: null,
    ...over,
  });

  it("says nothing when archiving left the worktree alone", () => {
    expect(archiveCleanupsMessage([])).toBeNull();
  });

  it("names the repository on each line of a session that works on several", () => {
    const text = archiveCleanupsMessage([
      cleanup({ repository: "api" }),
      cleanup({ repository: "web", worktree: "kept_changes", branch: "kept_with_worktree", keptFiles: ["a.txt"], keptFileCount: 1 }),
    ]);
    const lines = text?.split("\n") ?? [];
    expect(lines).toHaveLength(2);
    expect(lines[0]).toMatch(/^api: Removed the worktree/);
    expect(lines[1]).toMatch(/^web: .*a\.txt/);
  });

  it("says the worktree and branch went", () => {
    expect(archiveCleanupMessage(cleanup({}))).toBe(`${REMOVED} Deleted branch session/x.`);
  });

  it("says the worktree went and the branch was kept because it is not merged", () => {
    expect(archiveCleanupMessage(cleanup({ branch: "kept_unmerged" }))).toBe(
      `${REMOVED} Kept branch session/x because it is not merged.`,
    );
  });

  it("says the worktree was kept because it has changes", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "kept_changes", branch: "kept_with_worktree" }))).toBe(
      "Kept the worktree because it has changes that are not committed.",
    );
  });

  it("names the files that kept the worktree, and counts the rest", () => {
    const kept = { worktree: "kept_changes", branch: "kept_with_worktree" } as const;
    expect(archiveCleanupMessage(cleanup({ ...kept, keptFiles: ["a.txt"], keptFileCount: 1 }))).toBe(
      "Kept the worktree because it has changes that are not committed: a.txt.",
    );
    expect(archiveCleanupMessage(cleanup({ ...kept, keptFiles: ["a.txt", "b.txt", "c.txt"], keptFileCount: 7 }))).toBe(
      "Kept the worktree because it has changes that are not committed: a.txt, b.txt, c.txt and 4 more.",
    );
  });

  it("says the worktree was kept because it is on no branch", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "kept_off_branch", branch: "kept_with_worktree" }))).toBe(
      "Kept the worktree because no branch is checked out in it.",
    );
  });

  it("says the worktree was kept because a git operation is not finished", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "kept_operation", branch: "kept_with_worktree" }))).toBe(
      "Kept the worktree because a git operation in it is not finished.",
    );
  });

  it("says git's record of a gone worktree was kept when it may be the only trace of commits", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "gone_kept_record", branch: "kept_with_worktree" }))).toBe(
      "The worktree folder was already gone. Kept git's record of it because no branch was checked out in it or " +
        "a git operation in it was not finished, so it may have the only trace of some commits.",
    );
  });

  it("names the other branch when the folder was already gone, or its removal stopped part way", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "already_gone", otherBranch: "feature/y" }))).toBe(
      "The worktree folder was already gone. Branch feature/y was checked out in it and is kept. Deleted branch session/x.",
    );
    expect(
      archiveCleanupMessage(cleanup({ worktree: "failed", branch: "kept_with_worktree", otherBranch: "feature/y", problem: "git refused" })),
    ).toBe(
      "Removing the worktree did not finish, so some of its files may be left. Branch feature/y was checked out in it and is kept. git refused.",
    );
  });

  it("does not say the worktree was kept when its removal stopped part way", () => {
    const stopped = { worktree: "stopped_part_way", branch: "kept_with_worktree", problem: "git refused" } as const;
    expect(archiveCleanupMessage(cleanup(stopped))).toBe(
      "Removing the worktree did not finish, so some of its files may be left. git refused.",
    );
    expect(archiveCleanupMessage(cleanup({ ...stopped, otherBranch: "feature/y" }))).toBe(
      "Removing the worktree did not finish, so some of its files may be left. Branch feature/y was checked out in it and is kept. git refused.",
    );
  });

  it("names the other branch the removed worktree was on", () => {
    expect(archiveCleanupMessage(cleanup({ otherBranch: "feature/y" }))).toBe(
      "Removed the worktree. Branch feature/y was checked out in it and is kept. " +
        "Files git ignores in it, such as build output, went with it. Deleted branch session/x.",
    );
  });

  it("says the worktree was kept because another session uses it", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "kept_in_use", branch: "kept_with_worktree" }))).toBe(
      "Kept the worktree because a session still uses it.",
    );
  });

  it("says the worktree was kept because a submodule has commits that are not pushed", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "kept_unpushed_submodule", branch: "kept_with_worktree" }))).toBe(
      "Kept the worktree because a submodule in it has commits that are not pushed.",
    );
  });

  it("says the worktree was kept because an ignored folder holds a repository", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "kept_nested_repository", branch: "kept_with_worktree" }))).toBe(
      "Kept the worktree because a git repository inside it has work that is not pushed or committed.",
    );
  });

  it("says git's record of a gone worktree was kept for a submodule's commits", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "gone_kept_unpushed_submodule", branch: "kept_with_worktree" }))).toBe(
      "The worktree folder was already gone. Kept git's record of it because a submodule in it has commits that are not pushed.",
    );
  });

  it("says the branch was kept when another worktree has it checked out", () => {
    expect(archiveCleanupMessage(cleanup({ branch: "kept_with_worktree" }))).toBe(
      `${REMOVED} Kept branch session/x because another worktree has it checked out.`,
    );
  });

  it("says the worktree was kept, and why, when removing it failed", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "failed", branch: "kept_with_worktree", problem: "git refused" }))).toBe(
      "Kept the worktree because removing it failed. git refused.",
    );
  });

  it("keeps a problem's own full stop", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "failed", branch: "kept_with_worktree", problem: "Try again." }))).toBe(
      "Kept the worktree because removing it failed. Try again.",
    );
  });

  it("says the branch could not be deleted after the worktree went", () => {
    expect(archiveCleanupMessage(cleanup({ branch: "failed", problem: "branch is checked out" }))).toBe(
      `${REMOVED} Could not delete branch session/x. branch is checked out.`,
    );
  });

  it("says a problem after a removal that did not work", () => {
    expect(archiveCleanupMessage(cleanup({ problem: "Automatic could not forget that you trusted this folder" }))).toBe(
      `${REMOVED} Deleted branch session/x. Automatic could not forget that you trusted this folder.`,
    );
  });

  it("says the branch was deleted when the worktree was already gone", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "already_gone" }))).toBe("Deleted branch session/x.");
  });

  it("says nothing when the worktree and branch were already gone", () => {
    expect(archiveCleanupMessage(cleanup({ worktree: "already_gone", branch: "already_gone" }))).toBeNull();
  });
});

describe("plans", () => {
  const WORK = "0123456789abcdef0123456789abcdef";
  const codex = agentSetup({ agent: "codex", label: "Codex" });

  it("names agents plainly until one has a second plan", () => {
    expect(agentChoices([agentSetup(), codex]).map((c) => c.label)).toEqual(["Claude Code", "Codex"]);
    const work = agentSetup({ plan: WORK, planLabel: "Work" });
    const choices = agentChoices([agentSetup(), work, codex]);
    expect(choices).toEqual([
      { agent: "claude", plan: null, label: "Claude Code · Default" },
      { agent: "claude", plan: WORK, label: "Claude Code · Work" },
      { agent: "codex", plan: null, label: "Codex" },
    ]);
    expect(setupFor([agentSetup(), work], "claude", WORK)).toBe(work);
  });

  it("drops a removed plan for the Default one", () => {
    const agents = [agentSetup(), agentSetup({ plan: WORK, planLabel: "Work" })];
    expect(knownPlan(agents, "claude", WORK)).toBe(WORK);
    expect(knownPlan(agents, "claude", "ffffffffffffffffffffffffffffffff")).toBeNull();
    expect(knownPlan(agents, "codex", WORK)).toBeNull();
    expect(knownPlan([], "claude", WORK)).toBe(WORK);
  });

  it("lists plans from settings without running the CLIs", () => {
    const settings = {
      agent_clis: {
        claude: { plans: [{ id: WORK, label: "Work", home: "/h" }, { id: 7 }] },
        codex: { enabled: false },
        cursor: { enabled: false },
      },
    };
    expect(agentChoicesIn(settings, { claude: "Claude Code", codex: "Codex", cursor: "Cursor" })).toEqual([
      { agent: "claude", plan: null, label: "Claude Code · Default" },
      { agent: "claude", plan: WORK, label: "Claude Code · Work" },
    ]);
  });

  it("takes the default plan from the layer that set the agent", () => {
    expect(resolveStart([{ agent: "codex", plan: WORK }]).plan).toBe(WORK);
    expect(resolveStart([{ claude: { model: "opus" } }, { agent: "claude", plan: WORK }]).plan).toBe(WORK);
    expect(resolveStart([{ agent: "codex" }, { agent: "claude", plan: WORK }]).plan).toBeUndefined();
    expect(parseSessionDefaults({ agent: "codex", plan: WORK }).plan).toBe(WORK);
    expect(parseSessionDefaults({ agent: "codex", plan: "../x" }).plan).toBeUndefined();
  });

  it("tells the user where a moved session now works", () => {
    const view = applyEvent(EMPTY_SESSION, { type: "projectMoved", project: "k1", projectName: "Shop", folder: "/work/shop" });
    expect(view.entries).toEqual([
      {
        kind: "notice",
        topic: "project",
        text: "Moved to Shop. The agent now works in /work/shop. Your next message sends it the conversation so far.",
      },
    ]);
  });

  it("shows a moved session as running only when it was started again", () => {
    const ended = applyEvent(EMPTY_SESSION, { type: "exited", code: 0, requested: true });
    const move = { type: "projectMoved", project: "k1", projectName: "Shop", folder: "/work/shop" } as const;

    const restarted = applyEvent(ended, { ...move, running: true });
    expect(restarted.exited).toBe(false);
    expect(restarted.entries).toHaveLength(1);

    for (const stopped of [applyEvent(ended, { ...move, running: false }), applyEvent(ended, move)]) {
      expect(stopped.exited).toBe(true);
      expect(stopped.entries).toHaveLength(2);
    }
  });

  it("keeps the plan a switch moved to", () => {
    const view = applyEvent(EMPTY_SESSION, { type: "agentChanged", agent: "claude", plan: WORK, model: null, effort: null });
    expect(view.agentPlan).toBe(WORK);
    const old = applyEvent(EMPTY_SESSION, { type: "agentChanged", agent: "codex", model: null, effort: null });
    expect(old.agentPlan).toBeNull();
  });
});

describe("model groups and pins", () => {
  const option = (id: string, group: string | null): ModelOption => ({
    id,
    label: id.toUpperCase(),
    group,
    effortKind: "effort",
    efforts: [],
    isDefault: false,
    defaultEffort: null,
  });

  beforeEach(() => localStorage.clear());

  it("groups models in first-seen order with Other last", () => {
    const models = [option("x-1", "Other"), option("gpt-a", "GPT"), option("auto", null), option("gpt-b", "GPT"), option("claude-a", "Claude")];
    expect(groupModels(models).map((g) => [g.group, g.models.map((m) => m.id)])).toEqual([
      ["GPT", ["gpt-a", "gpt-b"]],
      [null, ["auto"]],
      ["Claude", ["claude-a"]],
      ["Other", ["x-1"]],
    ]);
  });

  it("searches labels, ids and groups", () => {
    const models = [option("gpt-a", "GPT"), option("claude-a", "Claude")];
    expect(searchModels(models, "claude").map((m) => m.id)).toEqual(["claude-a"]);
    expect(searchModels(models, "GPT-A").map((m) => m.id)).toEqual(["gpt-a"]);
    expect(searchModels(models, " ")).toEqual(models);
  });

  it("pins Claude's aliases at the start", () => {
    const models = [option("opus", "Opus"), option("claude-opus-4-8", "Opus"), option("haiku", "Haiku"), option("claude-haiku-4-5-20251001", "Haiku")];
    expect(startingPins("claude", models, null)).toEqual(["opus", "haiku"]);
  });

  it("pins Codex's newest model of each line and every model with no line", () => {
    const models = [option("gpt-6.3-astra", "Astra"), option("gpt-6.2-astra", "Astra"), option("gpt-6.2-sol", "Sol"), option("gpt-5.5", null), option("gpt-6-sol", "Sol"), option("gpt-5.4", null)];
    expect(startingPins("codex", models, null)).toEqual(["gpt-6.3-astra", "gpt-6.2-sol", "gpt-5.5", "gpt-5.4"]);
  });

  it("pins Cursor's Auto, its CLI default and the first model of each big provider", () => {
    const models = [
      option("default", null),
      option("grok-4.7", "Grok"),
      option("composer-2.5", "Composer"),
      option("claude-opus-5-6", "Claude"),
      option("claude-sonnet-5-5", "Claude"),
      option("gemini-neon", "Gemini"),
      option("gpt-6.2-sol", "GPT"),
      option("kimi-k3", "Kimi"),
    ];
    expect(startingPins("cursor", models, "claude-sonnet-5-5")).toEqual([
      "default",
      "claude-sonnet-5-5",
      "claude-opus-5-6",
      "gpt-6.2-sol",
      "gemini-neon",
      "grok-4.7",
      "composer-2.5",
    ]);
    // A CLI default the list does not hold, and a repeat, are left out.
    expect(startingPins("cursor", models, "gone")).toHaveLength(6);
    expect(startingPins("cursor", models, "default")).toHaveLength(6);
    expect(startingPins("cursor", [], null)).toEqual([]);
  });

  it("keeps pins per agent on this machine and toggles them", () => {
    expect(savedPins("cursor")).toBeNull();
    savePins("cursor", ["default", "gpt-6.2-sol"]);
    expect(savedPins("cursor")).toEqual(["default", "gpt-6.2-sol"]);
    expect(savedPins("claude")).toBeNull();
    expect(togglePin(["a", "b"], "a")).toEqual(["b"]);
    expect(togglePin(["b"], "a")).toEqual(["b", "a"]);
    localStorage.setItem("automatic.agentSessions.pins:codex", '{"not":"a list"}');
    expect(savedPins("codex")).toBeNull();
  });
});

describe("Cursor's bracketed model ids", () => {
  beforeEach(() => localStorage.clear());

  it("reduces a bracketed id to its name", () => {
    expect(cursorBareModel("claude-opus-5-5[context=300k,effort=medium,fast=false]")).toBe("claude-opus-5-5");
    expect(cursorBareModel("default[]")).toBe("default");
    expect(cursorBareModel("gpt-6.2-sol")).toBe("gpt-6.2-sol");
    expect(cursorBareModel("[x]")).toBe("[x]");
  });

  it("reads a saved bracketed Cursor model as its name, and leaves other agents' ids alone", () => {
    saveModel("app", "cursor", "gpt-6.2-sol[reasoning=high]");
    expect(savedModel("app", "cursor")).toBe("gpt-6.2-sol");
    saveModel("app", "claude", "claude-opus-5-5[1m]");
    expect(savedModel("app", "claude")).toBe("claude-opus-5-5[1m]");
    saveLastDefaultModel("app", "cursor", "default[]");
    expect(lastDefaultModel("app", "cursor")).toBe("default");
  });

  it("keeps the effort a saved bracketed Cursor id carried", () => {
    expect(cursorBracketEffort("claude-opus-5-5[context=300k,effort=max,fast=false]")).toBe("max");
    expect(cursorBracketEffort("claude-sonnet-5-5[reasoning_effort=high]")).toBe("high");
    expect(cursorBracketEffort("composer-2.5[fast=true]")).toBeNull();
    expect(cursorBracketEffort("gpt-6.2-sol")).toBeNull();
    saveModel("app", "cursor", "claude-opus-5-5[context=300k,effort=max]");
    const opus5: ModelOption = {
      id: "claude-opus-5-5",
      label: "Claude Opus 5.5",
      group: "Claude",
      effortKind: "effort",
      efforts: ["low", "max"],
      isDefault: false,
      defaultEffort: null,
    };
    expect(startingChoice("app", "cursor", [opus5])).toEqual({ model: "claude-opus-5-5", effort: "max" });
    // An effort the model does not list is dropped.
    saveModel("app", "cursor", "claude-opus-5-5[effort=turbo]");
    expect(startingChoice("app", "cursor", [opus5])).toEqual({ model: "claude-opus-5-5", effort: null });
    // An effort saved for the bare name wins over the bracket's.
    saveModel("app", "cursor", "claude-opus-5-5[effort=max]");
    saveEffort("app", "cursor", "claude-opus-5-5", "low");
    expect(startingChoice("app", "cursor", [opus5])).toEqual({ model: "claude-opus-5-5", effort: "low" });
    expect(parseSessionDefaults({ cursor: { model: "claude-opus-5-5[effort=max]" } }).cursor).toEqual({
      model: "claude-opus-5-5",
      effort: "max",
    });
  });

  it("reads a bracketed Cursor default in the settings as its name", () => {
    const parsed = parseSessionDefaults({ cursor: { model: "claude-opus-5-5[effort=medium]", effort: "high" }, claude: { model: "opus[1m]" } });
    expect(parsed.cursor).toEqual({ model: "claude-opus-5-5", effort: "high" });
    expect(parsed.claude.model).toBe("opus[1m]");
  });
});

describe("Cursor", () => {
  it("offers Cursor's own modes and starts it in Accept edits", () => {
    expect(modesFor("cursor")).toEqual(["acceptEdits", "plan", "readOnly", "allowAll"]);
    for (const agent of ["claude", "codex"] as const) {
      expect(modesFor(agent)).not.toContain("readOnly");
      expect(defaultModeFor(agent)).toBe("ask");
    }
    expect(defaultModeFor("cursor")).toBe("acceptEdits");
    // The backend's `PermissionMode::for_new_session` is tested against the same file.
    const rows = modeFallback as { agent: AgentId; wanted: PermissionMode; mode: PermissionMode }[];
    expect(rows).toHaveLength(3 * PERMISSION_MODES.length);
    for (const row of rows) expect([row, modeFor(row.agent, row.wanted)]).toEqual([row, row.mode]);
    expect(modeFor("cursor", "ask")).toBe("readOnly");
    expect(modeFor("cursor", "auto")).toBe("readOnly");
    expect(modeFor("cursor", "plan")).toBe("plan");
    expect(modeFor("claude", "readOnly")).toBe("ask");
  });

  it("starts in a mode the agent offers when the wanted one is not", async () => {
    resetInvokeMock();
    mockInvoke({ agent_session_start: "session-1" });
    await startSession("p", "cursor", undefined, "auto");
    await startSession("p", "claude", undefined, "auto");
    const modes = invokeMock.mock.calls.map(([, args]) => (args as Record<string, unknown>).permissionMode);
    expect(modes).toEqual(["readOnly", "auto"]);
  });

  it("tells the New session form that Cursor cannot ask before edits", () => {
    expect(modeNoteFor("cursor")).toBe("Cursor cannot ask before it edits files.");
    expect(modeNoteFor("claude")).toBeNull();
  });

  it("holds a message sent mid-turn only for an agent that would stop the turn for it", () => {
    expect(holdsMessage("cursor", true)).toBe(true);
    expect(holdsMessage("cursor", false)).toBe(false);
    expect(holdsMessage("claude", true)).toBe(false);
    expect(holdsMessage("codex", true)).toBe(false);
  });

  it("joins held messages into one and sends it once a turn can start", () => {
    const first = queueMessage(null, "one", ["/a"]);
    const both = queueMessage(first, "two", ["/a", "/b"]);
    expect(both).toEqual({ text: "one\n\ntwo", attachments: ["/a", "/b"] });
    expect(queueMessage(first, "", ["/c"])).toEqual({ text: "one", attachments: ["/a", "/c"] });
    expect(queuedToSend(both, false)).toBeNull();
    expect(queuedToSend(both, true)).toBe(both);
    expect(queuedToSend(null, true)).toBeNull();
  });

  it("says Cursor reports no usage and cannot compact", () => {
    expect(usageSupportFor("cursor")).toEqual({ label: "Cursor", reportsUsage: false, compacts: false });
    expect(usageSupportFor("claude").compacts).toBe(true);
    expect(compactInstructionsRefusal("cursor", "/compact")).toBe("Cursor cannot compact the conversation.");
    expect(compactInstructionsRefusal("cursor", "/compact keep the plan")).toBe("Cursor cannot compact the conversation.");
    expect(compactInstructionsRefusal("claude", "/compact")).toBeNull();
  });

  it("notes each action Allow all allowed in the transcript", () => {
    const view = applyEvent(EMPTY_SESSION, { type: "permissionAutoAllowed", title: "ls -a", detail: "ls -a" });
    expect(view.entries).toEqual([{ kind: "notice", topic: "permission", text: "Allowed without asking: ls -a" }]);
  });
});
