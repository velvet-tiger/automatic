/**
 * Cached pull request pages: each pull request's detail and files, so a
 * page opens at once instead of waiting for GitHub.
 *
 * After each list loads, the pages of its most recently updated pull
 * requests load in the background, a few at a time. A page loads again
 * only when its list entry changed. Details are kept in localStorage, so
 * they show at once after a restart too. Files can be megabytes of diff,
 * so they stay in memory, within a budget.
 *
 * Pages belong to the account they loaded as. A page for another account
 * is never shown.
 */

import { useEffect, useSyncExternalStore } from "react";
import { isPullDetail, isRecord } from "./storedShapes";
import { loadDetail, loadFiles, type Inbox, type PullDetail, type PullFiles, type PullSummary } from "./types";

/** localStorage key for the stored pull request details, per machine. */
export const PULL_STORAGE_KEY = "automatic.githubPrs.pullDetails";

/** Bump when the stored shape changes, so older entries are dropped. */
export const PULL_STORAGE_VERSION = 1;

/** How many of the list's most recently updated pull requests preload. */
export const PRELOAD_LIMIT = 50;

/** How many pull requests load at once during a preload. */
export const PRELOAD_CONCURRENCY = 2;

/** Diff text, in characters, kept in memory before the least recently used is dropped. */
export const FILES_BUDGET = 64 * 1024 * 1024;

/**
 * Stored detail text, in characters, kept in localStorage. Past it the
 * details loaded longest ago are left out, so the store cannot crowd out
 * the rest of the app's settings. Review bodies can be long.
 */
export const STORED_DETAILS_BUDGET = 1_500_000;

/** Preload failures in a row that stop the preload, such as when GitHub limits the rate. */
export const PRELOAD_FAILURE_LIMIT = 3;

/** A page that loaded more recently than this is not loaded again when it opens. */
export const OPEN_FRESH_MS = 60 * 1000;

/** One pull request's cached page. */
export interface PullPage {
  detail: PullDetail | null;
  /**
   * The list entry's fingerprint when the detail loaded, or null when it
   * loaded for a pull request outside the list.
   */
  detailFingerprint: string | null;
  /** When the detail loaded, in ms since the epoch. */
  detailLoadedAt: number | null;
  files: PullFiles | null;
  filesFingerprint: string | null;
  /** Why the last detail load failed. Cleared by the next one that works. */
  detailError: string | null;
  /** Why the last files load failed. Cleared by the next one that works. */
  filesError: string | null;
}

interface PullPagesState {
  /** The GitHub login the pages loaded as, or null before any did. */
  login: string | null;
  pages: Readonly<Record<string, PullPage>>;
}

const EMPTY: PullPagesState = { login: null, pages: {} };

let state: PullPagesState = EMPTY;
/** Bumped by [`clearPulls`] and an account change, so loads that started before are dropped. */
let generation = 0;
/** The running load for each page and the parts it loads, so callers share one. */
const inFlight = new Map<string, { promise: Promise<void>; seq: number; parts: LoadParts }>();
/** The newest load started for each page. An older one that ends later is dropped. */
const latestSeq = new Map<string, number>();
let nextSeq = 0;
/** Pages the preload still has to load, most recent first. */
let queue: { repo: string; number: number; fingerprint: string }[] = [];
/** Preload workers running for [`workersGeneration`]. Workers of an older generation stop. */
let workers = 0;
let workersGeneration = 0;
/** The diff budget in force. Only tests change it. */
let filesBudget = FILES_BUDGET;
/** When each page's files were last shown or loaded, for the memory budget. */
const filesUsedAt = new Map<string, number>();
/** Whether a preload ran, or was tried, since start-up. */
let preloaded = false;
/**
 * The fingerprint each page had when its preload failed. The preload
 * skips the page until its list entry changes, so one pull request that
 * always fails, such as in an organisation that needs SSO, does not hold
 * up the rest on every refresh. Opening the page still tries it.
 */
