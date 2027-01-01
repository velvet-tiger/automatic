/**
 * What was read of each project's tasks, and when to read again.
 *
 * Everything is in memory only: the tracker holds the tasks, and Automatic
 * keeps no copy. A failed read keeps the last list and records why.
 *
 * Each project has one entry. Its `version` goes up when what the project
 * reads changes: another tracker, another key, a removed account. An answer
 * counts only while the entry and version it was asked for are current, so a
 * late one never replaces what the user looks at now.
 */

import { useCallback, useSyncExternalStore } from "react";
import { compareTasks, listTasks, readTask, readTracker, removeKey, replaceKey, toTaskError, writeTracker } from "./api";
import { withUniqueTasks } from "./logic";
import { factsOf, sameFacts } from "./sessionLogic";
import type {
  KeyAccount,
  RemovedKeyAccount,
  TaskDetail,
  TaskError,
  TaskFacts,
  TaskList,
  TaskSessions,
  TaskTracker,
} from "./types";

/** The wait after a rate limit that does not say when it ends. */
const DEFAULT_WAIT_MS = 60 * 1000;
/** How old a read must be before a session reads again by itself. */
const SESSION_READ_AGE_MS = 60 * 1000;

/** What is known of a project's tracker. */
export type TrackerState =
  | { status: "loading" }
  | { status: "none" }
  | { status: "chosen"; tracker: TaskTracker }
  | { status: "failed"; error: TaskError };

/**
 * Why nothing is read for now.
 *
 * - `rate`: the tracker refuses requests until `until`, in ms since the epoch.
 * - `keychain`: the system secret store failed. Reading again could show its
 *   dialog again, so only the user starts the next read.
 */
export type Hold = { kind: "rate"; until: number; error: TaskError } | { kind: "keychain"; error: TaskError };

/** The task whose detail is open. */
export interface OpenTask {
  id: string;
  /** The last detail that was read, or null. */
  detail: TaskDetail | null;
  loading: boolean;
  /** Why the last read failed. Null after one that worked. */
  error: TaskError | null;
}

/** The last comparison of the listed tasks with the project's sessions. */
export interface Comparison {
  /** The last result, or null. A failed comparison keeps it. */
  result: TaskSessions | null;
  /** What was compared for `result`. A task that changed since is not judged by it. */
  facts: readonly TaskFacts[];
  /** When `result` was made, or null. */
  at: string | null;
  loading: boolean;
  /** Why the last comparison failed. Null after one that worked. */
  error: TaskError | null;
}

export const NO_COMPARISON: Comparison = { result: null, facts: [], at: null, loading: false, error: null };

export interface ProjectTasks {
  tracker: TrackerState;
  /** Why the chosen tracker could not be read again. It stays in use, with its list, until a read says otherwise. */
  trackerError: TaskError | null;
  /** The last list that was read, or null. */
  list: TaskList | null;
  loading: boolean;
  /** Why the last read of the list failed. Null after one that worked. */
  error: TaskError | null;
  hold: Hold | null;
  open: OpenTask | null;
  /** The tasks read for the sessions linked to them, by task id. Separate from `open`, which belongs to the Tasks area. */
  linked: Readonly<Record<string, OpenTask>>;
  comparison: Comparison;
  /** Goes up when what the project reads changes, so a screen that shows it reads at once. */
  epoch: number;
}

const EMPTY: ProjectTasks = {
  tracker: { status: "loading" },
  trackerError: null,
  list: null,
  loading: false,
  error: null,
  hold: null,
  open: null,
  linked: {},
  comparison: NO_COMPARISON,
  epoch: 0,
};

interface Entry {
  state: ProjectTasks;
  version: number;
  /** The running read of the list, which every caller shares. */
  running: Promise<void> | null;
  /** Goes up with each read of a detail, so only the latest one counts. */
  detailRun: number;
  /** When each task of `linked` was last asked for, in ms since the epoch. */
  linkedAt: Map<string, number>;
  /** The running comparison, which every caller shares. */
  comparing: Promise<void> | null;
  /** Something changed while it ran, so it must run once more. */
  compareAgain: boolean;
}

