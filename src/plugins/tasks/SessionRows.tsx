/** Sessions as the task screens show them: on a task's row, in its detail, and those with no task. */

import { useState, type ReactNode } from "react";
import { ArrowUpRight, Link2, Play, Unlink } from "lucide-react";
import { sessionDotState, whenLabel, type SessionSummary, type TaskLink } from "../../lib/agentSessions";
import { isWebUrl, openExternalUrl } from "../../lib/externalLinks";
import SessionDot from "../../pages/utilities/agent-sessions/SessionDot";
import { BOX, SECTION_LABEL, SMALL_BUTTON } from "./parts";
import { isTaskKey, linkTo, outOfStepWords, sessionsOfTask, sessionTitle, sessionWords } from "./sessionLogic";
import { changeStatus } from "./statusChanges";
import { useMergedTarget } from "./StatusPicker";
import { useLinkChange } from "./taskLinks";
import { TaskPicker } from "./TaskPicker";
import { isChanging, type Comparison } from "./tasksStore";
import type { OutOfStep, Task, TaskList, TaskTracker } from "./types";

/** What the task screens know of the project's sessions, and what they can do with them. */
export interface TaskWork {
  projectKey: string;
  tracker: TaskTracker;
  /** The project's sessions, archived ones included. */
  sessions: readonly SessionSummary[];
  comparison: Comparison;
  outOfStep: ReadonlyMap<string, OutOfStep>;
  /** Shows a session. Missing while agents are off. */
  openSession?: (sessionId: string) => void;
  /** Opens the new session screen for a task. Missing while the project cannot take a session. */
  startSession?: (link: TaskLink) => void;
}

function Dot({ session }: { session: SessionSummary }) {
  const state = session.archived === true ? null : sessionDotState(session);
  return (
    <span className="flex w-[13px] shrink-0 justify-center">
      {state === null ? <span aria-hidden="true" className="inline-block h-1.5 w-1.5 rounded-full bg-text-muted" /> : <SessionDot state={state} />}
    </span>
  );
}

/** The button that settles what is out of step, or nothing when there is none to offer. One case for each reason. */
export function FixButton({ task, found, work }: { task: Task; found: OutOfStep; work: TaskWork }) {
  const { openSession, startSession } = work;
  switch (found.reason) {
    case "merged":
      return <MoveMerged task={task} projectKey={work.projectKey} />;
    case "no_session":
      return startSession && isTaskKey(task.key) ? (
        <button type="button" className={SMALL_BUTTON} aria-label={`Start session for ${task.key}`} onClick={() => startSession(linkTo(task, work.tracker))}>
          <Play size={11} aria-hidden="true" />
          Start session
        </button>
      ) : null;
    case "session_open": {
      const first = sessionsOfTask(task.id, work.sessions, work.tracker).find((s) => found.sessionIds.includes(s.id));
      return openSession && first ? (
        <button type="button" className={SMALL_BUTTON} aria-label={`Open session of ${task.key}`} onClick={() => openSession(first.id)}>
          Open session
        </button>
      ) : null;
    }
  }
}

/** Moves a merged task by hand to where the engine says. Until that is known, it opens the task in the tracker. */
export function MoveMerged({ task, projectKey }: { task: Task; projectKey: string }) {
  const to = useMergedTarget(projectKey, task);
  if (to !== null) {
    return (
      <button
        type="button"
        className={SMALL_BUTTON}
        aria-label={`Move ${task.key} to ${to.name}`}
        title={`Move to ${to.name}`}
        disabled={isChanging(task.id)}
        onClick={() => void changeStatus(projectKey, task, to)}
      >
        <span className="max-w-32 truncate">Move to {to.name}</span>
      </button>
    );
  }
  return isWebUrl(task.url) ? (
    <button type="button" className={SMALL_BUTTON} aria-label={`Open ${task.key} in Linear`} onClick={() => void openExternalUrl(task.url)}>
      <ArrowUpRight size={11} aria-hidden="true" />
      Open in Linear
    </button>
  ) : null;
}

/** Whether a task's row has anything to say about its sessions. */
export function hasWork(task: Task, work: TaskWork): boolean {
  return work.outOfStep.has(task.id) || sessionsOfTask(task.id, work.sessions, work.tracker).some((s) => s.archived !== true);
}

/** What a task's row says about its sessions: that it is out of step, or each session that is not archived. */
export function RowWork({ task, work }: { task: Task; work: TaskWork }) {
  const found = work.outOfStep.get(task.id);
  if (found !== undefined) {
    const { short, long } = outOfStepWords(found, task);
    return (
      <div className="flex min-w-0 items-center gap-2 text-[11px] text-text-muted">
        <span className="min-w-0 flex-1 truncate" title={long}>{short}</span>
        <FixButton task={task} found={found} work={work} />
      </div>
    );
  }
  const { openSession } = work;
  const live = sessionsOfTask(task.id, work.sessions, work.tracker).filter((s) => s.archived !== true);
  return live.map((session) => {
    const words = sessionWords(session, work.comparison);
    const content = (
      <>
        <Dot session={session} />
        <span className="truncate">{words}</span>
      </>
    );
    const look = "flex max-w-full items-center gap-1 text-[11px] leading-4 text-text-muted";
    return openSession ? (
      <button
        key={session.id}
        type="button"
        title={`Open “${sessionTitle(session)}”`}
        aria-label={`Open session ${sessionTitle(session)}, ${words}`}
        onClick={() => openSession(session.id)}
        className={`${look} hover:text-text-base hover:underline`}
      >
        {content}
      </button>
    ) : (
      <span key={session.id} title={sessionTitle(session)} className={look}>
        {content}
      </span>
    );
  });
}

