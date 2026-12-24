import { uiText } from "./i18n";
/**
 * Dictation in the agent session message box. Mirrors
 * `src-tauri/src/speech.rs` and the commands in
 * `src-tauri/src/commands/speech.rs`. Only macOS builds can dictate. Other
 * platforms report it as unavailable, and the microphone button stays hidden.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

/** The event every dictation update arrives on. */
export const DICTATION_EVENT = "speech-dictation";

/** One dictation update. `id` is the one passed to `startDictation`. */
export type DictationEvent =
  /** Everything heard so far. Each update replaces the one before it. */
  | { kind: "text"; id: number; text: string; isFinal: boolean }
  /** The dictation failed. The message is plain words for the user. */
  | { kind: "error"; id: number; message: string }
  /** The microphone is off and no more updates follow. */
  | { kind: "ended"; id: number };

/** Whether this build can dictate. */
export function dictationAvailable(): Promise<boolean> {
  return invoke<boolean>("speech_available");
}

/**
 * Starts dictation `id`, stopping any other. Resolves once the microphone
 * is on, after any permission prompt. Rejects with a message for the user.
 */
export function startDictation(id: number): Promise<void> {
  return invoke<void>("speech_start", { id });
}

/** Stops dictation `id`. Does nothing when it has already stopped. */
export function stopDictation(id: number): Promise<void> {
  return invoke<void>("speech_stop", { id });
}

/**
 * The message box text with dictated words after what was typed before
 * dictation started. Adds a space between them when the typed text does not
 * end with one.
 */
export function mergeDictation(typed: string, spoken: string): string {
  const words = spoken.trim();
  if (words === "") return typed;
  if (typed === "" || /\s$/.test(typed)) return typed + words;
  return `${typed} ${words}`;
}

// One answer per app run: the platform does not change.
let availability: Promise<boolean> | null = null;

/** Forgets the cached availability answer, so a test can give another. */
export function resetDictationAvailabilityForTests(): void {
  availability = null;
}
function cachedAvailability(): Promise<boolean> {
  availability ??= dictationAvailable().catch((e: unknown) => {
    console.warn("[dictation] could not check whether dictation is available", e);
    return false;
  });
  return availability;
}

// Ids are unique across every message box in the window, so one box never
// acts on another's updates.
let lastId = 0;

export interface Dictation {
  /** Whether this build can dictate. False until the check answers. */
  available: boolean;
  /** Whether the microphone is on, or turning on. */
  listening: boolean;
  /** Starts dictation, or stops it when it is on. */
  toggle: () => void;
  /** Stops dictation. Safe to call when it is off. */
  stop: () => void;
  /** Why the last dictation failed, for the user. */
  notice: string | null;
  dismissNotice: () => void;
}

/**
 * Dictation into a message box whose text is `value`. Dictated words go
 * after the text typed before dictation started, and replace each other as
 * the recognizer refines them. Dictation stops when `enabled` turns false,
 * when the box unmounts, and when the text changes other than by dictation,
 * such as the user typing or a send clearing the box.
 */
export function useDictation({
  value,
  onChange,
  enabled,
}: {
  value: string;
  onChange: (value: string) => void;
  enabled: boolean;
}): Dictation {
  const [available, setAvailable] = useState(false);
  const [listening, setListening] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // The dictation this box shows, if any.
  const active = useRef<number | null>(null);
  // The text typed before the dictation started.
  const typed = useRef("");
  // The texts this dictation wrote that no render has passed yet, oldest
  // first, after the last one a render showed. Updates can arrive faster
  // than React renders, so a render may show any of them. Once a render
  // shows one, older ones are dropped, so an edit back to an earlier result
  // counts as the user's.
  const written = useRef<string[]>([]);
  const change = useRef(onChange);
  change.current = onChange;

  useEffect(() => {
    let current = true;
    void cachedAvailability().then((yes) => {
      if (current) setAvailable(yes);
    });
    return () => {
      current = false;
    };
  }, []);

  const stop = useCallback(() => {
    const id = active.current;
    if (id === null) return;
    // Forget it first, so late updates are dropped.
    active.current = null;
    setListening(false);
    stopDictation(id).catch((e: unknown) => console.warn("[dictation] could not stop dictation", e));
  }, []);

  const start = useCallback(() => {
    const id = ++lastId;
    active.current = id;
    typed.current = value;
    written.current = [value];
    setNotice(null);
    setListening(true);
    startDictation(id).then(
      () => {
        // A stop that reached the backend before this start did found
        // nothing to stop, so the microphone is on with no one tracking it.
        if (active.current !== id) {
          stopDictation(id).catch((e: unknown) => console.warn("[dictation] could not stop dictation", e));
        }
      },
      (e: unknown) => {
        if (active.current !== id) return;
        active.current = null;
        setListening(false);
        setNotice(typeof e === "string" ? e : uiText("Dictation could not start."));
      },
    );
  }, [value]);

  const toggle = useCallback(() => {
    if (active.current !== null) stop();
    else start();
  }, [start, stop]);

  useEffect(() => {
    if (!available) return;
    const unlisten = listen<DictationEvent>(DICTATION_EVENT, ({ payload }) => {
      if (payload.id !== active.current) return;
      switch (payload.kind) {
        case "text": {
          const next = mergeDictation(typed.current, payload.text);
          written.current.push(next);
          change.current(next);
          break;
        }
        case "error":
          setNotice(payload.message);
          break;
        case "ended":
          active.current = null;
          setListening(false);
          break;
      }
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [available]);

  // Text changed by anything but dictation stops it, so dictation never
  // overwrites the user's edits or refills a box a send just cleared.
  useEffect(() => {
    if (active.current === null) return;
    const shown = written.current.indexOf(value);
    if (shown === -1) stop();
    else written.current = written.current.slice(shown);
  }, [value, stop]);

  useEffect(() => {
    if (!enabled) stop();
  }, [enabled, stop]);

  // Turn the microphone off when the box goes away.
  useEffect(() => stop, [stop]);

  return { available, listening, toggle, stop, notice, dismissNotice: () => setNotice(null) };
}
