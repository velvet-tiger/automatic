import { useSyncExternalStore } from "react";

const STORAGE_KEY = "automatic.ui2";
const ON = "on";
const CHANGE_EVENT = "automatic:ui2";

/** Whether the UI 2.0 preview is stored as on. A missing or unknown stored value means off. */
export function isUi2On(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === ON;
  } catch {
    // localStorage can throw in restricted contexts. The preview is off by default.
    return false;
  }
}

/** Sets or removes `data-ui="2"` on the root element, which the `ui2:` classes read. */
function applyUi2(on: boolean): void {
  if (on) document.documentElement.dataset.ui = "2";
  else delete document.documentElement.dataset.ui;
}

/** Whether UI 2.0 is applied now. It can differ from the stored choice when localStorage refuses the write. */
function isUi2Applied(): boolean {
  return document.documentElement.dataset.ui === "2";
}

/** Applies the stored choice. Call once at startup, before the first render. */
export function applyStoredUi2(): void {
  applyUi2(isUi2On());
}

/** Stores, applies and announces whether UI 2.0 is on. */
export function setUi2(on: boolean): void {
  try {
    if (on) localStorage.setItem(STORAGE_KEY, ON);
    else localStorage.removeItem(STORAGE_KEY);
  } catch {
    // The look still applies for this session. It is not kept after a restart.
  }
  applyUi2(on);
  window.dispatchEvent(new Event(CHANGE_EVENT));
}

/** Calls `onChange` when UI 2.0 is turned on or off, here or in another window. */
function subscribeUi2(onChange: () => void): () => void {
  const onStorage = (e: StorageEvent) => {
    // A null key means the whole store was cleared.
    if (e.key !== STORAGE_KEY && e.key !== null) return;
    applyStoredUi2();
    onChange();
  };
  window.addEventListener(CHANGE_EVENT, onChange);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(CHANGE_EVENT, onChange);
    window.removeEventListener("storage", onStorage);
  };
}

/**
 * Whether UI 2.0 is on. Re-renders when it changes, here or in another
 * window. Use it only where structure, order or text differs. Restyle with
 * the `ui2:` classes instead.
 */
export function useUi2(): boolean {
  return useSyncExternalStore(subscribeUi2, isUi2Applied);
}
