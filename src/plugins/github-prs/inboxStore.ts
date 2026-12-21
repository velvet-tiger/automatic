/**
 * The pull request inbox, shared by every Pull Requests page and the
 * background refresh.
 *
 * The last list that loaded is kept in localStorage with when it loaded.
 * The list carries the login of the account GitHub fetched it as. A page
 * that opens shows it at once, without asking GitHub again. A module store
 * shares the state, so a refresh started anywhere updates every open page.
 *
 * The store also counts the Pull Requests pages that are open, so the
 * background refresh can pick its rate.
 */

import { useEffect, useSyncExternalStore } from "react";
import { clearPulls, preloadPulls } from "./pullPageStore";
import { isInbox, isRecord } from "./storedShapes";
import { loadInbox, type Inbox, type PullDetail, type PullSummary } from "./types";

/** localStorage key for the last inbox that loaded, per machine. */
export const INBOX_STORAGE_KEY = "automatic.githubPrs.inbox";

/**
 * Bump when the stored shape changes, so older entries are dropped.
 * Version 2 added the inbox's own login. Version 3 added
 * `isCrossRepository`, which session matching needs.
 */
export const INBOX_STORAGE_VERSION = 3;

export interface InboxState {
  /** The last list that loaded, or null when none has. */
  inbox: Inbox | null;
  /** When the list loaded, in ms since the epoch. */
  refreshedAt: number | null;
  /**
   * When the last refresh attempt ended, whether it worked or not, in ms
   * since the epoch. Not stored, so each start may try once.
   */
  attemptedAt: number | null;
  /** Whether a refresh is running. */
  loading: boolean;
  /**
   * Whether the running refresh shows in the Task Log: one the user asked
   * for, by opening a Pull Requests page or choosing Refresh. A timed
   * background refresh does not, unless a caller that does joins it.
   */
  logged: boolean;
  /** Why the last refresh failed. Cleared by the next one that works. */
  error: string | null;
}

const EMPTY: InboxState = {
  inbox: null,
  refreshedAt: null,
  attemptedAt: null,
  loading: false,
  logged: false,
  error: null,
};

/** How a refresh was asked for. */
export interface RefreshOptions {
  /** Show the refresh in the Task Log. See [`InboxState.logged`]. */
  logged?: boolean;
}

let state: InboxState = EMPTY;
/** The running refresh, so every caller shares one request. */
let inFlight: Promise<void> | null = null;
/** Bumped by [`clearInbox`], so a refresh that started before it is dropped. */
let generation = 0;
/** How many Pull Requests pages are open. */
let openViews = 0;
/**
 * Pull requests known to be merged or closed, by `repo#number`, with when
 * they closed in ms since the epoch. GitHub's search lags a merge by
 * seconds to minutes, so a refresh can still list one as open. A listed
 * pull request is left out while it has no change after that time, so a
 * reopened one shows again. An entry goes once a refresh no longer lists it.
 * Not stored: the stored list is already saved without these rows.
 */
const closedPulls = new Map<string, number>();

function pullKey(repo: string, number: number): string {
  return `${repo}#${number}`;
}

/** `pull` is closed as far as [`closedPulls`] knows, with no change since. */
function knownClosed(pull: PullSummary): boolean {
  const closedAt = closedPulls.get(pullKey(pull.repo, pull.number));
  return closedAt !== undefined && Date.parse(pull.updatedAt) <= closedAt;
}

/**
 * `inbox` without the pull requests known to be closed. Forgets each
 * closed entry that the list no longer holds, or that changed since.
 */
function withoutClosed(inbox: Inbox): Inbox {
  if (closedPulls.size === 0) return inbox;
  const listed = new Map(inbox.pulls.map((pull) => [pullKey(pull.repo, pull.number), pull]));
  for (const key of [...closedPulls.keys()]) {
    const pull = listed.get(key);
    if (pull === undefined || !knownClosed(pull)) closedPulls.delete(key);
  }
  const pulls = inbox.pulls.filter((pull) => !knownClosed(pull));
  return pulls.length === inbox.pulls.length ? inbox : { ...inbox, pulls };
}

