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
import { loadInbox, type Inbox } from "./types";

/** localStorage key for the last inbox that loaded, per machine. */
export const INBOX_STORAGE_KEY = "automatic.githubPrs.inbox";

/**
 * Bump when the stored shape changes, so older entries are dropped.
 * Version 2 added the inbox's own login.
 */
export const INBOX_STORAGE_VERSION = 2;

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
  /** Why the last refresh failed. Cleared by the next one that works. */
  error: string | null;
}

const EMPTY: InboxState = { inbox: null, refreshedAt: null, attemptedAt: null, loading: false, error: null };

let state: InboxState = EMPTY;
/** The running refresh, so every caller shares one request. */
let inFlight: Promise<void> | null = null;
/** Bumped by [`clearInbox`], so a refresh that started before it is dropped. */
let generation = 0;
/** How many Pull Requests pages are open. */
let openViews = 0;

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

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isStringOrNull(value: unknown): boolean {
  return value === null || typeof value === "string";
}

function isActor(value: unknown): boolean {
  return isRecord(value) && typeof value.login === "string" && isStringOrNull(value.avatarUrl);
}

function isLabel(value: unknown): boolean {
  return isRecord(value) && typeof value.name === "string" && typeof value.color === "string";
}

function isProjectTag(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.key === "string" &&
    typeof value.name === "string" &&
    isStringOrNull(value.repository) &&
    typeof value.readOnly === "boolean"
  );
}

function isArrayOf(value: unknown, check: (item: unknown) => boolean): boolean {
  return Array.isArray(value) && value.every(check);
}

/**
 * Whether `value` has every field the page reads from a pull request
 * summary, nested ones included. A stored list is checked before use
 * because it may come from an older build or a damaged file, and one bad
 * element would break the page on every start.
 */
function isPullSummary(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.number === "number" &&
    typeof value.title === "string" &&
    typeof value.url === "string" &&
    typeof value.repo === "string" &&
    typeof value.updatedAt === "string" &&
    typeof value.isDraft === "boolean" &&
    (value.author === null || isActor(value.author)) &&
    isStringOrNull(value.reviewDecision) &&
    isStringOrNull(value.checks) &&
    isArrayOf(value.reasons, (r) => typeof r === "string") &&
    isArrayOf(value.projects, isProjectTag) &&
    isArrayOf(value.labels, isLabel)
  );
}

function isInbox(value: unknown): value is Inbox {
  return (
    isRecord(value) &&
    typeof value.login === "string" &&
    isArrayOf(value.pulls, isPullSummary) &&
    isArrayOf(value.projects, isProjectTag) &&
    typeof value.truncated === "boolean"
  );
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
 * Callers that arrive while a refresh runs share it. A failure keeps the
 * last list and records the error. A refresh that [`clearInbox`] overtook
 * is dropped. Never rejects.
 */
export function refreshInbox(): Promise<void> {
  if (inFlight) return inFlight;
  const started = generation;
  update({ loading: true, error: null });
  const request = loadInbox()
    .then((inbox) => {
      if (started !== generation) return;
      const refreshedAt = Date.now();
      saveStored({ inbox, refreshedAt });
      update({ inbox, refreshedAt, attemptedAt: refreshedAt, error: null });
    })
    .catch((e: unknown) => {
      if (started !== generation) return;
      update({ error: String(e), attemptedAt: Date.now() });
    })
    .finally(() => {
      if (started !== generation) return;
      inFlight = null;
      update({ loading: false });
    });
  inFlight = request;
  return request;
}

/**
 * Record a refresh attempt that did not reach GitHub's inbox, such as
 * while signed out, so the background refresh waits a whole rate.
 */
export function markInboxAttempt(): void {
  update({ attemptedAt: Date.now() });
}

/**
 * Forget the stored list, such as when GitHub is signed out or the plugin
 * is turned off. A refresh still running is dropped when it ends.
 */
export function clearInbox(): void {
  generation += 1;
  inFlight = null;
  saveStored(null);
  update({ inbox: null, refreshedAt: null, loading: false, error: null });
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
  hydrate();
  notify();
}

hydrate();
