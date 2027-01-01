/**
 * Queues: lists of work that agent sessions take turns in. The user creates
 * them, and Automatic decides whose turn it is. Mirrors the types and
 * commands in `src-tauri/src/commands/queues.rs`. See
 * automatic-meta/general/plans/queues/plan.md.
 */
import { invoke } from "@tauri-apps/api/core";

/** The window event sent when a queue, a request or the limit changes. It has no payload. */
export const QUEUES_CHANGED_EVENT = "queues-changed";

/** The longest queue name, in characters. */
export const QUEUE_NAME_MAX = 60;
/** The longest text about when to use a queue, in characters. */
export const QUEUE_USE_MAX = 500;
/** The most sessions that can have a turn in one queue together, and the highest limit for this computer. */
export const QUEUE_COUNT_MAX = 10;

/** The chosen projects, by key, and groups, by name, whose sessions can use a queue. Null: every project. */
export type QueueScope = { kind: "many"; projects: string[]; groups: string[] } | null;

/** What the user sets for a queue. */
export interface QueueSettings {
  name: string;
  /** When agents should use it, in the user's words. Agents read it. */
  useFor: string;
  scope: QueueScope;
  /** How many sessions can have a turn together, 1 to {@link QUEUE_COUNT_MAX}. */
  maxRunning: number;
  /** Counts towards this computer's limit. */
  heavy: boolean;
  /** No other heavy run goes beside it. Needs `heavy`, and fixes `maxRunning` to 1. */
  alone: boolean;
}

/** One session's request in a queue, running or waiting. */
export interface QueueRequest {
  sessionId: string;
  sessionTitle: string;
  project: string;
  projectName: string;
  /** What the run is, in the agent's words. */
  title: string;
  /** What the session will run, in the agent's words. Automatic never runs it. */
  commands: string;
  /** RFC 3339: when it asked, or when its turn started once it runs. */
  since: string;
  /** Why it waits. Null when it runs. */
  reason: string | null;
  /** Whether the session itself holds the request back, such as with an open question. */
  blocked: boolean;
}

/** One queue with its requests. */
export interface QueueView {
  id: string;
  settings: QueueSettings;
  paused: boolean;
  /** The projects it covers, in words. */
  scopeLabel: string;
  running: QueueRequest[];
  /** In order: the first goes next. */
  waiting: QueueRequest[];
}

/** Every queue, and the limit its heavy ones share. */
export interface QueuesOverview {
  /** How many heavy runs can go at once on this computer, 1 to {@link QUEUE_COUNT_MAX}. */
  heavyLimit: number;
  queues: QueueView[];
  /** Runs whose queue was deleted, in start order. They hold their slots until they end or the user frees them. */
  orphans: QueueRequest[];
}

// ── Commands ─────────────────────────────────────────────────────────────────

/** Read every queue and the limit for this computer. */
export function readQueues(): Promise<QueuesOverview> {
  return invoke<QueuesOverview>("queues_overview");
}

/** Create a queue. Resolves to its id. */
export function createQueue(settings: QueueSettings): Promise<string> {
  return invoke<string>("queue_create", { settings });
}

/** Save a queue's settings. Its requests keep their places. */
export function updateQueue(queueId: string, settings: QueueSettings): Promise<void> {
  return invoke<void>("queue_update", { queueId, settings });
}

/** Pause a queue, so no new turn starts in it, or resume it. Turns that run go on. */
export function setQueuePaused(queueId: string, paused: boolean): Promise<void> {
  return invoke<void>("queue_set_paused", { queueId, paused });
}

/** Delete a queue. Its waiting sessions are told that it is gone. Ask the user first when it is in use. */
export function deleteQueue(queueId: string): Promise<void> {
  return invoke<void>("queue_delete", { queueId });
}

/** Take a waiting session out of its queue. */
export function removeQueueRequest(sessionId: string): Promise<void> {
  return invoke<void>("queue_remove_request", { sessionId });
}

/** Free the slot of a session that has a turn. It does not stop the session's command. */
export function freeQueueSlot(sessionId: string): Promise<void> {
  return invoke<void>("queue_free_slot", { sessionId });
}