const failedFingerprint = new Map<string, string | null>();
/** Preload failures in a row, across workers. */
let failuresInRow = 0;
/**
 * The fingerprint of files dropped for the memory budget. The preload
 * does not load them again until the list entry changes. Opening the page does.
 */
const droppedFiles = new Map<string, string | null>();
/** How many panes show each page. An open page is never dropped. */
const openPages = new Map<string, number>();
/** Whether a preload load changed the details since they were last stored. */
let unsaved = false;

const subscribers = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

/** The cache key for a pull request. */
export function pullKey(repo: string, number: number): string {
  return `${repo}#${number}`;
}

/**
 * What must match for a cached page to be current with its list entry.
 * `updatedAt` alone misses checks that finish, and GitHub working out
 * whether the branch merges.
 */
export function pullFingerprint(pull: PullSummary): string {
  return [pull.updatedAt, pull.checks ?? "", pull.reviewDecision ?? "", pull.mergeable].join("|");
}

function blankPage(): PullPage {
  return {
    detail: null,
    detailFingerprint: null,
    detailLoadedAt: null,
    files: null,
    filesFingerprint: null,
    detailError: null,
    filesError: null,
  };
}

function setPage(key: string, patch: Partial<PullPage>): void {
  const page = { ...(state.pages[key] ?? blankPage()), ...patch };
  state = { ...state, pages: { ...state.pages, [key]: page } };
}

/** A stored detail, as written by [`saveStored`]. */
interface StoredDetail {
  detail: PullDetail;
  fingerprint: string | null;
  loadedAt: number;
}

interface StoredPulls {
  login: string;
  details: Record<string, StoredDetail>;
}

function isStoredDetail(value: unknown): value is StoredDetail {
  return (
    isRecord(value) &&
    isPullDetail(value.detail) &&
    (value.fingerprint === null || typeof value.fingerprint === "string") &&
    typeof value.loadedAt === "number" &&
    Number.isFinite(value.loadedAt)
  );
}

/**
 * Parse the stored details. Returns null for nothing stored, and for a
 * store that does not fit, which is logged and ignored. A single entry
 * that does not fit is dropped and the rest kept.
 */
export function parseStoredPulls(raw: string | null): StoredPulls | null {
  if (raw === null) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (e: unknown) {
    if (!(e instanceof SyntaxError)) throw e;
    console.warn("[pullPageStore] the stored pull request details are not JSON, so they are ignored:", e.message);
    return null;
  }
  if (
    !isRecord(parsed) ||
    parsed.version !== PULL_STORAGE_VERSION ||
    typeof parsed.login !== "string" ||
    !isRecord(parsed.details)
  ) {
    console.warn("[pullPageStore] the stored pull request details do not fit, so they are ignored");
    return null;
  }
  const details: Record<string, StoredDetail> = {};
  for (const [key, entry] of Object.entries(parsed.details)) {
    if (isStoredDetail(entry) && key === pullKey(entry.detail.repo, entry.detail.number)) details[key] = entry;
    else console.warn("[pullPageStore] a stored pull request detail does not fit, so it is ignored:", key);
  }
  return { login: parsed.login, details };
}

function readStored(): StoredPulls | null {
  try {
    return parseStoredPulls(localStorage.getItem(PULL_STORAGE_KEY));
  } catch (e: unknown) {
    // localStorage can be unavailable. Pages then load when opened.
    console.warn("[pullPageStore] could not read the stored pull request details:", e);
    return null;
  }
}

/**
 * Store the loaded details, newest first, up to [`STORED_DETAILS_BUDGET`],
 * or remove the store when no account is set.
 */