/** The Sessions section of a task's detail. */
export function TaskSessionList({ task, work }: { task: Task; work: TaskWork }) {
  const mine = sessionsOfTask(task.id, work.sessions, work.tracker);
  return (
    <section aria-label="Sessions" className="space-y-2">
      <h3 className={SECTION_LABEL}>Sessions</h3>
      {mine.length === 0 ? (
        <p className="text-[12px] text-text-muted">No session has worked on this task.</p>
      ) : (
        <ul className={BOX}>
          {mine.map((session) => (
            <LinkedSession key={session.id} session={session} work={work} />
          ))}
        </ul>
      )}
    </section>
  );
}

function LinkedSession({ session, work }: { session: SessionSummary; work: TaskWork }) {
  const title = sessionTitle(session);
  const { busy, error, change } = useLinkChange({ id: session.id, title }, session.taskLink ?? null);
  const { openSession } = work;
  return (
    <li className="border-b border-border-strong/40 ui2:border-line px-4 py-2.5 text-[12px] last:border-b-0">
      <div className="flex items-center gap-3">
        <Dot session={session} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-text-base" title={title}>{title}</span>
          <span className="text-[11px] text-text-muted">
            {sessionWords(session, work.comparison)} · {whenLabel(session.updatedAt)}
          </span>
        </span>
        {openSession && (
          <button type="button" className={SMALL_BUTTON} aria-label={`Open ${title}`} onClick={() => openSession(session.id)}>
            Open
          </button>
        )}
        <button type="button" className={SMALL_BUTTON} aria-label={`Unlink ${title}`} title="Unlink from this task" disabled={busy} onClick={() => void change(null)}>
          <Unlink size={11} aria-hidden="true" />
          Unlink
        </button>
      </div>
      <Refusal what="unlink the session" error={error} />
    </li>
  );
}

/** Why a link was not changed. */
export function Refusal({ what, error }: { what: string; error: string | null }) {
  if (error === null) return null;
  return (
    <p role="alert" className="mt-1 break-words text-[11px] text-danger ui2:text-danger-text">
      Could not {what}: {error}
    </p>
  );
}

/** How many sessions with no task show before "Show all". */
const LOOSE_SHOWN = 10;

/** `loose` cut to the first ones, with the button that shows the rest. */
export function useLooseSessions(loose: readonly SessionSummary[]): { shown: readonly SessionSummary[]; more: ReactNode } {
  const [all, setAll] = useState(false);
  if (all || loose.length <= LOOSE_SHOWN) return { shown: loose, more: null };
  return {
    shown: loose.slice(0, LOOSE_SHOWN),
    more: (
      <button type="button" className={SMALL_BUTTON} onClick={() => setAll(true)}>
        Show all {loose.length}
      </button>
    ),
  };
}

/** The title of a session with no task, which opens it while agents are on. */
export function LooseTitle({ session, work, dot }: { session: SessionSummary; work: TaskWork; dot: boolean }) {
  const title = sessionTitle(session);
  const { openSession } = work;
  const look = "flex w-full min-w-0 items-center gap-2 text-left text-[12px] leading-5 text-text-base";
  const content = (
    <>
      {dot && <Dot session={session} />}
      <span className="min-w-0 flex-1 truncate">{title}</span>
    </>
  );
  return openSession ? (
    <button type="button" title={title} aria-label={`Open session ${title}`} className={look} onClick={() => openSession(session.id)}>
      {content}
    </button>
  ) : (
    <span title={title} className={look}>{content}</span>
  );
}

/** What a session with no task is doing. */
export function LooseState({ session, work }: { session: SessionSummary; work: TaskWork }) {
  return (
    <span className="flex items-center gap-1 text-[11px] text-text-muted">
      <Dot session={session} />
      {sessionWords(session, work.comparison)}
    </span>
  );
}

/** Links a session that has no task to one of the open tasks. A refusal keeps the picker open. */
export function LinkToTask({ session, work, list }: { session: SessionSummary; work: TaskWork; list: TaskList }) {
  const title = sessionTitle(session);
  const [picking, setPicking] = useState(false);
  const { busy, error, change } = useLinkChange({ id: session.id, title }, null);
  return (
    <div>
      <button type="button" className={SMALL_BUTTON} aria-expanded={picking} aria-label={`Link ${title} to a task`} onClick={() => setPicking(!picking)}>
        <Link2 size={11} aria-hidden="true" />
        Link to a task
      </button>
      {picking && <TaskPicker list={list} busy={busy} onPick={(task) => void change(linkTo(task, work.tracker))} />}
      <Refusal what="link the session" error={error} />
    </div>
  );
}