/** Set how many heavy runs can go at once on this computer. */
export function setHeavyLimit(limit: number): Promise<void> {
  return invoke<void>("queues_set_heavy_limit", { limit });
}

// ── Settings ─────────────────────────────────────────────────────────────────

/** The settings a new queue starts with. */
export const NEW_QUEUE: Readonly<QueueSettings> = {
  name: "",
  useFor: "",
  scope: null,
  maxRunning: 1,
  heavy: false,
  alone: false,
};

/** `settings` with Heavy work on or off. Runs alone needs it, so turning it off turns that off too. */
export function withHeavy(settings: QueueSettings, heavy: boolean): QueueSettings {
  return { ...settings, heavy, alone: heavy && settings.alone };
}

/** `settings` with Runs alone on or off. Turning it on fixes the count to 1. Without Heavy work it stays off. */
export function withAlone(settings: QueueSettings, alone: boolean): QueueSettings {
  if (!alone || !settings.heavy) return { ...settings, alone: false };
  return { ...settings, alone: true, maxRunning: 1 };
}

/** `settings` as they are saved: the name on one line, and no spaces around the texts. */
export function cleanSettings(settings: QueueSettings): QueueSettings {
  return { ...settings, name: settings.name.replace(/\s+/g, " ").trim(), useFor: settings.useFor.trim() };
}

/**
 * Why `settings` cannot be saved, or null when they can. `otherNames` are the
 * names of the other queues. The backend checks again.
 */
export function settingsProblem(settings: QueueSettings, otherNames: readonly string[]): string | null {
  const { name, useFor, scope } = cleanSettings(settings);
  if (name === "") return "Give the queue a name.";
  const lower = name.toLowerCase();
  if (otherNames.some((other) => other.toLowerCase() === lower)) return `There is already a queue named ${name}.`;
  if (useFor === "") return "Say when agents should use the queue.";
  if (scope !== null && scope.projects.length === 0 && scope.groups.length === 0) {
    return "Choose at least one project or group, or pick All projects.";
  }
  return null;
}

// ── Words ────────────────────────────────────────────────────────────────────

const PLACE_WORDS = ["First", "Second", "Third", "Fourth", "Fifth", "Sixth", "Seventh", "Eighth", "Ninth", "Tenth"] as const;

/**
 * A waiting session's place in the queue `name`, such as "First in Tests and
 * builds". `place` starts at 1. Null, when the place is not known, gives
 * "Waiting in Tests and builds".
 */
export function queuePlaceLabel(name: string, place: number | null): string {
  if (place === null) return `Waiting in ${name}`;
  return `${PLACE_WORDS[place - 1] ?? `Number ${place}`} in ${name}`;
}

/** The facts under a queue's name: its projects, then Heavy work and Runs alone when they are on. */
export function queueFacts(queue: QueueView): string {
  const { heavy, alone } = queue.settings;
  return [queue.scopeLabel, heavy ? "Heavy work" : null, alone ? "Runs alone" : null].filter((fact) => fact !== null).join(" · ");
}

/** Whether a session runs or waits in the queue. Deleting such a queue asks first. */
export function isQueueInUse(queue: QueueView): boolean {
  return queue.running.length + queue.waiting.length > 0;
}

/** The question before a queue in use is deleted: what happens to the sessions in it. */
export function deleteQueueText(queue: QueueView): string {
  const running = queue.running.length;
  const waiting = queue.waiting.length;
  const lines: string[] = [];
  if (running > 0) {
    lines.push(
      running === 1
        ? "1 session has a turn now. Deleting the queue does not stop its run, which keeps its slot until it ends."
        : `${running} sessions have a turn now. Deleting the queue does not stop their runs, which keep their slots until they end.`,
    );
  }
  if (waiting > 0) {
    lines.push(
      waiting === 1
        ? "1 session waits. Automatic tells it that the queue is gone."
        : `${waiting} sessions wait. Automatic tells them that the queue is gone.`,
    );
  }
  return lines.join(" ");
}