function saveStored(): void {
  unsaved = false;
  try {
    if (state.login === null) {
      localStorage.removeItem(PULL_STORAGE_KEY);
      return;
    }
    const entries: [string, StoredDetail][] = [];
    for (const [key, page] of Object.entries(state.pages)) {
      if (page.detail && page.detailLoadedAt !== null) {
        entries.push([key, { detail: page.detail, fingerprint: page.detailFingerprint, loadedAt: page.detailLoadedAt }]);
      }
    }
    entries.sort(([, a], [, b]) => b.loadedAt - a.loadedAt);
    const details: Record<string, StoredDetail> = {};
    let size = 0;
    for (const [key, entry] of entries) {
      size += JSON.stringify(entry).length;
      if (size > STORED_DETAILS_BUDGET) break;
      details[key] = entry;
    }
    localStorage.setItem(PULL_STORAGE_KEY, JSON.stringify({ version: PULL_STORAGE_VERSION, login: state.login, details }));
  } catch (e: unknown) {
    // A full or unavailable localStorage only costs the next start a load per page.
    console.warn("[pullPageStore] could not store the pull request details:", e);
  }
}

function hydrate(): void {
  const stored = readStored();
  if (!stored) {
    state = EMPTY;
    return;
  }
  const pages: Record<string, PullPage> = {};
  for (const [key, entry] of Object.entries(stored.details)) {
    pages[key] = {
      ...blankPage(),
      detail: entry.detail,
      detailFingerprint: entry.fingerprint,
      detailLoadedAt: entry.loadedAt,
    };
  }
  state = { login: stored.login, pages };
}

/** Forget the per-page bookkeeping and stop running loads and the preload. */
function dropRunning(): void {
  generation += 1;
  inFlight.clear();
  latestSeq.clear();
  filesUsedAt.clear();
  failedFingerprint.clear();
  droppedFiles.clear();
  queue = [];
  unsaved = false;
}

/**
 * Make `login` the account the pages belong to. Pages of another account
 * are dropped, and loads they started are ignored when they end.
 */
function adoptAccount(login: string): void {
  if (state.login === login) return;
  dropRunning();
  state = { login, pages: {} };
  saveStored();
  notify();
}

/** Total diff text held in memory. */
function filesSize(files: PullFiles): number {
  return files.files.reduce((sum, file) => sum + (file.patch?.length ?? 0), 0);
}

/**
 * Drop the files of the least recently used pages until the diff text in
 * memory fits the budget. `keep` is never dropped.
 */
function trimFiles(keep: string): void {
  const held = Object.entries(state.pages)
    .filter(([key, page]) => key !== keep && page.files !== null)
    .sort(([a], [b]) => (filesUsedAt.get(a) ?? 0) - (filesUsedAt.get(b) ?? 0));
  let total = Object.values(state.pages).reduce((sum, page) => sum + (page.files ? filesSize(page.files) : 0), 0);
  for (const [key, page] of held) {
    if (total <= filesBudget) break;
    total -= filesSize(page.files!);
    droppedFiles.set(key, page.filesFingerprint);
    setPage(key, { files: null, filesFingerprint: null });
  }
}

interface LoadParts {
  detail: boolean;
  files: boolean;
}

/**
 * Load the parts of one page that `parts` names, as `login`, and cache
 * them under `fingerprint`. A caller that arrives while a load of the page
 * runs shares it when that load covers the parts it wants. Otherwise, or
 * with `force`, a new load starts for both callers' parts, and its answer
 * wins. Errors of the parts that load are cleared when it starts and set
 * again if they fail. `persist` stores the details at once; a preload
 * stores them once it ends. Resolves to whether every part loaded. Never
 * rejects.
 */
