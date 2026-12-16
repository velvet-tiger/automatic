/**
 * The pull request inbox, shared by every Pull Requests page and the
 * background refresh.
 *
 * The last list that loaded is kept in localStorage with the account it
 * belongs to and when it loaded. A page that opens shows it at once,
 * without asking GitHub again. A module store shares the state, so a
 * refresh started anywhere updates every open page.
 *
 * The store also counts the Pull Requests pages that are open, so the
 * background refresh can pick its rate.
 */

import { useEffect, useSyncExternalStore } from "react";
import { loadInbox, type Inbox } from "./types";

/** localStorage key for the last inbox that loaded, per machine. */
export const INBOX_STORAGE_KEY = "automatic.githubPrs.inbox";

/** Bump when the stored shape changes, so older entries are dropped. */
const STORAGE_VERSION = 1;

export interface InboxState {
  /** The last list that loaded, or null when none has. */
  inbox: Inbox | null;
  /** The GitHub login the list belongs to. */
  login: string | null;
  /** When the list loaded, in ms since the epoch. */
  refreshedAt: number | null;
  /** Whether a refresh is running. */
  loading: boolean;
  /** Why the last refresh failed. Cleared by the next one that works. */
  error: string | null;
}

const EMPTY: InboxState = { inbox: null, login: null, refreshedAt: null, loading: false, error: null };

let state: InboxState = EMPTY;
/** The running refresh, so every caller shares one request. */
let inFlight: Promise<void> | null = null;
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

/**
 * Whether `value` has the fields the page reads from a pull request
 * summary. A stored list is checked before use because it may come from
 * an older build or a damaged file.
 */
function isPullSummary(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.number === "number" &&
    typeof value.title === "string" &&
    typeof value.url === "string" &&
    typeof value.repo === "string" &&
    typeof value.updatedAt === "string" &&
    Array.isArray(value.reasons) &&
    Array.isArray(value.projects) &&
    Array.isArray(value.labels)
  );
}

function isInbox(value: unknown): value is Inbox {
  return (
    isRecord(value) &&
    Array.isArray(value.pulls) &&
    value.pulls.every(isPullSummary) &&
    Array.isArray(value.projects) &&
    typeof value.truncated === "boolean"
  );
}

/** A stored inbox, as written by [`saveStored`]. */
interface StoredInbox {
  inbox: Inbox;
  login: string;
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
    parsed.version !== STORAGE_VERSION ||
    typeof parsed.login !== "string" ||
    typeof parsed.refreshedAt !== "number" ||
    !Number.isFinite(parsed.refreshedAt) ||
    !isInbox(parsed.inbox)
  ) {
    console.warn("[inboxStore] the stored pull request list does not fit, so it is ignored");
    return null;
  }
  return { inbox: parsed.inbox, login: parsed.login, refreshedAt: parsed.refreshedAt };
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
    else localStorage.setItem(INBOX_STORAGE_KEY, JSON.stringify({ version: STORAGE_VERSION, ...stored }));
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
 * Load the inbox for `login` from GitHub, store it, and tell every page.
 * Callers that arrive while a refresh runs share it. A failure keeps the
 * last list and records the error. Never rejects.
 */
export function refreshInbox(login: string): Promise<void> {
  if (inFlight) return inFlight;
  update({ loading: true, error: null });
  inFlight = loadInbox()
    .then((inbox) => {
      const refreshedAt = Date.now();
      saveStored({ inbox, login, refreshedAt });
      update({ inbox, login, refreshedAt, error: null });
    })
    .catch((e: unknown) => {
      update({ error: String(e) });
    })
    .finally(() => {
      inFlight = null;
      update({ loading: false });
    });
  return inFlight;
}

/** Forget the stored list, such as when the user disconnects GitHub. */
export function clearInbox(): void {
  saveStored(null);
  update({ inbox: null, login: null, refreshedAt: null, error: null });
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
  openViews = 0;
  hydrate();
  notify();
}

hydrate();