/** Each project's entry, by its local_key. */
const entries = new Map<string, Entry>();
const subscribers = new Set<() => void>();

function notify(): void {
  for (const callback of subscribers) callback();
}

function subscribe(callback: () => void): () => void {
  subscribers.add(callback);
  return () => subscribers.delete(callback);
}

function entryOf(key: string): Entry {
  let entry = entries.get(key);
  if (entry === undefined) {
    entry = {
      state: EMPTY,
      version: 0,
      running: null,
      detailRun: 0,
      linkedAt: new Map(),
      comparing: null,
      compareAgain: false,
    };
    entries.set(key, entry);
  }
  return entry;
}

function change(entry: Entry, patch: Partial<ProjectTasks>): void {
  entry.state = { ...entry.state, ...patch };
  notify();
}

/** Whether an answer asked for by `entry` at `version` still counts. */
function isCurrent(key: string, entry: Entry, version: number): boolean {
  return entries.get(key) === entry && entry.version === version;
}

/** Ignore every read that is running, and end any hold. */
function startOver(entry: Entry, patch: Partial<ProjectTasks>): void {
  entry.version += 1;
  entry.detailRun += 1;
  entry.running = null;
  entry.comparing = null;
  entry.compareAgain = false;
  entry.linkedAt.clear();
  const { linked, comparison } = entry.state;
  change(entry, {
    loading: false,
    hold: null,
    epoch: entry.version,
    linked: Object.fromEntries(Object.entries(linked).map(([id, task]) => [id, { ...task, loading: false }])),
    comparison: { ...comparison, loading: false },
    ...patch,
  });
}

/** Take `tracker` as the project's. Clears everything that another one gave. */
function adoptTracker(entry: Entry, tracker: TaskTracker | null): void {
  startOver(entry, {
    tracker: tracker === null ? { status: "none" } : { status: "chosen", tracker },
    trackerError: null,
    list: null,
    error: null,
    open: null,
    linked: {},
    comparison: NO_COMPARISON,
  });
}

function isSameTracker(state: TrackerState, tracker: TaskTracker | null): boolean {
  if (state.status === "none") return tracker === null;
  return (
    state.status === "chosen" &&
    tracker !== null &&
    state.tracker.account === tracker.account &&
    state.tracker.project.id === tracker.project.id
  );
}

/** The hold that `error` asks for, or null. */
function holdFor(error: TaskError): Hold | null {
  if (error.kind === "secret_store") return { kind: "keychain", error };
  if (error.kind !== "rate_limited") return null;
  const until = Date.parse(error.retry_at ?? "");
  return { kind: "rate", until: Number.isNaN(until) ? Date.now() + DEFAULT_WAIT_MS : until, error };
}

/** The hold that stops a read now. A rate limit whose time has passed does not. */
function activeHold({ hold }: ProjectTasks): Hold | null {
  return hold?.kind === "rate" && hold.until <= Date.now() ? null : hold;
}

// ── Reading ──────────────────────────────────────────────────────────────────

/**
 * Read which tracker the project uses. Another one than before clears what it
 * gave. A failed read keeps a chosen tracker and its list, unless the saved
 * settings are damaged and need a new choice. Never rejects.
 */
export async function loadTracker(key: string): Promise<void> {
  const entry = entryOf(key);
  const version = entry.version;
  try {
    const tracker = await readTracker(key);
    if (!isCurrent(key, entry, version)) return;
    if (!isSameTracker(entry.state.tracker, tracker)) adoptTracker(entry, tracker);
    else if (entry.state.trackerError !== null) change(entry, { trackerError: null });
  } catch (raised: unknown) {
    if (!isCurrent(key, entry, version)) return;
    const error = toTaskError(raised);
    if (entry.state.tracker.status === "chosen" && error.kind !== "unreadable_settings") change(entry, { trackerError: error });
    else change(entry, { tracker: { status: "failed", error }, trackerError: null });
  }
}

/**
 * Read the list, then the open task. Callers that arrive while a read runs
 * share it, and nothing is sent while a hold is active. `asked` is for a read
 * the user started, by opening Tasks or pressing Refresh: only that ends a
 * keychain hold. After a failed read of the tracker, each call reads that
 * again too: it is a local file, so no hold applies to it. Never rejects.
 */
