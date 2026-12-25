/**
 * Changes to a project's integrations, and the lock they put on the project.
 *
 * Attaching, detaching and changing the account rewrite the stored project,
 * so the copy an editor holds is out of date as soon as one runs. The project
 * therefore takes no edits from the start of the command until its editor has
 * read it again. The lock belongs to the project's key: it does not depend on
 * which screen started the change, or on which project is open.
 */
import { useLayoutEffect, useSyncExternalStore } from "react";
import { projectSaveKey, takeSaveTurn } from "./projectSaves";

/**
 * `waiting` for the project's own saves, then `running` the command, then
 * `reading` until an editor has read the project again.
 */
type Phase = "idle" | "waiting" | "running" | "reading";

/** What the screens show of a project's last change. */
export interface IntegrationChange {
  phase: Phase;
  /** The integration's name. */
  name: string;
  /** When the command, or the read after it, started, in milliseconds. */
  startedAt: number;
  /** Why the last change failed, or null. */
  error: string | null;
  /** Why the project could not be read again, or null. It stays locked meanwhile. */
  readError: string | null;
  /** Counts the reads asked for. An editor reads the project when it moves. */
  reads: number;
}

const IDLE: IntegrationChange = { phase: "idle", name: "", startedAt: 0, error: null, readError: null, reads: 0 };
/** How long a change waits for edits to be saved before it gives up. */
const SAVE_WAIT_MS = 10_000;
const SAVE_POLL_MS = 50;

const changes = new Map<string, IntegrationChange>();
const subscribers = new Set<() => void>();
/** Projects whose open editor holds edits that are not saved. */
const unsaved = new Set<string>();

const changeOf = (projectKey: string): IntegrationChange => changes.get(projectKey) ?? IDLE;

function update(projectKey: string, next: Partial<IntegrationChange>): void {
  changes.set(projectKey, { ...changeOf(projectKey), ...next });
  subscribers.forEach((notify) => notify());
}

function subscribe(notify: () => void): () => void {
  subscribers.add(notify);
  return () => subscribers.delete(notify);
}

/** The project's last change. It survives a change of tab and of project. */
export function useIntegrationChange(projectKey: string): IntegrationChange {
  return useSyncExternalStore(subscribe, () => changeOf(projectKey));
}

/** Whether a change waits or runs, so that no other can start. */
export function isBusy({ phase }: IntegrationChange): boolean {
  return phase === "waiting" || phase === "running";
}

/** Whether the project takes no edits. */
export function isLocked({ phase }: IntegrationChange): boolean {
  return phase === "running" || phase === "reading";
}

/** Whether a command rewrites the project now, so that a read of it may be out of date. */
export function integrationsChanging(projectKey: string): boolean {
  return changeOf(projectKey).phase === "running";
}

export function dismissIntegrationChangeError(projectKey: string): void {
  update(projectKey, { error: null });
}

/** Asks the open editor to read the project again, after a read that failed or is slow. */
export function retryIntegrationRead(projectKey: string): void {
  update(projectKey, { readError: null, reads: changeOf(projectKey).reads + 1 });
}

/** Forgets every change. For tests, which share this module. */
export function resetIntegrationChanges(): void {
  changes.clear();
  unsaved.clear();
  subscribers.forEach((notify) => notify());
}

/** Reports whether the open project holds edits that are not saved. A change waits for them. */
export function useReportUnsaved(projectKey: string | null, hasEdits: boolean): void {
  useLayoutEffect(() => {
    if (projectKey === null || !hasEdits) return;
    unsaved.add(projectKey);
    return () => void unsaved.delete(projectKey);
  }, [projectKey, hasEdits]);
}

/**
 * Records that an editor starts to read the project. Returns null when no
 * change waits for that read. Otherwise call the result once the project is shown,
 * which unlocks it, or with the reason the read failed, which does not.
 */
export function integrationRead(projectKey: string): ((failure?: string) => void) | null {
  const { phase, reads } = changeOf(projectKey);
  if (phase !== "reading") return null;
  update(projectKey, { startedAt: Date.now() });
  return (failure) => {
    const now = changeOf(projectKey);
    // Another change, or another read, has taken over.
    if (now.phase !== "reading" || now.reads !== reads) return;
    update(projectKey, failure === undefined ? { phase: "idle", readError: null } : { readError: failure });
  };
}

/** Takes the project's save turn once nothing is left to save, or returns null when edits stay unsaved. */
async function turnWithNothingUnsaved(projectKey: string): Promise<(() => void) | null> {
  const deadline = Date.now() + SAVE_WAIT_MS;
  for (;;) {
    const release = await takeSaveTurn(projectSaveKey(projectKey));
    if (!unsaved.has(projectKey)) return release;
    release();
    if (Date.now() >= deadline) return null;
    // An autosave that is queued takes its turn a moment after the one before it.
    await new Promise((resolve) => setTimeout(resolve, SAVE_POLL_MS));
  }
}

/**
 * Runs `action`, a command that changes the project's integrations, once the
 * project has nothing left to save. Does nothing while another one waits or
 * runs for the same project. It never rejects: a failure is in
 * {@link useIntegrationChange}, after `failure`.
 *
 * @param name The integration's name, for the message on the locked project.
 * @returns Whether the command ran and succeeded.
 */
export async function changeProjectIntegrations(
  projectKey: string,
  name: string,
  failure: string,
  action: () => Promise<unknown>,
): Promise<boolean> {
  const before = changeOf(projectKey);
  if (isBusy(before)) return false;
  update(projectKey, { phase: "waiting", name, error: null });
  const release = await turnWithNothingUnsaved(projectKey);
  if (release === null) {
    update(projectKey, {
      // A read that was still due is asked for again.
      phase: before.phase,
      reads: before.phase === "reading" ? before.reads + 1 : before.reads,
      error: `${failure}: the project has changes that are not saved. Save them, then try again.`,
    });
    return false;
  }
  update(projectKey, { phase: "running", startedAt: Date.now(), readError: null });
  let error: string | null = null;
  try {
    await action();
  } catch (err: unknown) {
    error = `${failure}: ${err}`;
  } finally {
    release();
  }
  // A save that queued up meanwhile lands before the project is read again.
  const releaseRead = await takeSaveTurn(projectSaveKey(projectKey));
  // After a failure too, because a command can fail part of the way.
  update(projectKey, { phase: "reading", error, reads: changeOf(projectKey).reads + 1 });
  releaseRead();
  return error === null;
}
