import { useEffect, useRef } from "react";

/** True on macOS, where shortcuts use ⌘ rather than Ctrl. */
export const IS_MAC = navigator.userAgent.includes("Mac");

/** The shortcut as the user sees it, for tooltips: ⌘N on macOS, Ctrl+N elsewhere. */
export const NEW_SESSION_SHORTCUT_LABEL = IS_MAC ? "⌘N" : "Ctrl+N";

/**
 * True for the new-session shortcut: ⌘N on macOS, Ctrl+N elsewhere, with
 * no other modifier held. Key repeats are ignored, so holding the keys
 * does not reset the form over and over.
 */
export function isNewSessionShortcut(e: KeyboardEvent, isMac: boolean = IS_MAC): boolean {
  if (e.repeat || e.altKey || e.shiftKey) return false;
  if (e.key.toLowerCase() !== "n") return false;
  return isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

/**
 * Starts a new agent session from the keyboard while `enabled` is true.
 * `onNew` should do what the sidebar's "New session" button does. It
 * listens on the window, so the shortcut also works while the chat
 * composer has focus.
 */
export function useNewSessionShortcut(enabled: boolean, onNew: () => void): void {
  // The listener reads the latest callback without re-subscribing.
  const onNewRef = useRef(onNew);
  onNewRef.current = onNew;

  useEffect(() => {
    if (!enabled) return;
    const handler = (e: KeyboardEvent) => {
      if (!isNewSessionShortcut(e)) return;
      e.preventDefault();
      onNewRef.current();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [enabled]);
}