export function refreshTasks(key: string, { asked }: { asked: boolean }): Promise<void> {
  const entry = entryOf(key);
  if (entry.state.trackerError !== null) void loadTracker(key);
  if (entry.running !== null) return entry.running;
  const hold = activeHold(entry.state);
  if (hold !== null && !(asked && hold.kind === "keychain")) return Promise.resolve();
  const read = readList(key, entry, entry.version);
  // `readList` always waits for an answer first, so this never replaces a finished read.
  entry.running = read;
  return read;
}

async function readList(key: string, entry: Entry, version: number): Promise<void> {
  change(entry, { loading: true });
  try {
    const list = await listTasks(key);
    if (!isCurrent(key, entry, version)) return;
    entry.running = null;
    change(entry, { list: withUniqueTasks(list), loading: false, error: null, hold: null });
    endKeychainHolds(entry);
  } catch (raised: unknown) {
    if (!isCurrent(key, entry, version)) return;
    entry.running = null;
    const error = toTaskError(raised);
    if (error.kind === "not_set_up") adoptTracker(entry, null);
    else change(entry, { loading: false, error, hold: holdFor(error) });
    return;
  }
  const { open } = entry.state;
  if (open !== null && !open.loading) await readDetail(key, entry, open.id);
}

/** Open the detail of the task `id`, or close it with null. A task that is already open is not read again. */
export function openTask(key: string, id: string | null): void {
  const entry = entryOf(key);
  if ((entry.state.open?.id ?? null) === id) return;
  entry.detailRun += 1;
  if (id === null) {
    change(entry, { open: null });
    return;
  }
  const hold = activeHold(entry.state);
  change(entry, { open: { id, detail: null, loading: false, error: hold?.error ?? null } });
  if (hold === null) void readDetail(key, entry, id);
}

/**
 * Read the open task again, because the user asked. A keychain hold stays
 * until the read works: its dialog can give the window focus, which must not
 * start another read.
 */
export function retryOpenTask(key: string): void {
  const entry = entryOf(key);
  const { open } = entry.state;
  const hold = activeHold(entry.state);
  if (open === null || open.loading || hold?.kind === "rate") return;
  void readDetail(key, entry, open.id);
}

async function readDetail(key: string, entry: Entry, id: string): Promise<void> {
  const { version } = entry;
  entry.detailRun += 1;
  const run = entry.detailRun;
  const update = (patch: Partial<OpenTask>, more: Partial<ProjectTasks> = {}) => {
    const { open } = entry.state;
    if (!isCurrent(key, entry, version) || entry.detailRun !== run || open === null) return;
    change(entry, { open: { ...open, ...patch }, ...more });
  };
  update({ loading: true });
  try {
    const detail = await readTask(key, id);
    update({ detail, loading: false, error: null }, entry.state.hold?.kind === "keychain" ? { hold: null } : {});
    if (isCurrent(key, entry, version)) endKeychainHolds(entry);
  } catch (raised: unknown) {
    const error = toTaskError(raised);
    const hold = holdFor(error);
    update({ loading: false, error }, hold === null ? {} : { hold });
  }
}

// ── For a session's linked task ──────────────────────────────────────────────

/**
 * Take over a hold that another project with the same account met. Limits and
 * keychain failures belong to the account, and a user can go from session to
 * session of many projects.
 */
function shareAccountHold(entry: Entry): Hold | null {
  const own = activeHold(entry.state);
  if (own !== null || entry.state.tracker.status !== "chosen") return own;
  const holds = entriesUsing(entry.state.tracker.tracker.account).map(({ state }) => activeHold(state));
  const hold = holds.find((found) => found !== null) ?? null;
  if (hold !== null) change(entry, { hold });
  return hold;
}

/** The key of `entry`'s account was read, so no other project with that account needs to wait for the user. */
function endKeychainHolds(entry: Entry): void {
  const { tracker } = entry.state;
  if (tracker.status !== "chosen") return;
  for (const other of entriesUsing(tracker.tracker.account)) {
    if (other.state.hold?.kind === "keychain") change(other, { hold: null });
  }
}

