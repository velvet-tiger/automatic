import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AlertCircle, ChevronDown, CircleCheck, FolderGit2, GitBranch, X } from "lucide-react";
import { DropdownMenu } from "../../../components/DropdownMenu";
import { mergedRefresh } from "../../../lib/mergedRefresh";
import { saveCommitChoice, savedCommitChoice } from "../../../lib/agentSessions";
import {
  isCommitMenu,
  nextStepSummary,
  offersKind,
  parseNextStep,
  repositoryStepText,
  shortFolder,
  withCommitChoice,
  type NextStep,
  type NextStepAction,
  type NextStepActions,
  type NextStepChoice,
  type NextStepGit,
  type NextStepQueue,
  type NextStepSend,
  type NextStepSummary,
  type NextStepTone,
  type RepositoryStep,
} from "./nextStep";
import { fixRequest, placeText } from "./mergeQueue";
import type { SessionMergeQueue } from "./useMergeQueue";
import { keepNextStep, keptNextStep, startNextStepRead, subscribeNextSteps } from "./nextStepCache";
import { AgentMark } from "./AgentMark";
import { GitChip } from "./NoticeLine";
import { useOptionalRail } from "./rail/RailContext";
import { SessionCommitBox, SessionGitResult, SessionMergePanel } from "./git/SessionGitPanels";
import { withNote } from "./git/sessionGitLogic";
import { MoveBoxRow } from "../../../plugins/tasks/MoveBoxRow";
import { useOptionalTaskMoves } from "./task/useTaskMoves";

/**
 * The session's next step, read from git each time `enabled` turns on,
 * and again each time `refresh` changes, such as after a git action.
 * It returns the step the app keeps for the session, whichever read found
 * it, so a step read when the turn ended shows as soon as it arrives.
 * `null` while nothing is kept and when it is off. A failed read is logged
 * rather than shown, because the bar only saves clicks.
 *
 * One read runs at a time, with one follow-up behind it. On a busy machine
 * a read can take longer than the time between refreshes, so a refresh
 * must not discard the read in progress: the bar would then never show.
 */
export function useNextStep(sessionId: string, enabled: boolean, refresh: string | number = 0): NextStep | null {
  const step = useSyncExternalStore(subscribeNextSteps, () => keptNextStep(sessionId));
  // The session to read for, or null when off, so a follow-up that starts
  // after the bar turned off or closed does not reach git.
  const wanted = useRef<string | null>(null);
  const readStep = useMemo(
    () =>
      mergedRefresh(async () => {
        if (wanted.current !== sessionId) return;
        const read = startNextStepRead();
        try {
          keepNextStep(sessionId, parseNextStep(await invoke<unknown>("agent_session_next_step", { sessionId })), read);
        } catch (e: unknown) {
          console.warn("[agent-sessions] could not read the next step", e);
        }
      }),
    [sessionId],
  );
  useEffect(() => {
    if (!enabled) return;
    wanted.current = sessionId;
    void readStep();
    return () => {
      wanted.current = null;
    };
  }, [sessionId, enabled, refresh, readStep]);
  return enabled ? step : null;
}

/** What a button does, for its tooltip. */
function describe(action: NextStepAction): string {
  switch (action.kind) {
    case "send":
      return `Sends: ${action.message}`;
    case "commitBox":
      return "Opens the commit box. Commits run this repository's hooks and signing.";
    case "mergePreview":
      return "Shows the commits that come in and any conflicts, then merges.";
    case "mergeQueue":
      return action.archiveAfter
        ? "Merges this branch in the background, then archives this chat. After a conflict or a failed merge the chat stays open."
        : "Merges this branch in the background, after the sessions queued before it. A conflict comes back to this chat.";
    case "archive":
      return "Archives this chat. Removes its worktree if it has no changes and the setting is on. You can unarchive it from the session list.";
    case "archiveWhenDone":
      return "Archives this chat once its branch is merged. After a conflict or a failed merge the chat stays open.";
  }
}

/** The border, text and hover every next-step button shares. */
const ACTION_BUTTON_BASE =
  "shrink-0 py-0.5 border border-border-strong/40 text-[11px] text-text-base hover:bg-surface-hover transition-colors";