function loadPage(
  login: string,
  repo: string,
  number: number,
  fingerprint: string | null,
  wanted: LoadParts,
  options: { force: boolean; persist: boolean },
): Promise<boolean> {
  adoptAccount(login);
  const key = pullKey(repo, number);
  const running = inFlight.get(key);
  const covered = running !== undefined && (running.parts.detail || !wanted.detail) && (running.parts.files || !wanted.files);
  if (running && covered && !options.force) return running.promise.then(() => pageFailed(key) === false);
  const parts = running
    ? { detail: wanted.detail || running.parts.detail, files: wanted.files || running.parts.files }
    : wanted;
  const started = generation;
  const seq = ++nextSeq;
  latestSeq.set(key, seq);
  const current = () => started === generation && latestSeq.get(key) === seq;
  let ok = true;

  if (state.pages[key]) {
    setPage(key, {
      ...(parts.detail ? { detailError: null } : {}),
      ...(parts.files ? { filesError: null } : {}),
    });
    notify();
  }

  const detailLoad = parts.detail
    ? loadDetail(repo, number).then(
        (detail) => {
          if (!current()) return;
          setPage(key, { detail, detailFingerprint: fingerprint, detailLoadedAt: Date.now(), detailError: null });
          if (options.persist) saveStored();
          else unsaved = true;
          notify();
        },
        (e: unknown) => {
          ok = false;
          if (!current()) return;
          setPage(key, { detailError: String(e) });
          notify();
        },
      )
    : Promise.resolve();
  const filesLoad = parts.files
    ? loadFiles(repo, number).then(
        (files) => {
          if (!current()) return;
          filesUsedAt.set(key, Date.now());
          droppedFiles.delete(key);
          setPage(key, { files, filesFingerprint: fingerprint, filesError: null });
          trimFiles(key);
          notify();
        },
        (e: unknown) => {
          ok = false;
          if (!current()) return;
          setPage(key, { filesError: String(e) });
          notify();
        },
      )
    : Promise.resolve();

  const promise = Promise.all([detailLoad, filesLoad]).then(() => {
    if (inFlight.get(key)?.seq === seq) inFlight.delete(key);
    if (ok && current()) failedFingerprint.delete(key);
  });
  inFlight.set(key, { promise, seq, parts });
  return promise.then(() => ok);
}

function pageFailed(key: string): boolean {
  const page = state.pages[key];
  return page !== undefined && (page.detailError !== null || page.filesError !== null);
}

/**
 * Which parts of a page the preload should load: those missing or older
 * than `fingerprint`. Files dropped for the memory budget, and a page
 * whose preload failed, wait until the list entry changes.
 */
function preloadParts(key: string, fingerprint: string): LoadParts {
  const none = { detail: false, files: false };
  if (failedFingerprint.has(key) && failedFingerprint.get(key) === fingerprint) return none;
  const page = state.pages[key];
  return {
    detail: !page?.detail || page.detailFingerprint !== fingerprint,
    files: page?.files ? page.filesFingerprint !== fingerprint : droppedFiles.get(key) !== fingerprint,
  };
}

/**
 * Run the preload queue until it is empty. A pull request that fails is
 * skipped. [`PRELOAD_FAILURE_LIMIT`] failures in a row stop the preload,
 * since the rest would most likely fail the same way, such as when GitHub
 * limits the rate. The next list refresh tries again. The last worker to
 * end stores the details.
 */
async function drainQueue(login: string): Promise<void> {
  const started = generation;
  workers += 1;
  try {
    while (started === generation) {
      const next = queue.shift();
      if (!next) break;
      const key = pullKey(next.repo, next.number);
      const parts = preloadParts(key, next.fingerprint);
      if (!parts.detail && !parts.files) continue;
      const ok = await loadPage(login, next.repo, next.number, next.fingerprint, parts, { force: false, persist: false });
      if (started !== generation) break;
      if (ok) {
        failuresInRow = 0;
        continue;
      }
      failedFingerprint.set(key, next.fingerprint);
      failuresInRow += 1;
      if (failuresInRow >= PRELOAD_FAILURE_LIMIT) {
        console.warn("[pullPageStore] several pull requests did not load, so the preload stops until the next refresh");
        queue = [];
      }
    }
  } finally {
    if (started === workersGeneration) {
      workers -= 1;
      if (workers === 0 && started === generation && unsaved) saveStored();
    }
  }
}

/**
 * Preload the pages of the [`PRELOAD_LIMIT`] most recently updated pull
 * requests in `inbox`, loading only the parts that are missing or older
 * than their list entry. Pages of pull requests that left the list are
 * dropped, unless a pane shows them. A preload already running takes over
 * the new list.
 */