/**
 * `asked` is for a read the user started. `wanted` is asked when a read that
 * waited for others gets its turn: false when its session has closed.
 */
export interface SessionRead {
  asked: boolean;
  wanted?: () => boolean;
}

/** The last automatic read for a session, by account id. Settles when that read ends. */
const sessionReads = new Map<string, Promise<void>>();

/**
 * Run an automatic read for a session once the earlier ones with the same
 * account are done. A read can show the keychain dialog. The next one must
 * see that the user refused it, and not show the dialog again.
 */
function afterOtherSessionReads(entry: Entry, read: () => Promise<void>): Promise<void> {
  const { tracker } = entry.state;
  if (tracker.status !== "chosen") return Promise.resolve();
  const { account } = tracker.tracker;
  const before = sessionReads.get(account);
  const run = before === undefined ? read() : before.then(read);
  const settled = run.finally(() => {
    if (sessionReads.get(account) === settled) sessionReads.delete(account);
  });
  sessionReads.set(account, settled);
  return settled;
}

/**
 * Read the task a session is linked to, apart from the Tasks area's open one.
 * Without `asked` it reads only when the last read is over a minute old and
 * no project with the account has a hold. `asked` is for a press of Try
 * again: only a rate limit stops that. The caller reads the tracker first and
 * checks that the link uses it. Never rejects.
 */
export function readLinkedTask(key: string, id: string, { asked, wanted = () => true }: SessionRead): Promise<void> {
  const entry = entryOf(key);
  if (asked) return readLinkedNow(key, entry, id, true);
  const { version } = entry;
  return afterOtherSessionReads(entry, async () => {
    if (isCurrent(key, entry, version) && wanted()) await readLinkedNow(key, entry, id, false);
  });
}

async function readLinkedNow(key: string, entry: Entry, id: string, asked: boolean): Promise<void> {
  const { version } = entry;
  const before = entry.state.linked[id] ?? { id, detail: null, loading: false, error: null };
  if (before.loading) return;
  const update = (patch: Partial<OpenTask>, more: Partial<ProjectTasks> = {}) => {
    if (!isCurrent(key, entry, version)) return;
    change(entry, { linked: { ...entry.state.linked, [id]: { ...(entry.state.linked[id] ?? before), ...patch } }, ...more });
  };
  const hold = shareAccountHold(entry);
  if (hold !== null && !(asked && hold.kind === "keychain")) {
    update({ error: hold.error });
    return;
  }
  const last = entry.linkedAt.get(id);
  if (!asked && last !== undefined && Date.now() - last < SESSION_READ_AGE_MS) return;
  entry.linkedAt.set(id, Date.now());
  update({ loading: true });
  try {
    const detail = await readTask(key, id);
    update({ detail, loading: false, error: null });
    if (isCurrent(key, entry, version)) endKeychainHolds(entry);
  } catch (raised: unknown) {
    const error = toTaskError(raised);
    const next = holdFor(error);
    update({ loading: false, error }, next === null ? {} : { hold: next });
  }
}

/** Read the list for a session that can be linked to one of its tasks. Keeps to the same rules as {@link readLinkedTask}. */
export function readTasksToLink(key: string, { asked, wanted = () => true }: SessionRead): Promise<void> {
  const entry = entryOf(key);
  const { version } = entry;
  const read = async () => {
    const hold = shareAccountHold(entry);
    if (hold !== null && !(asked && hold.kind === "keychain")) return;
    const { list } = entry.state;
    if (!asked && list !== null && Date.now() - Date.parse(list.fetched_at) < SESSION_READ_AGE_MS) return;
    await refreshTasks(key, { asked });
  };
  if (asked) return read();
  return afterOtherSessionReads(entry, async () => {
    if (isCurrent(key, entry, version) && wanted()) await read();
  });
}

// ── Comparing with sessions ──────────────────────────────────────────────────

/**
 * Compare the listed tasks with the project's sessions. One comparison runs
 * at a time. A call meanwhile makes it run once more, because it may have
 * read a session before that changed. Does nothing without a list. Never
 * rejects.
 */