const subscribers = new Set<() => void>();
const openListeners = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

function update(patch: Partial<InboxState>): void {
  state = { ...state, ...patch };
  notify();
}

/** A stored inbox, as written by [`saveStored`]. */
interface StoredInbox {
  inbox: Inbox;
  refreshedAt: number;
}

/**
 * Parse a stored inbox. Returns null for nothing stored, and for anything
 * that does not fit, which is logged and then ignored.
 */
export function parseStoredInbox(raw: string | null): StoredInbox | null {
  if (raw === null) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (e: unknown) {
    if (!(e instanceof SyntaxError)) throw e;
    console.warn("[inboxStore] the stored pull request list is not JSON, so it is ignored:", e.message);
    return null;
  }
  if (
    !isRecord(parsed) ||
    parsed.version !== INBOX_STORAGE_VERSION ||
    typeof parsed.refreshedAt !== "number" ||
    !Number.isFinite(parsed.refreshedAt) ||
    !isInbox(parsed.inbox)
  ) {
    console.warn("[inboxStore] the stored pull request list does not fit, so it is ignored");
    return null;
  }
  return { inbox: parsed.inbox, refreshedAt: parsed.refreshedAt };
}

function readStored(): StoredInbox | null {
  try {
    return parseStoredInbox(localStorage.getItem(INBOX_STORAGE_KEY));
  } catch (e: unknown) {
    // localStorage can be unavailable. The page then loads the list itself.
    console.warn("[inboxStore] could not read the stored pull request list:", e);
    return null;
  }
}

function saveStored(stored: StoredInbox | null): void {
  try {
    if (stored === null) localStorage.removeItem(INBOX_STORAGE_KEY);
    else localStorage.setItem(INBOX_STORAGE_KEY, JSON.stringify({ version: INBOX_STORAGE_VERSION, ...stored }));
  } catch (e: unknown) {
    // A full or unavailable localStorage only costs the next start a fetch.
    console.warn("[inboxStore] could not store the pull request list:", e);
  }
}

function hydrate(): void {
  const stored = readStored();
  state = stored ? { ...EMPTY, ...stored } : EMPTY;
}

/**
 * Load the inbox from GitHub, store it, and tell every page. The list is
 * filed under the login GitHub reports for the token that fetched it.
 * Starts preloading the pages of its most recent pull requests.
 * Callers that arrive while a refresh runs share it. A failure keeps the
 * last list and records the error. A refresh that [`clearInbox`] overtook
 * is dropped. `logged` shows it in the Task Log. Never rejects.
 */
export function refreshInbox({ logged = false }: RefreshOptions = {}): Promise<void> {
  if (inFlight) {
    if (logged && !state.logged) update({ logged: true });
    return inFlight;
  }
  const started = generation;
  update({ loading: true, logged, error: null });
  const request = loadInbox()
    .then((loaded) => {
      if (started !== generation) return;
      const inbox = withoutClosed(loaded);
      const refreshedAt = Date.now();
      saveStored({ inbox, refreshedAt });
      update({ inbox, refreshedAt, attemptedAt: refreshedAt, error: null });
      preloadPulls(inbox);
    })
    .catch((e: unknown) => {
      if (started !== generation) return;
      update({ error: String(e), attemptedAt: Date.now() });
    })
    .finally(() => {
      if (started !== generation) return;
      inFlight = null;
      update({ loading: false, logged: false });
    });
  inFlight = request;
  return request;
}

/** Store `inbox` as the current list, keeping when it loaded. */
function replaceList(inbox: Inbox): void {
  if (state.refreshedAt !== null) saveStored({ inbox, refreshedAt: state.refreshedAt });
  update({ inbox });
}

/**
 * Take the state GitHub just reported for one pull request into the list
 * fetched as `login`, without waiting for the next refresh. A merged or
 * closed one leaves the list, and a refresh that still finds it, while
 * GitHub's search catches up, leaves it out. An open one has its row
 * updated. A detail older than its row, such as a cached one, is ignored.
 */
