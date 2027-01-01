import { useEffect, useRef } from "react";
import type { TaskLink } from "../../lib/agentSessions";
import { usesTracker } from "./sessionLogic";
import { loadTracker, projectTasks, readLinkedTask, readTasksToLink, useProjectTasks, type OpenTask, type ProjectTasks } from "./tasksStore";

/** The wait before a session reads again by itself, and a little more, so a timer that fires early still reads. */
const NEXT_READ_MS = 61 * 1000;

/** A session's linked task, as the rail's chip and panel show it. */
export interface SessionTask {
  /** The local_key of the session's project. */
  projectKey: string;
  /** The project's name, which an older session has in place of the key. */
  projectName: string;
  sessionTitle: string;
  link: TaskLink | null;
  project: ProjectTasks;
  /** What was read of the linked task, or null before any read. Not read when the link is of another tracker or account. */
  read: OpenTask | null;
}

/** Read the project's tracker, then the linked task if the link still uses it. */
async function readLink(projectKey: string, link: TaskLink, isCurrent: () => boolean): Promise<void> {
  await loadTracker(projectKey);
  const { tracker } = projectTasks(projectKey);
  if (!isCurrent() || tracker.status !== "chosen" || !usesTracker(link, tracker.tracker)) return;
  await readLinkedTask(projectKey, link.taskId, { asked: false, wanted: isCurrent });
}

/**
 * The task an open session is linked to. Reads it in the background when the
 * session opens, and when the window gets focus. `readLinkedTask` leaves out
 * a read that is too soon or held. With no link only the project's tracker
 * setting, a local file, is read. Reads nothing while `enabled` is false.
 */
export function useSessionTask(
  { projectKey, projectName, sessionTitle, link }: Pick<SessionTask, "projectKey" | "projectName" | "sessionTitle" | "link">,
  enabled: boolean,
): SessionTask {
  const project = useProjectTasks(projectKey);
  useReadLink(projectKey, link, enabled, project);
  const { tracker } = project;
  const read =
    link !== null && tracker.status === "chosen" && usesTracker(link, tracker.tracker) ? (project.linked[link.taskId] ?? null) : null;
  return { projectKey, projectName, sessionTitle, link, project, read };
}

/** Reads the link's task while mounted: now, on window focus, when a rate limit ends, and after the project's tracker or key changed (`epoch`). */
export function useReadLink(projectKey: string, link: TaskLink | null, enabled: boolean, project: ProjectTasks): void {
  const { epoch } = project;
  // The list is read again often, with equal links that are new objects.
  const linkKey = link === null ? null : JSON.stringify(link);
  useEffect(() => {
    if (!enabled) return;
    let current = true;
    const read = () => {
      if (document.visibilityState === "hidden") return;
      if (linkKey === null) void loadTracker(projectKey);
      else void readLink(projectKey, JSON.parse(linkKey) as TaskLink, () => current);
    };
    read();
    window.addEventListener("focus", read);
    return () => {
      current = false;
      window.removeEventListener("focus", read);
    };
  }, [projectKey, linkKey, enabled, epoch]);
  useReadAfterLimit(project, enabled && link !== null, () => link !== null && void readLink(projectKey, link, () => true));
}

/** Calls `read` once the project's rate limit has ended, while mounted and visible. */
function useReadAfterLimit({ hold }: ProjectTasks, enabled: boolean, read: () => void): void {
  const until = enabled && hold?.kind === "rate" ? hold.until : null;
  const latest = useRef(read);
  useEffect(() => void (latest.current = read));
  useEffect(() => {
    if (until === null) return;
    const timer = setTimeout(
      () => {
        if (document.visibilityState !== "hidden") latest.current();
      },
      Math.max(until - Date.now() + 1000, NEXT_READ_MS),
    );
    return () => clearTimeout(timer);
  }, [until]);
}

/** Reads the list while a session can pick a task from it (`enabled`), at most once a minute, and when a rate limit ends. */
export function useTasksToLink(projectKey: string, enabled: boolean, project: ProjectTasks): void {
  const { epoch } = project;
  useEffect(() => {
    if (!enabled) return;
    let current = true;
    void loadTracker(projectKey).then(() => {
      if (current && projectTasks(projectKey).tracker.status === "chosen") return readTasksToLink(projectKey, { asked: false, wanted: () => current });
    });
    return () => {
      current = false;
    };
  }, [projectKey, enabled, epoch]);
  useReadAfterLimit(project, enabled, () => void readTasksToLink(projectKey, { asked: false }));
}