/** The bordered button every next-step action uses, quiet or not. */
const ACTION_BUTTON_CLASS = `${ACTION_BUTTON_BASE} px-2 rounded-md`;

/**
 * A button with other ways to do its step: the button runs the default,
 * and the arrow beside it opens a menu of all the choices. Escape or a
 * press outside closes the menu. `onChoose` runs a choice from the menu.
 */
function SplitActionButton({
  action,
  onRun,
  onChoose,
}: {
  action: NextStepSend | NextStepGit | NextStepQueue;
  onRun: (action: NextStepAction) => void;
  onChoose: (choice: NextStepChoice) => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const moves = useOptionalTaskMoves();

  useEffect(() => {
    if (!open) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    menuRef.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [open]);

  const onMenuKey = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      setOpen(false);
      triggerRef.current?.focus();
      return;
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const items = Array.from(menuRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = (at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items[next]?.focus();
  };

  return (
    <div ref={rootRef} className="relative shrink-0 flex items-stretch">
      <button
        type="button"
        onClick={() => onRun(action)}
        title={describe(action)}
        className={`${ACTION_BUTTON_BASE} px-2 rounded-l-md`}
      >
        {action.kind === "send" && <AgentMark />}
        {action.label}
      </button>
      <button
        ref={triggerRef}
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-label={`Other ways to ${action.label.toLowerCase()}`}
        aria-haspopup="menu"
        aria-expanded={open}
        className={`${ACTION_BUTTON_BASE} -ml-px px-1 rounded-r-md flex items-center`}
      >
        <ChevronDown size={11} className={`transition-transform ${open ? "rotate-180" : ""}`} />
      </button>
      {open && (
        <DropdownMenu className="absolute left-0 z-50 min-w-[180px] rounded-md bg-bg-input border border-border-strong/40 shadow-lg overflow-hidden">
          <div ref={menuRef} role="menu" aria-label={action.label} onKeyDown={onMenuKey}>
            {action.choices?.map((choice) => (
              <button
                key={choice.id}
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  onChoose(choice);
                }}
                title={describe(choice)}
                className="w-full px-3 py-1.5 text-[12px] text-left text-text-muted hover:bg-bg-sidebar hover:text-text-base focus:bg-bg-sidebar focus:text-text-base focus:outline-none transition-colors"
              >
                {choice.kind === "send" && <AgentMark />}
                {choice.label}
                {choice.id === "squash" && moves?.box?.offer != null && (
                  <span className="block text-[11px]">Does not move {moves.link.key}</span>
                )}
              </button>
            ))}
          </div>
        </DropdownMenu>
      )}
    </div>
  );
}

/** One next-step button, split into a button and a menu when it has choices. */
function ActionButton({
  action,
  onRun,
  onChoose,
}: {
  action: NextStepAction;
  onRun: (action: NextStepAction) => void;
  onChoose: (choice: NextStepChoice) => void;
}) {
  if ("choices" in action && action.choices && action.choices.length > 0) {
    return <SplitActionButton action={action} onRun={onRun} onChoose={onChoose} />;
  }
  return (
    <button type="button" onClick={() => onRun(action)} title={describe(action)} className={ACTION_BUTTON_CLASS}>
      {action.kind === "send" && <AgentMark />}
      {action.label}
    </button>
  );
}

/** The header. Its file count is a link that opens the Changes panel. */
function SummaryText({ summary, onOpenChanges }: { summary: NextStepSummary; onOpenChanges: () => void }) {
  if (summary.files === null) return <>{summary.text}</>;
  return (
    <>
      <button
        type="button"
        onClick={onOpenChanges}
        title="Open Changes"
        className="underline decoration-dotted underline-offset-[3px] hover:text-text-base transition-colors"
      >
        {summary.files}
      </button>
      {summary.text}
    </>
  );
}

/**
 * The session's place in the project's merge queue: its position, why it
 * waits, and a button to take it out. When the agent could clear what it
 * waits for, "Fix with agent" asks it to, through `onFix`. `onFix` is null
 * while the agent cannot start a turn. An error reading or changing the
 * queue shows here too. Nothing shows for a session that is not queued.
 */
function MergeQueueRow({ queue, onFix }: { queue: SessionMergeQueue; onFix: ((message: string) => void) | null }) {
  const { place, error } = queue;
  const fix = place === null ? null : fixRequest(place);
  return (
    <>
      {place !== null && (
        <div role="status" className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 pl-[21px]">
          <span className="text-text-base">{placeText(place)}</span>
          {place.waiting !== null && !place.merging && <span className="min-w-0 break-words text-[11px]">{place.waiting}</span>}
          {fix !== null && onFix !== null && (
            <button type="button" onClick={() => onFix(fix)} title={`Sends: ${fix}`} className={ACTION_BUTTON_CLASS}>
              <AgentMark />
              Fix with agent
            </button>
          )}
          <button
            type="button"
            onClick={queue.remove}
            disabled={queue.busy || place.merging}
            title={place.merging ? "The merge is running" : "This session's branch stays as it is"}
            className={`${ACTION_BUTTON_CLASS} disabled:opacity-40`}
          >
            Remove from queue
          </button>
        </div>
      )}
      {error !== null && (
        <p role="alert" className="mt-2 flex items-start gap-1.5 pl-[21px] text-[11px] text-text-base">
          <AlertCircle size={12} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
          <span className="min-w-0 break-words">{error}</span>
        </p>
      )}
    </>
  );
}

/**
 * A queued session's place in the merge queue while the Next Step bar does
 * not show, such as when the session is stopped, paused or in a turn. The
 * queue goes on in the background then, so its place and Remove still show.
 */
export function MergeQueueCard({ queue, onFix }: { queue: SessionMergeQueue; onFix: ((message: string) => void) | null }) {
  return (
    <section
      aria-label="Merge queue"
      className="rounded-md border border-border-strong/40 border-l-[3px] border-l-brand bg-bg-input px-3 pb-2 text-[12px] text-text-muted"
    >
      <MergeQueueRow queue={queue} onFix={onFix} />
    </section>
  );
}

/** The card's left edge and icon for each tone. */
const TONE_STYLE: Record<NextStepTone, { edge: string; icon: string }> = {
  done: { edge: "border-l-success", icon: "text-success" },
  pending: { edge: "border-l-brand", icon: "text-brand" },
  idle: { edge: "border-l-border-strong", icon: "text-text-muted" },
};

/** The commit, branch and worktree the header names, as chips. */
function SummaryDetail({ summary, folder }: { summary: NextStepSummary; folder: string }) {
  const detail = summary.detail;
  if (detail === null) return null;
  return (
    <>
      {detail.branch && (
        <span className="flex min-w-0 items-center gap-1.5">
          {detail.head && (
            <>
              <GitChip muted>{detail.head}</GitChip>
              on
            </>
          )}
          <GitChip>{detail.branch}</GitChip>
        </span>
      )}
      {detail.worktree && (
        <span title={folder} className="flex min-w-0 items-center gap-1">
          <FolderGit2 size={11} className="shrink-0" />
          <span className="truncate font-mono text-[11px]">{shortFolder(detail.worktree)}</span>
        </span>
      )}
    </>
  );
}

/** Where the work stands in each repository, for a session that works on several. */
function RepositoryLines({ steps }: { steps: readonly RepositoryStep[] }) {
  if (steps.length === 0) return null;
  return (
    <ul aria-label="Repositories" className="mt-1.5 space-y-0.5 pl-[21px] text-[11px]">
      {steps.map((step) => (
        <li key={step.name} title={step.folder} className="flex flex-wrap items-center gap-x-2">
          <span className="font-mono text-text-base">{step.name}</span>
          <span>{repositoryStepText(step)}</span>
        </li>
      ))}
    </ul>
  );
}

/**
 * The Next Step bar, under the agent's last reply when a turn ends. One
 * card: what git says about the work, with the commit, branch and worktree
 * as chips, then a small button for each likely next step. Every button is
 * optional and nothing runs on its own. Its left edge is green when the
 * work is done. A quiet state has no close button.
 * A session that works on several repositories has a line for each.
 * The file count opens the Changes panel: pinned in the sidebar when the
 * session has a rail, else the sidebar, which then shows Changes itself.
 * The Commit button runs what was last picked from its menu in `project`,
 * the session's local_key or name.
 * `mergeQueue` is the session's place in the project's merge queue, and
 * `onFixQueue` sends the agent the request to clear what blocks it.
 */
export default function NextStepBar({
  project,
  step,
  actions: offered,
  sessionFolder,
  mergeQueue,
  onFixQueue,
  onRun,
  onOpenSidebar,
  onClose,
}: {
  project: string;
  step: NextStep;
  actions: NextStepActions;
  sessionFolder: string;
  mergeQueue: SessionMergeQueue;
  /** Null while the agent cannot start a turn. */
  onFixQueue: ((message: string) => void) | null;
  onRun: (action: NextStepAction) => void;
  /** Opens the session sidebar. */
  onOpenSidebar: () => void;
  onClose: () => void;
}) {
  const rail = useOptionalRail();
  const moves = useOptionalTaskMoves();
  const [commitChoice, setCommitChoice] = useState(() => savedCommitChoice(project));
  const actions = withCommitChoice(offered, commitChoice);
  const summary = nextStepSummary(step, sessionFolder);
  // Pinning opens the sidebar too.
  const openChanges = () => (rail ? rail.pin("changes") : onOpenSidebar());
  // The commit box or merge preview a direct button opened, while that
  // button still shows. A step that moves on, such as a commit that leaves
  // nothing to commit, closes it.
  const [opened, setOpened] = useState<NextStepGit | null>(null);
  const open = opened !== null && offersKind(actions, opened.kind) ? opened : null;
  const run = (action: NextStepAction) => {
    if (action.kind === "commitBox" || action.kind === "mergePreview") {
      const closing = open?.kind === action.kind;
      setOpened(closing ? null : action);
      // The panel opens below the bar, so the chat is told to bring it into view.
      if (!closing) onRun(action);
      return;
    }
    onRun(action);
  };
  const choose = (from: NextStepAction, choice: NextStepChoice) => {
    if (isCommitMenu(from)) {
      saveCommitChoice(project, choice.id);
      setCommitChoice(choice.id);
    }
    run(choice);
  };
  const ask = (action: NextStepGit) => (note: string | null = null) => {
    setOpened(null);
    onRun({ ...action.ask, message: withNote(action.ask.message, note) });
  };

  const tone = TONE_STYLE[summary.tone];
  const ToneIcon = summary.tone === "done" ? CircleCheck : GitBranch;
  const card = (
    <section
      aria-label="Next step"
      className={`rounded-md border border-border-strong/40 border-l-[3px] ${tone.edge} bg-bg-input px-3 py-2 text-[12px] text-text-muted`}
    >
      <div className="flex items-start gap-2">
        <ToneIcon size={13} className={`mt-[2px] shrink-0 ${tone.icon}`} />
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="font-medium text-text-base">
            <SummaryText summary={summary} onOpenChanges={openChanges} />
          </span>
          <SummaryDetail summary={summary} folder={step.folder} />
        </div>
        {!actions.quiet && (
          <button
            type="button"
            onClick={onClose}
            aria-label="Hide until the next reply"
            title="Hide until the next reply"
            className="shrink-0 -mr-1 flex items-center justify-center w-[20px] h-[20px] rounded-md hover:bg-surface-hover hover:text-text-base transition-colors"
          >
            <X size={11} />
          </button>
        )}
      </div>
      <RepositoryLines steps={step.repositories ?? []} />
      <MergeQueueRow queue={mergeQueue} onFix={onFixQueue} />
      {actions.actions.length > 0 && (
        <div className="mt-2 flex flex-wrap items-center gap-1.5 pl-[21px]">
          {actions.actions.map((action) => (
            <ActionButton key={action.id} action={action} onRun={run} onChoose={(choice) => choose(action, choice)} />
          ))}
        </div>
      )}
      {moves !== null && moves.box !== null && <MoveBoxRow box={moves.box} trigger="merge" taskKey={moves.link.key} className="mt-2 pl-[21px]" />}
    </section>
  );

  if (actions.quiet) return card;

  return (
    <div className="space-y-2">
    {card}
    {open?.kind === "commitBox" && (
      <SessionCommitBox origin="bar" beforeSession={step.beforeSessionFiles} onAsk={ask(open)} onDone={() => setOpened(null)} />
    )}
    {open?.kind === "mergePreview" && <SessionMergePanel origin="bar" onAsk={ask(open)} onDone={() => setOpened(null)} />}
    <SessionGitResult origin="bar" />
    </div>
  );
}
