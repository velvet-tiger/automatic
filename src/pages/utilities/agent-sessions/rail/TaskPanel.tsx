import { useEffect, useState } from "react";
import { sessionsForProject, type TaskLink } from "../../../../lib/agentSessions";
import { isWebUrl, openExternalUrl } from "../../../../lib/externalLinks";
import { compareTasks, toTaskError } from "../../../../plugins/tasks/api";
import { age } from "../../../../plugins/tasks/logic";
import { factsOf, linkTo, outOfStepNow, outOfStepWords, usesTracker } from "../../../../plugins/tasks/sessionLogic";
import { MoveMerged } from "../../../../plugins/tasks/SessionRows";
import { LastStatusChange, StatusPicker } from "../../../../plugins/tasks/StatusPicker";
import { requestShowTask } from "../../../../plugins/tasks/showTask";
import { useLinkChange, type LinkChanger } from "../../../../plugins/tasks/taskLinks";
import { TaskPicker } from "../../../../plugins/tasks/TaskPicker";
import { loadTracker, NO_COMPARISON, readLinkedTask, readTasksToLink, type Comparison } from "../../../../plugins/tasks/tasksStore";
import { TaskText } from "../../../../plugins/tasks/TaskText";
import type { Task, TaskDetail, TaskError, TaskTracker } from "../../../../plugins/tasks/types";
import { useSlow, useStatuses } from "../../../../plugins/tasks/useTasksRefresh";
import { useReadLink, useTasksToLink, type SessionTask } from "../../../../plugins/tasks/useSessionTask";
import { useAgentSessions } from "../AgentSessionsProvider";
import { useRail } from "./RailContext";
import { Act, Actions, Muted, Note, Sub } from "./ui";

/** How much of a description or comment the panel shows. */
const SHORT_TEXT = 400;

/**
 * The task this session is linked to, or the project's open tasks to link it
 * to. Everything is read from the tracker for display only.
 */
export function TaskPanel({ onDone }: { onDone?: () => void }) {
  const { sessionId, task, tasksOn } = useRail();
  const { link, project, projectKey, sessionTitle } = task;
  const changer = useLinkChange({ id: sessionId, title: sessionTitle }, link);
  const [relinking, setRelinking] = useState(false);
  const picking = link === null || relinking;
  useReadLink(projectKey, link, tasksOn, project);
  useTasksToLink(projectKey, tasksOn && picking, project);
  const { tracker } = project;
  const chosen = tracker.status === "chosen" ? tracker.tracker : null;

  const refusal = changer.error !== null && <Note tone="error">Could not change the link: {changer.error}</Note>;
  const pick = (to: TaskLink) => void changer.change(to).then((changed) => changed && setRelinking(false));
  if (picking) {
    return (
      <>
        {link === null ? <Muted>This session is not linked to a task.</Muted> : <Muted>Linked to {link.key} now.</Muted>}
        {refusal}
        <Sub>Link to</Sub>
        <TasksToPick task={task} tracker={chosen} busy={changer.busy} onPick={pick} />
        {link !== null && (
          <Actions>
            <Act onClick={() => setRelinking(false)}>Cancel</Act>
          </Actions>
        )}
      </>
    );
  }
  return (
    <>
      <LinkedTask task={task} link={link} tracker={chosen} />
      {refusal}
      <LinkActions task={task} link={link} tracker={chosen} changer={changer} onRelink={() => setRelinking(true)} onDone={onDone} />
    </>
  );
}

function LinkActions({ task, link, tracker, changer, onRelink, onDone }: {
  task: SessionTask;
  link: TaskLink;
  tracker: TaskTracker | null;
  changer: LinkChanger;
  onRelink: () => void;
  onDone?: () => void;
}) {
  const url = task.read?.detail?.task.url;
  const show = () => {
    requestShowTask({ project: task.projectKey, taskId: link.taskId });
    onDone?.();
  };
  return (
    <Actions>
      {tracker !== null && usesTracker(link, tracker) && <Act onClick={show}>Show in Tasks</Act>}
      {url !== undefined && isWebUrl(url) && <Act onClick={() => void openExternalUrl(url)}>Open in Linear</Act>}
      {tracker !== null && <Act onClick={onRelink}>Link to another task</Act>}
      <Act disabled={changer.busy} onClick={() => void changer.change(null)}>Unlink</Act>
    </Actions>
  );
}

/** The open tasks, or why there are none to show. */
function TasksToPick({ task, tracker, busy, onPick }: {
  task: SessionTask;
  tracker: TaskTracker | null;
  busy: boolean;
  onPick: (link: TaskLink) => void;
}) {
  const { project, projectKey } = task;
  if (tracker === null) return <TrackerState task={task} />;
  const error = project.error ?? project.hold?.error ?? null;
  return (
    <>
      {error !== null && <ReadFailed error={error} busy={project.loading} onRetry={() => void readTasksToLink(projectKey, { asked: true })} />}
      {project.list === null && project.loading && <Muted>Loading the tasks</Muted>}
      {project.list !== null && (
        <div className="px-2">
          <TaskPicker list={project.list} exclude={task.link?.taskId} busy={busy} onPick={(picked) => onPick(linkTo(picked, tracker))} />
        </div>
      )}
    </>
  );
}

/** Why the project has no tracker to read with. */
function TrackerState({ task }: { task: SessionTask }) {
  const { tracker } = task.project;
  if (tracker.status === "failed") {
    return <ReadFailed error={tracker.error} busy={false} onRetry={() => void loadTracker(task.projectKey)} />;
  }
  return <Muted>{tracker.status === "none" ? "This project has no task tracker. Choose one in its Tasks area." : "Loading the task"}</Muted>;
}