export function compareSessions(key: string): Promise<void> {
  const entry = entryOf(key);
  if (entry.comparing !== null) {
    entry.compareAgain = true;
    return entry.comparing;
  }
  if (entry.state.tracker.status !== "chosen" || entry.state.list === null) return Promise.resolve();
  const run = compareUntilCurrent(key, entry, entry.version);
  // It always waits for an answer first, so this never replaces a finished one.
  entry.comparing = run;
  return run;
}

async function compareUntilCurrent(key: string, entry: Entry, version: number): Promise<void> {
  do {
    entry.compareAgain = false;
    await compareOnce(key, entry, version);
    if (!isCurrent(key, entry, version)) return;
  } while (entry.compareAgain);
  entry.comparing = null;
  change(entry, { comparison: { ...entry.state.comparison, loading: false } });
}

async function compareOnce(key: string, entry: Entry, version: number): Promise<void> {
  const { tracker, list } = entry.state;
  if (tracker.status !== "chosen" || list === null) return;
  const facts = list.tasks.map(factsOf);
  change(entry, { comparison: { ...entry.state.comparison, loading: true } });
  let patch: Partial<Comparison>;
  try {
    const result = await compareTasks(key, tracker.tracker.account, facts);
    patch = { result, facts, at: new Date().toISOString(), error: null };
  } catch (raised: unknown) {
    patch = { error: toTaskError(raised) };
  }
  if (!isCurrent(key, entry, version)) return;
  if (entry.state.list !== list && !sameFacts(facts, (entry.state.list?.tasks ?? []).map(factsOf))) {
    // The list on screen is another one now, so this answer is not about it.
    entry.compareAgain = true;
    return;
  }
  change(entry, { comparison: { ...entry.state.comparison, ...patch } });
}

// ── Changes ──────────────────────────────────────────────────────────────────

/**
 * Save where the project's tasks come from; null stops showing them. A new
 * choice clears the earlier list, its open task and any hold. Rejects with a
 * `TaskError` and changes nothing when it cannot be saved.
 */
export async function chooseTracker(key: string, tracker: TaskTracker | null): Promise<void> {
  await writeTracker(key, tracker);
  const entry = entryOf(key);
  if (!isSameTracker(entry.state.tracker, tracker)) adoptTracker(entry, tracker);
}

/** The entries of the projects that read with the account `id`. */
function entriesUsing(id: string): Entry[] {
  return [...entries.values()].filter(
    ({ state }) => state.tracker.status === "chosen" && state.tracker.tracker.account === id,
  );
}

/**
 * Give `account` another key. That ends any hold and drops the answers still
 * under way for the old key. A key of another user also clears what was read,
 * because "My tasks" depends on the user. Rejects with a `TaskError` and
 * changes nothing when the key is refused.
 */
export async function replaceAccountKey(account: KeyAccount, apiKey: string): Promise<KeyAccount> {
  const replaced = await replaceKey(account.id, apiKey);
  const cleared = replaced.user.id === account.user.id ? {} : { list: null, open: null, linked: {}, comparison: NO_COMPARISON };
  for (const entry of entriesUsing(account.id)) startOver(entry, { error: null, ...cleared });
  return replaced;
}

/** Delete an account and its key. Its projects keep their last list until they read again. Rejects with a `TaskError`. */
export async function removeAccount(id: string): Promise<RemovedKeyAccount> {
  const removed = await removeKey(id);
  for (const entry of entriesUsing(id)) startOver(entry, {});
  return removed;
}

/** Forget everything that was read. Answers still under way are ignored. */
export function clearTasks(): void {
  entries.clear();
  notify();
}

// ── For screens ──────────────────────────────────────────────────────────────

/** A project's state now, for code outside React. */
export function projectTasks(key: string): ProjectTasks {
  return entries.get(key)?.state ?? EMPTY;
}

/** A project's state, re-rendering on every change. */
export function useProjectTasks(key: string): ProjectTasks {
  const read = useCallback(() => projectTasks(key), [key]);
  return useSyncExternalStore(subscribe, read, read);
}
