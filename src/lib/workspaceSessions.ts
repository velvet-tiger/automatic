/**
 * Session facts the Workspace shows outside the session pane: the state dot
 * of each project in the project tree, the sessions on the front page strip,
 * and why a project cannot take a new session.
 */
import { isSetAside, mostUrgentState, sessionState, type SessionState, type SessionSummary } from "./agentSessions";
import { resolveProjectKey } from "./projectIdentity";
import type { ProjectSummary } from "../pages/workspace/projects/types";

/**
 * The most urgent running state of each project's sessions, keyed by
 * local_key. A project with no running session has no entry. A session
 * saved under a project name (before keys existed) counts for the project
 * with that name. A session whose project is not known is left out.
 *
 * @param sessions every saved session
 * @param summaries the registered projects
 */
export function sessionStatesByProject(
  sessions: readonly SessionSummary[],
  summaries: readonly ProjectSummary[],
): Map<string, SessionState> {
  const byProject = new Map<string, (SessionState | null)[]>();
  for (const session of sessions) {
    if (isSetAside(session)) continue;
    const key = resolveProjectKey(summaries, session.project);
    if (key === null) continue;
    const list = byProject.get(key);
    if (list) list.push(sessionState(session));
    else byProject.set(key, [sessionState(session)]);
  }
  const states = new Map<string, SessionState>();
  for (const [key, list] of byProject) {
    const state = mostUrgentState(list);
    if (state !== null) states.set(key, state);
  }
  return states;
}

/**
 * The sessions the front page lists: running ones that need the user
 * first, then the other running ones. Held, paused and ended sessions are left out.
 * Each part keeps the order it was given.
 */
export function stripSessions(sessions: readonly SessionSummary[]): SessionSummary[] {
  const running = sessions.filter((s) => !isSetAside(s) && sessionState(s) !== null);
  return [
    ...running.filter((s) => sessionState(s) === "needsYou"),
    ...running.filter((s) => sessionState(s) !== "needsYou"),
  ];
}

/**
 * The local_key for a session's project. Sessions saved before keys existed
 * name their project; a name maps to the key of the one project with that
 * name. A project that matches nothing, or a name two projects share, is
 * returned as it is.
 *
 * @param project the session's `project` field: a key or a name
 * @param projects the known projects, by key and name
 */
export function sessionProjectKey(project: string, projects: readonly { key: string; name: string }[]): string {
  if (projects.some((p) => p.key === project)) return project;
  const named = projects.filter((p) => p.name.toLowerCase() === project.toLowerCase());
  return named.length === 1 ? named[0]!.key : project;
}

/**
 * Why a new session cannot start in the project, or null when it can. A
 * session runs in the project folder, so a project without one cannot take
 * a session. A read-only project cannot take one either.
 */
export function newSessionBlockedReason(hasFolder: boolean, readOnly: boolean): string | null {
  if (!hasFolder) return "This project has no folder, so a session has nowhere to run.";
  if (readOnly) return "This project is read-only, so it cannot take a new session.";
  return null;
}