export function applyPullDetail(login: string, detail: PullDetail): void {
  const current = state.inbox;
  if (current === null || current.login !== login) return;
  const key = pullKey(detail.repo, detail.number);
  const row = current.pulls.find((pull) => pull.repo === detail.repo && pull.number === detail.number);
  const updatedAt = Date.parse(detail.updatedAt);
  if (row !== undefined && updatedAt < Date.parse(row.updatedAt)) return;

  if (detail.state !== "OPEN") {
    const closedAt = closedPulls.get(key);
    // A newer detail, such as of a reopened pull request, moved this entry
    // on. A merge made here has no time yet, so any detail sets it.
    if (row === undefined && closedAt !== undefined && Number.isFinite(closedAt) && closedAt > updatedAt) return;
    closedPulls.set(key, updatedAt);
    if (row !== undefined) replaceList({ ...current, pulls: current.pulls.filter((pull) => pull !== row) });
    return;
  }

  closedPulls.delete(key);
  if (row === undefined) return;
  const next: PullSummary = {
    ...row,
    title: detail.title,
    isDraft: detail.isDraft,
    updatedAt: detail.updatedAt,
    reviewDecision: detail.reviewDecision,
    mergeable: detail.mergeable,
    checks: detail.checksState,
    additions: detail.additions,
    deletions: detail.deletions,
    headRef: detail.headRef,
    baseRef: detail.baseRef,
    isCrossRepository: detail.isCrossRepository,
    labels: detail.labels,
  };
  if (JSON.stringify(next) === JSON.stringify(row)) return;
  replaceList({ ...current, pulls: current.pulls.map((pull) => (pull === row ? next : pull)) });
}

/**
 * Take a merge GitHub just made of one pull request into the list fetched
 * as `login`: its row leaves the list at once. Its detail, loaded next,
 * records when it closed, which lets a later reopen show it again.
 */
export function markPullMerged(login: string, repo: string, number: number): void {
  const current = state.inbox;
  if (current === null || current.login !== login) return;
  closedPulls.set(pullKey(repo, number), Number.POSITIVE_INFINITY);
  const pulls = current.pulls.filter((pull) => pull.repo !== repo || pull.number !== number);
  if (pulls.length !== current.pulls.length) replaceList({ ...current, pulls });
}

/**
 * Record a refresh attempt that did not reach GitHub's inbox, such as
 * while signed out, so the background refresh waits a whole rate.
 */
export function markInboxAttempt(): void {
  update({ attemptedAt: Date.now() });
}

/**
 * Forget the stored list and the cached pull request pages, such as when
 * GitHub is signed out or the plugin is turned off. A refresh still running is dropped when it ends.
 */
export function clearInbox(): void {
  generation += 1;
  inFlight = null;
  closedPulls.clear();
  saveStored(null);
  clearPulls();
  update({ inbox: null, refreshedAt: null, loading: false, logged: false, error: null });
}

/** The inbox state now, for code outside React. */
export function inboxState(): InboxState {
  return state;
}

/** The inbox state. Re-renders on every change. */
export function useInboxState(): InboxState {
  return useSyncExternalStore(subscribe, () => state, () => state);
}

/** How many Pull Requests pages are open. */
export function openViewCount(): number {
  return openViews;
}

/** Call `listener` each time the first Pull Requests page opens. Returns the unsubscribe. */
export function onFirstViewOpened(listener: () => void): () => void {
  openListeners.add(listener);
  return () => openListeners.delete(listener);
}

/** Count the calling page as an open Pull Requests page while it is mounted. */
export function usePullRequestsViewOpen(): void {
  useEffect(() => {
    openViews += 1;
    if (openViews === 1) for (const listener of openListeners) listener();
    return () => {
      openViews -= 1;
    };
  }, []);
}

/** Test hook: drop the shared state and read localStorage again, as at start-up. */
export function resetInboxStoreForTests(): void {
  inFlight = null;
  generation += 1;
  openViews = 0;
  closedPulls.clear();
  hydrate();
  notify();
}

hydrate();
