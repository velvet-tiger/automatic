/**
 * Changes to a project's integrations, and the saves that must wait for them.
 *
 * Attaching, detaching and changing the account rewrite the stored project.
 * A save made meanwhile holds the project from before, and could put back what
 * the change removed. So a change takes the project's save turn until it has
 * been read back, and a save made during it goes on top of what was read.
 */
import { useEffect, useRef, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Project } from "../pages/workspace/projects/types";
import { withCheckoutDecisions } from "./projectIdentity";
import { projectSaveKey, takeSaveTurn } from "./projectSaves";

/** What the Integrations tab shows of a project's last change. */
export interface IntegrationChangeState {
  busy: boolean;
  error: string | null;
}

const IDLE: IntegrationChangeState = { busy: false, error: null };
const states = new Map<string, IntegrationChangeState>();
const subscribers = new Set<() => void>();
/** The running change of each project. It resolves to the project as read back, or null when that failed. */
const running = new Map<string, Promise<Partial<Project> | null>>();
/** How many changes to each project have ended. */
const ended = new Map<string, number>();
const readers = new Set<(projectKey: string, fresh: Partial<Project>) => void>();

function setState(projectKey: string, state: IntegrationChangeState): void {
  states.set(projectKey, state);
  subscribers.forEach((notify) => notify());
}

function subscribe(notify: () => void): () => void {
  subscribers.add(notify);
  return () => subscribers.delete(notify);
}

/** Whether a change to the project runs, and why the last one failed. Both survive a change of tab. */
export function useIntegrationChange(projectKey: string): IntegrationChangeState {
  return useSyncExternalStore(subscribe, () => states.get(projectKey) ?? IDLE);
}

export function dismissIntegrationChangeError(projectKey: string): void {
  setState(projectKey, { ...(states.get(projectKey) ?? IDLE), error: null });
}

/** Forgets every change. For tests, which share this module. */
export function resetIntegrationChanges(): void {
  running.clear();
  states.clear();
  subscribers.forEach((notify) => notify());
}

/** A count that moves when a change to the project ends. A read of the project that spans a move can be out of date. */
export function integrationChangesEnded(projectKey: string): number {
  return ended.get(projectKey) ?? 0;
}

/** Calls `onRead` with the project as each change left it, whichever project is open by then. */
export function useIntegrationChangeRead(onRead: (projectKey: string, fresh: Partial<Project>) => void): void {
  const latest = useRef(onRead);
  latest.current = onRead;
  useEffect(() => {
    const reader = (projectKey: string, fresh: Partial<Project>) => latest.current(projectKey, fresh);
    readers.add(reader);
    return () => void readers.delete(reader);
  }, []);
}

/**
 * Runs `action`, a command that changes the project's integrations. It never
 * rejects: a failure is in {@link useIntegrationChange}, after `failure`.
 *
 * @param refresh Reads the list of integrations again. It must not reject.
 */
export async function changeProjectIntegrations(
  projectKey: string,
  failure: string,
  action: () => Promise<unknown>,
  refresh: () => Promise<void>,
): Promise<void> {
  if (running.has(projectKey)) return;
  setState(projectKey, { busy: true, error: null });
  let error: string | null = null;
  const change = (async () => {
    const release = await takeSaveTurn(projectSaveKey(projectKey));
    try {
      await action().catch((err: unknown) => {
        error = `${failure}: ${err}`;
      });
      // Read after a failure too, because a command can fail part of the way.
      const [raw] = await Promise.all([
        invoke<string>("read_project", { name: projectKey, includePending: true }),
        refresh(),
      ]);
      return JSON.parse(raw) as Partial<Project>;
    } catch (err: unknown) {
      error = [error, `The project could not be read again: ${err}`].filter(Boolean).join(". ");
      return null;
    } finally {
      release();
    }
  })();
  running.set(projectKey, change);
  const fresh = await change;
  running.delete(projectKey);
  ended.set(projectKey, integrationChangesEnded(projectKey) + 1);
  if (fresh) readers.forEach((read) => read(projectKey, fresh));
  setState(projectKey, { busy: false, error });
}

/**
 * How to bring a snapshot made now up to date once its save turn has come, or
 * null when no change to the project's integrations runs. Call it when the
 * snapshot is made, and the result while holding the turn.
 *
 * @param base The stored `contexts` at the last read.
 */
export function integrationCatchUp(projectKey: string, base: string[]): ((snapshot: Project) => Promise<Project>) | null {
  const change = running.get(projectKey);
  if (!change) return null;
  return async (snapshot) => {
    const fresh = await change;
    return fresh ? withCheckoutDecisions(snapshot, fresh, base) : snapshot;
  };
}
