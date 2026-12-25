/**
 * Changes to a project's integrations, wherever they are started.
 *
 * Attaching, detaching and changing the account rewrite the stored project.
 * Saves do not wait for them: the engine takes a project's integrations from
 * storage on every save, so a save of an older copy does no harm.
 */
import { useEffect, useRef, useSyncExternalStore } from "react";

/** What the screens show of a project's last change. */
export interface IntegrationChangeState {
  busy: boolean;
  error: string | null;
}

const IDLE: IntegrationChangeState = { busy: false, error: null };
const states = new Map<string, IntegrationChangeState>();
const subscribers = new Set<() => void>();
const listeners = new Set<(projectKey: string) => void>();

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
  states.clear();
  subscribers.forEach((notify) => notify());
}

/** Calls `onEnd` with the project's key after each change, failed ones included. */
export function useIntegrationChangeEnd(onEnd: (projectKey: string) => void): void {
  const latest = useRef(onEnd);
  latest.current = onEnd;
  useEffect(() => {
    const listener = (projectKey: string) => latest.current(projectKey);
    listeners.add(listener);
    return () => void listeners.delete(listener);
  }, []);
}

/**
 * Runs `action`, a command that changes the project's integrations, unless
 * another one runs for the same project. It never rejects: a failure is in
 * {@link useIntegrationChange}, after `failure`.
 *
 * @returns Whether the command ran and succeeded.
 */
export async function changeProjectIntegrations(
  projectKey: string,
  failure: string,
  action: () => Promise<unknown>,
): Promise<boolean> {
  if (states.get(projectKey)?.busy) return false;
  setState(projectKey, { busy: true, error: null });
  let error: string | null = null;
  try {
    await action();
  } catch (err: unknown) {
    error = `${failure}: ${err}`;
  }
  setState(projectKey, { busy: false, error });
  // After a failure too, because a command can fail part of the way.
  listeners.forEach((listener) => listener(projectKey));
  return error === null;
}