/** A failed read, with Try again unless only waiting helps. */
function ReadFailed({ error, busy, onRetry }: { error: TaskError; busy: boolean; onRetry: () => void }) {
  return (
    <div role="alert">
      <Note tone="error">{error.message}</Note>
      {error.kind !== "rate_limited" && (
        <Actions>
          <Act disabled={busy} onClick={onRetry}>Try again</Act>
        </Actions>
      )}
    </div>
  );
}

function LinkedTask({ task, link, tracker }: { task: SessionTask; link: TaskLink; tracker: TaskTracker | null }) {
  const key = <p className="px-2 pt-1 text-[12px] text-text-base">{link.key}</p>;
  if (tracker === null) return <>{key}<TrackerState task={task} /></>;
  if (!usesTracker(link, tracker)) {
    return (
      <>
        {key}
        <Note tone="warn">This project's tasks now come from another account, so this task is not read. Link the session again, or unlink it.</Note>
      </>
    );
  }
  const { read, projectKey } = task;
  const detail = read?.detail ?? null;
  return (
    <>
      {detail === null ? key : <Summary projectKey={projectKey} task={detail.task} readAt={detail.fetched_at} />}
      {read?.error != null && (
        <>
          {detail !== null && <Muted>Showing this task from {age(detail.fetched_at)}.</Muted>}
          <ReadFailed error={read.error} busy={read.loading} onRetry={() => void readLinkedTask(projectKey, link.taskId, { asked: true })} />
        </>
      )}
      {detail === null && read?.error == null && <Muted>Loading the task</Muted>}
      {detail !== null && (
        <>
          <Mismatch key={detail.task.id} projectKey={projectKey} projectName={task.projectName} task={detail.task} readAt={detail.fetched_at} tracker={tracker} />
          <Texts detail={detail} />
        </>
      )}
    </>
  );
}

function Summary({ projectKey, task, readAt }: { projectKey: string; task: Task; readAt: string }) {
  useStatuses(projectKey, readAt);
  return (
    <div className="space-y-1.5 px-2 pt-1 text-[12px]">
      <p className="break-words font-medium leading-snug text-text-base">{task.title}</p>
      <div className="flex items-center gap-2 text-text-muted">
        {task.key}
        <StatusPicker projectKey={projectKey} task={task} explain />
      </div>
      <LastStatusChange task={task} />
    </div>
  );
}

/** The first paragraph, cut to a length the panel can hold. */
function short(text: string): string {
  const first = text.trim().split(/\n\s*\n/, 1)[0]!;
  return first.length <= SHORT_TEXT ? first : `${first.slice(0, SHORT_TEXT).trimEnd()}…`;
}

function Texts({ detail }: { detail: TaskDetail }) {
  const last = detail.comments.reduce<TaskDetail["comments"][number] | null>(
    (newest, comment) => (newest === null || Date.parse(comment.created_at) > Date.parse(newest.created_at) ? comment : newest),
    null,
  );
  return (
    <div className="px-2 py-1 text-[12px]">
      {detail.description.trim() === "" ? <p className="text-text-muted">No description.</p> : <TaskText text={short(detail.description)} sharedBy={2} />}
      {last !== null && (
        <section aria-label="Last comment">
          <div className="-mx-2"><Sub>Last comment</Sub></div>
          <p className="text-[11px] text-text-muted">
            <b className="text-text-base">{last.author ?? "Unknown author"}</b> · {age(last.created_at)}
          </p>
          <TaskText text={short(last.body)} sharedBy={2} />
        </section>
      )}
    </div>
  );
}

/**
 * Where the task and its sessions disagree. Compares this one task by itself
 * and keeps the result here, so the project's own comparison stays as it is.
 * Waits for a turn to end, because a turn changes the work.
 */
function Mismatch({ projectKey, projectName, task, readAt, tracker }: { projectKey: string; projectName: string; task: Task; readAt: string; tracker: TaskTracker }) {
  const { turnActive } = useRail();
  const { sessions: all } = useAgentSessions();
  // Other projects can use the same tracker project, and the engine compares this one only.
  const sessions = sessionsForProject(all, projectKey, projectName);
  const [comparison, setComparison] = useState<Comparison>(NO_COMPARISON);
  const slow = useSlow(comparison.loading);
  const { account } = tracker;
  const facts = JSON.stringify(factsOf(task));
  const links = JSON.stringify(sessions.filter((s) => s.taskLink?.taskId === task.id).map((s) => [s.id, s.archived === true, s.workState ?? null]));
  useEffect(() => {
    if (turnActive) return;
    let current = true;
    const compared = [factsOf(task)];
    setComparison((last) => ({ ...last, loading: true }));
    compareTasks(projectKey, account, compared).then(
      (result) => current && setComparison({ ...NO_COMPARISON, result, facts: compared }),
      (raised: unknown) => current && setComparison((last) => ({ ...last, loading: false, error: toTaskError(raised) })),
    );
    return () => {
      current = false;
    };
    // `facts` and `links` stand for the task and the sessions, which are new objects after each read.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectKey, account, facts, links, readAt, turnActive]);

  const found = outOfStepNow(comparison, [task], sessions, tracker, true).get(task.id);
  return (
    <>
      {found !== undefined && (
        <>
          <Note tone="warn">{outOfStepWords(found, task).long}</Note>
          {found.reason === "merged" && (
            <div className="px-2 py-1">
              <MoveMerged task={task} projectKey={projectKey} />
            </div>
          )}
        </>
      )}
      {turnActive ? (
        <Muted>This task is compared with its sessions when the turn ends.</Muted>
      ) : (
        slow && <Muted>Comparing this task with its sessions</Muted>
      )}
      {comparison.error !== null && <Note>Could not compare this task with its sessions. {comparison.error.message}</Note>}
    </>
  );
}
