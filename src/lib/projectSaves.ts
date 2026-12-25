/**
 * One queue per saved item, so saves reach the backend in the order they were
 * made. `save_project` runs off the main thread and waits on a lock with no
 * order, so an older save could otherwise land last and undo a newer one.
 */
import { invoke } from "@tauri-apps/api/core";

const tails = new Map<string, Promise<void>>();
/** How many hold or wait for each key's turn. */
const queued = new Map<string, number>();

/**
 * Wait for `key`'s turn. Call the returned function when finished, or every
 * later save for `key` waits for ever. Use it for a turn that spans more than
 * one call; otherwise use {@link inSaveOrder}. Calling it again does nothing.
 */
export async function takeSaveTurn(key: string): Promise<() => void> {
  const previous = tails.get(key) ?? Promise.resolve();
  let release: () => void = () => {};
  const tail = new Promise<void>((resolve) => {
    release = resolve;
  });
  tails.set(key, tail);
  queued.set(key, (queued.get(key) ?? 0) + 1);
  await previous;
  let held = true;
  return () => {
    if (!held) return;
    held = false;
    const left = (queued.get(key) ?? 1) - 1;
    if (left > 0) queued.set(key, left);
    else queued.delete(key);
    if (tails.get(key) === tail) tails.delete(key);
    release();
  };
}

/** Whether anyone waits for `key`'s turn. Ask while holding it. */
export function savesWaiting(key: string): boolean {
  return (queued.get(key) ?? 0) > 1;
}

/** Run `save` after every earlier save for `key` has settled. */
export async function inSaveOrder<T>(key: string, save: () => Promise<T>): Promise<T> {
  const release = await takeSaveTurn(key);
  try {
    return await save();
  } finally {
    release();
  }
}

/** Key for a project's turn. Project saves and their follow-up reads share it. */
export function projectSaveKey(name: string): string {
  return `project:${name}`;
}

/** `save_project`, in order with every other save of this project. */
export function saveProject<T = unknown>(name: string, data: string, creating = false): Promise<T> {
  return inSaveOrder(projectSaveKey(name), () =>
    invoke<T>("save_project", { name, data, ...(creating ? { creating: true } : {}) }),
  );
}
