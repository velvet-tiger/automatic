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
import { listTasks, readTask, readTracker, removeKey, replaceKey, toTaskError, writeTracker } from "./api";
import type { KeyAccount, RemovedKeyAccount, TaskDetail, TaskError, TaskList, TaskTracker } from "./types";

/** The wait after a rate limit that does not say when it ends. */
const DEFAULT_WAIT_MS = 60 * 1000;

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
  epoch: 0,
};

interface Entry {
  state: ProjectTasks;
  version: number;
  /** The running read of the list, which every caller shares. */
  running: Promise<void> | null;
  /** Goes up with each read of a detail, so only the latest one counts. */
  detailRun: number;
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
    entry = { state: EMPTY, version: 0, running: null, detailRun: 0 };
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
  change(entry, { loading: false, hold: null, epoch: entry.version, ...patch });
}

/** Take `tracker` as the project's. Clears everything that another one gave. */
function adoptTracker(entry: Entry, tracker: TaskTracker | null): void {
  startOver(entry, {
    tracker: tracker === null ? { status: "none" } : { status: "chosen", tracker },
    trackerError: null,
    list: null,
    error: null,
    open: null,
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
    change(entry, { list, loading: false, error: null, hold: null });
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
  } catch (raised: unknown) {
    const error = toTaskError(raised);
    const hold = holdFor(error);
    update({ loading: false, error }, hold === null ? {} : { hold });
  }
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
  const cleared = replaced.user.id === account.user.id ? {} : { list: null, open: null };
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
