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

/**
 * `save_project`, for a caller that holds the project's turn. A save replaces
 * the whole project, folder included, so it is refused when `data` belongs to
 * another project than `name`. Data without a `local_key` has never been
 * stored, and a new project gets a fresh one.
 */
export async function saveProjectInTurn<T = unknown>(name: string, data: string, creating = false): Promise<T> {
  const { local_key: owner } = JSON.parse(data) as { local_key?: string };
  if (!creating && owner && owner !== name) {
    throw new Error("The project was not saved, because the data belongs to another project. Open the project again.");
  }
  return invoke<T>("save_project", { name, data, ...(creating ? { creating: true } : {}) });
}

/** The skills taken out of stored projects since the app started, oldest first. */
const skillRemovals: { projectKey: string; skillName: string }[] = [];

/** Marks this moment for {@link withoutSkillsRemovedSince}. Take it with the snapshot to save. */
export function skillRemovalMark(): number {
  return skillRemovals.length;
}

/**
 * `project` without the skills removed from it since `mark`. A save that
 * waited for its turn during a removal holds the older list, and would put the
 * name back. A skill added again after the removal has a later mark and stays.
 */
export function withoutSkillsRemovedSince<T extends { skills?: string[] }>(projectKey: string, project: T, mark: number): T {
  const removed = skillRemovals.slice(mark).filter((removal) => removal.projectKey === projectKey);
  if (!project.skills?.some((skill) => removed.some((removal) => removal.skillName === skill))) return project;
  return { ...project, skills: project.skills.filter((skill) => !removed.some((removal) => removal.skillName === skill)) };
}

/**
 * Run `remove`, a command that takes `skillName` out of the stored project, in
 * the project's save order. Saves made meanwhile land after it, without the name.
 */
export function removeSkillInSaveOrder<T>(projectKey: string, skillName: string, remove: () => Promise<T>): Promise<T> {
  return inSaveOrder(projectSaveKey(projectKey), async () => {
    const reply = await remove();
    skillRemovals.push({ projectKey, skillName });
    return reply;
  });
}

/** {@link saveProjectInTurn}, in order with every other save of this project. */
export function saveProject<T = unknown>(name: string, data: string, creating = false): Promise<T> {
  const mark = skillRemovalMark();
  return inSaveOrder(projectSaveKey(name), () => {
    const held = JSON.parse(data) as { skills?: string[] };
    const kept = withoutSkillsRemovedSince(name, held, mark);
    return saveProjectInTurn<T>(name, kept === held ? data : JSON.stringify(kept, null, 2), creating);
  });
}