export function preloadPulls(inbox: Inbox): void {
  preloaded = true;
  adoptAccount(inbox.login);

  const listed = new Set(inbox.pulls.map((pull) => pullKey(pull.repo, pull.number)));
  const kept = Object.fromEntries(
    Object.entries(state.pages).filter(([key]) => listed.has(key) || openPages.has(key)),
  );
  if (Object.keys(kept).length !== Object.keys(state.pages).length) {
    state = { ...state, pages: kept };
    saveStored();
    notify();
  }

  failuresInRow = 0;
  queue = [...inbox.pulls]
    .sort((a, b) => Date.parse(b.updatedAt) - Date.parse(a.updatedAt))
    .slice(0, PRELOAD_LIMIT)
    .map((pull) => ({ repo: pull.repo, number: pull.number, fingerprint: pullFingerprint(pull) }));
  if (workersGeneration !== generation) {
    workersGeneration = generation;
    workers = 0;
  }
  const login = inbox.login;
  while (workers < PRELOAD_CONCURRENCY && queue.length > 0) void drainQueue(login);
}

/** Whether a preload ran, or was tried, since start-up. */
export function pullsPreloaded(): boolean {
  return preloaded;
}

/**
 * Record that the start-up preload was tried, even if it could not run,
 * so the background refresh does not check the sign-in for it again.
 */
export function markPreloadTried(): void {
  preloaded = true;
}

/**
 * Bring an opened page up to date. Loads the parts that are missing or
 * older than `fingerprint`, and loads the whole page again when it is
 * older than [`OPEN_FRESH_MS`], since the list may be minutes old. The
 * cached page shows meanwhile. With `force`, such as after a review or a
 * merge, loads the whole page again at once.
 */
export function openPull(
  login: string,
  repo: string,
  number: number,
  fingerprint: string | null,
  force = false,
): Promise<boolean> {
  const key = pullKey(repo, number);
  filesUsedAt.set(key, Date.now());
  const page = state.login === login ? state.pages[key] : undefined;
  const fresh =
    page?.detail != null &&
    page.files !== null &&
    page.detailLoadedAt !== null &&
    Date.now() - page.detailLoadedAt < OPEN_FRESH_MS &&
    (fingerprint === null || (page.detailFingerprint === fingerprint && page.filesFingerprint === fingerprint));
  if (fresh && !force) return Promise.resolve(true);
  return loadPage(login, repo, number, fingerprint, { detail: true, files: true }, { force, persist: true });
}

/** Forget every cached page, such as when GitHub is signed out. Loads still running are dropped. */
export function clearPulls(): void {
  dropRunning();
  state = EMPTY;
  saveStored();
  notify();
}

/** The cached page now, for code outside React. */
export function pullPage(login: string, repo: string, number: number): PullPage | null {
  return state.login === login ? (state.pages[pullKey(repo, number)] ?? null) : null;
}

/**
 * The cached page of one pull request, as `login`. Re-renders when it
 * changes. While mounted, the page is kept even if it leaves the list,
 * so an open page never goes blank.
 */
export function usePullPage(login: string, repo: string, number: number): PullPage | null {
  useEffect(() => {
    const key = pullKey(repo, number);
    openPages.set(key, (openPages.get(key) ?? 0) + 1);
    return () => {
      const count = (openPages.get(key) ?? 1) - 1;
      if (count > 0) openPages.set(key, count);
      else openPages.delete(key);
    };
  }, [repo, number]);
  const read = () => pullPage(login, repo, number);
  return useSyncExternalStore(subscribe, read, read);
}

/** Test hook: drop the shared state and read localStorage again, as at start-up. */
export function resetPullPageStoreForTests(): void {
  dropRunning();
  openPages.clear();
  preloaded = false;
  failuresInRow = 0;
  filesBudget = FILES_BUDGET;
  hydrate();
  notify();
}

/** Test hook: set the diff budget, in characters, until the next reset. */
export function setFilesBudgetForTests(characters: number): void {
  filesBudget = characters;
}

hydrate();
