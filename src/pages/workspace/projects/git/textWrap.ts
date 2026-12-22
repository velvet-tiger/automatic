/**
 * The Git area's "Wrap text" choice: whether long commit text and diff lines
 * wrap or scroll sideways. One choice per machine, shared by every project,
 * and a change shows everywhere at once.
 */
import { useSyncExternalStore } from "react";

/** localStorage key for the choice, per machine. */
export const TEXT_WRAP_STORAGE_KEY = "automatic.git.textWrap";

/** The stored choice. Anything but "true" reads as off. */
export function parseTextWrap(raw: string | null): boolean {
  return raw === "true";
}

const listeners = new Set<() => void>();
let current: boolean | null = null;

function readStored(): boolean {
  try {
    return parseTextWrap(localStorage.getItem(TEXT_WRAP_STORAGE_KEY));
  } catch (err) {
    console.error("Could not read the text wrap choice:", err);
    return false;
  }
}

function getTextWrap(): boolean {
  current ??= readStored();
  return current;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Stores the choice and updates every open Git view. A storage failure only
 * loses the choice for the next launch.
 */
export function setTextWrap(wrap: boolean): void {
  current = wrap;
  try {
    localStorage.setItem(TEXT_WRAP_STORAGE_KEY, String(wrap));
  } catch (err) {
    console.error("Could not save the text wrap choice:", err);
  }
  listeners.forEach((listener) => listener());
}

/** Whether text wraps in the Git area. */
export function useTextWrap(): boolean {
  return useSyncExternalStore(subscribe, getTextWrap);
}

/** Forgets the cached choice, so tests start from storage. */
export function resetTextWrapForTests(): void {
  current = null;
}
