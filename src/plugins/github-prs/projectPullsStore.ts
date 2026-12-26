/**
 * Every open pull request in one project's repositories, for the project's
 * Pull Requests area. The inbox holds only the ones that involve the user.
 *
 * A project's list loads when its area opens, and refreshes with the
 * Refresh button and, while the area is open, at the open rate (see
 * `useInboxPoller`). Nothing loads for a project whose area is closed.
 *
 * Lists are kept in memory only, for the last [`KEPT_PROJECTS`] projects,
 * so going back to a project shows its list at once. Each belongs to the
 * login GitHub reports for the token that fetched it, and only one
 * account's lists are held.
 */

import { useCallback, useEffect, useSyncExternalStore } from "react";
import { withoutClosed } from "./closedPulls";
import { editPull, listsAllOf, samePull } from "./logic";
import { loadProjectPulls, type ProjectPulls, type PullSummary } from "./types";

/** How many projects' lists are kept. The ones refreshed longest ago go first. */
export const KEPT_PROJECTS = 10;

/**
 * An area that opens loads its list again when it is older than this. One
 * request covers a project, so a short time is affordable, and it still
 * spares GitHub while the user moves between a project's areas.
 */
export const PROJECT_FRESH_MS = 60 * 1000;

export interface ProjectPullsState {
  /** The last list that loaded, or null when none has. */
  list: ProjectPulls | null;
  /** When the request for the list started, in ms since the epoch. */
  requestedAt: number | null;
  /** When the list loaded, in ms since the epoch. */
  refreshedAt: number | null;
  /** When the last refresh attempt ended, whether it worked or not, in ms since the epoch. */
  attemptedAt: number | null;
  /** Whether a refresh is running. */
  loading: boolean;
  /** Why the last refresh failed. Cleared by the next one. */
  error: string | null;
}

const EMPTY: ProjectPullsState = {
  list: null,
  requestedAt: null,
  refreshedAt: null,
  attemptedAt: null,
  loading: false,
  error: null,
};

/** Each project's state by its key, the one refreshed longest ago first. */
const states = new Map<string, ProjectPullsState>();
/** The running refresh of each project, so every caller shares one request. */
const inFlight = new Map<string, Promise<void>>();
/** Bumped when every list is dropped, so a refresh that started before is ignored. */
let generation = 0;
/** The login the last list, of a project or the inbox, was fetched as. */
let account: string | null = null;
/** How many open areas show each project. */
const openProjects = new Map<string, number>();

const subscribers = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

function setState(key: string, patch: Partial<ProjectPullsState>): void {
  states.set(key, { ...projectPullsState(key), ...patch });
  notify();
}

/** Drop the lists refreshed longest ago past [`KEPT_PROJECTS`], except those open or loading. */
function trim(): void {
  for (const [key, state] of [...states]) {
    if (states.size <= KEPT_PROJECTS) return;
    if (!openProjects.has(key) && !state.loading) states.delete(key);
  }
}

/**
 * Load a project's list from GitHub. Callers that arrive while its refresh
 * runs share it. A failure keeps the last list and records the error. A
 * refresh that [`clearProjectPulls`] overtook is ignored. Never rejects.
 */
export function refreshProjectPulls(key: string): Promise<void> {
  const running = inFlight.get(key);
  if (running) return running;
  const started = generation;
  const requestedAt = Date.now();
  setState(key, { loading: true, error: null });
  const request = loadProjectPulls(key).then(
    (loaded) => {
      if (started !== generation) return;
      adoptAccount(loaded.login);
      const pulls = withoutClosed(loaded.login, `project:${key}`, loaded.pulls, (repo) => listsAllOf(loaded, repo));
      const refreshedAt = Date.now();
      inFlight.delete(key);
      // Set again at the end of the map, as the last one refreshed.
      states.delete(key);
      const list = { ...loaded, pulls };
      setState(key, { list, requestedAt, refreshedAt, attemptedAt: refreshedAt, loading: false, error: null });
      trim();
    },
  ).catch((e: unknown) => {
    if (started !== generation) return;
    inFlight.delete(key);
    setState(key, { attemptedAt: Date.now(), loading: false, error: String(e) });
  });
  inFlight.set(key, request);
  return request;
}

/**
 * Bring a project's list up to date as its area opens: load it when none
 * is held, the last refresh failed, or it is older than [`PROJECT_FRESH_MS`].
 */
export function openProjectPulls(key: string): void {
  const { list, refreshedAt, error } = projectPullsState(key);
  const fresh = list !== null && error === null && refreshedAt !== null && Date.now() - refreshedAt < PROJECT_FRESH_MS;
  if (!fresh) void refreshProjectPulls(key);
}

/**
 * Take `login` as the account GitHub now answers for. When it changed,
 * drops every list, and every refresh still running for the old one.
 */
export function adoptAccount(login: string): void {
  if (account !== null && account !== login) clearProjectPulls();
  account = login;
}

/** Forget every project's list. Refreshes still running are ignored when they end. */
export function clearProjectPulls(): void {
  generation += 1;
  account = null;
  inFlight.clear();
  states.clear();
  notify();
}

/** The rows of one pull request in the lists fetched as `login`. */
export function projectRows(login: string, repo: string, number: number): PullSummary[] {
  return [...states.values()].flatMap(({ list }) =>
    list !== null && list.login === login ? list.pulls.filter((pull) => samePull(pull, { repo, number })) : [],
  );
}

/** Change one pull request's row in every list fetched as `login`. Null from `edit` removes it. */
export function editProjectPull(
  login: string,
  repo: string,
  number: number,
  edit: (row: PullSummary) => PullSummary | null,
): void {
  let changed = false;
  for (const [key, state] of states) {
    if (state.list === null || state.list.login !== login) continue;
    const pulls = editPull(state.list.pulls, { repo, number }, edit);
    if (pulls === state.list.pulls) continue;
    // Setting a key the map holds keeps its place, so the loop is safe.
    states.set(key, { ...state, list: { ...state.list, pulls } });
    changed = true;
  }
  if (changed) notify();
}

/**
 * Record a refresh attempt that did not reach GitHub, such as while signed
 * out, so the background refresh waits a whole rate.
 */
export function markProjectAttempt(key: string): void {
  setState(key, { attemptedAt: Date.now() });
}

/** A project's state now, for code outside React. */
export function projectPullsState(key: string): ProjectPullsState {
  return states.get(key) ?? EMPTY;
}

/** The keys of the projects whose Pull Requests area is open. */
export function openProjectKeys(): string[] {
  return [...openProjects.keys()];
}

/**
 * A project's state, re-rendering on every change. Counts its area as open
 * while mounted. With no project it stays empty.
 */
export function useProjectPulls(key: string | null): ProjectPullsState {
  useEffect(() => {
    if (key === null) return;
    openProjects.set(key, (openProjects.get(key) ?? 0) + 1);
    return () => {
      const count = (openProjects.get(key) ?? 1) - 1;
      if (count > 0) openProjects.set(key, count);
      else openProjects.delete(key);
    };
  }, [key]);
  const read = useCallback(() => (key === null ? EMPTY : projectPullsState(key)), [key]);
  return useSyncExternalStore(subscribe, read, read);
}

/** Test hook: drop the shared state, as at start-up. */
export function resetProjectPullsStoreForTests(): void {
  openProjects.clear();
  clearProjectPulls();
}
