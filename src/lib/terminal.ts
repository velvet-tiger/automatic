import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// ── Backend calls ─────────────────────────────────────────────────────────────
// Wrappers over the `terminal_*` commands in `commands/terminal.rs`.

/** How a shell ended. Mirrors `TerminalExit` in `terminal/registry.rs`. */
export interface TerminalExit {
  /** The exit code. Null when the status could not be read. */
  exitCode: number | null;
  /** The signal that ended the shell, by name. Null when none did. */
  signal: string | null;
}

/** An open terminal. Mirrors `TerminalInfo` in `terminal/registry.rs`. */
export interface TerminalInfo {
  id: string;
  cwd: string;
  pid: number | null;
}

/** Output from a terminal's shell. */
export interface TerminalOutputPayload {
  id: string;
  data: string;
}

/** A terminal's shell ended. */
export interface TerminalExitPayload extends TerminalExit {
  id: string;
}

/**
 * Start the user's shell in `cwd`, or the home folder when null, and
 * return the terminal's id. Fails when `cwd` is not an existing folder.
 */
export function openTerminal(cwd: string | null, cols: number, rows: number): Promise<string> {
  return invoke<string>("terminal_open", { cwd, cols, rows });
}

/** Send `data` to the terminal `id` as typed input. */
export function writeTerminal(id: string, data: string): Promise<void> {
  return invoke<void>("terminal_write", { id, data });
}

/** Tell the terminal `id` it is now `cols` by `rows`. */
export function resizeTerminal(id: string, cols: number, rows: number): Promise<void> {
  return invoke<void>("terminal_resize", { id, cols, rows });
}

/** End the terminal `id`'s shell. */
export function closeTerminal(id: string): Promise<void> {
  return invoke<void>("terminal_close", { id });
}

/** The terminals the backend has open. */
export function listTerminals(): Promise<TerminalInfo[]> {
  return invoke<TerminalInfo[]>("terminal_list");
}

/** Call `handler` with every terminal's output. */
export function onTerminalOutput(handler: (payload: TerminalOutputPayload) => void): Promise<UnlistenFn> {
  return listen<TerminalOutputPayload>("terminal-output", (event) => handler(event.payload));
}

/** Call `handler` when any terminal's shell ends. */
export function onTerminalExit(handler: (payload: TerminalExitPayload) => void): Promise<UnlistenFn> {
  return listen<TerminalExitPayload>("terminal-exit", (event) => handler(event.payload));
}

// ── Commands from chat ────────────────────────────────────────────────────────

/** What a chat message that starts with `!` asks for. */
export type BangCommand =
  /** Not a terminal command: the message goes to the agent. */
  | { kind: "none" }
  /** `!` with nothing after it. */
  | { kind: "empty" }
  /** Run `command` in the session's terminal. */
  | { kind: "command"; command: string };

/** What the composer says when a `!` has no command after it. */
export const EMPTY_BANG_COMMAND = "Type a command after ! to run it in the terminal, for example !npm test.";

/**
 * Read a chat message as a terminal command. A message that starts with
 * `!` (after leading spaces) and has no files attached runs in the
 * session's terminal. A message with files attached always goes to the
 * agent, since files cannot be typed into a shell.
 */
export function parseBangCommand(text: string, attachmentCount: number): BangCommand {
  if (attachmentCount > 0) return { kind: "none" };
  const trimmed = text.trim();
  if (!trimmed.startsWith("!")) return { kind: "none" };
  const command = trimmed.slice(1).trim();
  return command === "" ? { kind: "empty" } : { kind: "command", command };
}

/** Fence languages whose blocks get a Run button. */
const RUNNABLE_LANGS = new Set(["bash", "sh", "zsh", "shell", "console"]);

/** Whether a code block fenced as `lang` holds shell commands. */
export function isRunnableShellLang(lang: string): boolean {
  return RUNNABLE_LANGS.has(lang.trim().toLowerCase());
}

/** A shell prompt at the start of a `console` line. */
const CONSOLE_PROMPT = /^\s*\$ /;

/**
 * The commands in a shell code block, ready to paste. A `console` block
 * shows a session: when some of its lines start with a `$ ` prompt, only
 * those lines are commands, and the rest are output. They are kept
 * without the prompt. Other languages are pasted as written.
 */
export function shellBlockCommand(lang: string, code: string): string {
  const trimmed = code.replace(/\s+$/, "");
  if (lang.trim().toLowerCase() !== "console") return trimmed;
  const lines = trimmed.split("\n");
  if (!lines.some((line) => CONSOLE_PROMPT.test(line))) return trimmed;
  return lines
    .filter((line) => CONSOLE_PROMPT.test(line))
    .map((line) => line.replace(CONSOLE_PROMPT, ""))
    .join("\n");
}

// ── Panel ─────────────────────────────────────────────────────────────────────

/** Where the panel height is kept between launches. */
export const TERMINAL_HEIGHT_STORAGE_KEY = "automatic.terminalPanelHeight";

export const DEFAULT_TERMINAL_HEIGHT = 280;
export const MIN_TERMINAL_HEIGHT = 120;

/** `height`, kept between the minimum and `maxHeight` (most of the window). */
export function clampTerminalHeight(height: number, maxHeight: number): number {
  const max = Math.max(MIN_TERMINAL_HEIGHT, maxHeight);
  return Math.round(Math.min(max, Math.max(MIN_TERMINAL_HEIGHT, height)));
}

/** A saved panel height, or the default when nothing valid was saved. */
export function parseTerminalHeight(saved: string | null): number {
  const value = saved === null ? NaN : Number(saved);
  return Number.isFinite(value) && value >= MIN_TERMINAL_HEIGHT ? Math.round(value) : DEFAULT_TERMINAL_HEIGHT;
}

/** The line a tab shows when its shell ends. */
export function describeExit(exit: TerminalExit): string {
  if (exit.signal) return `Shell ended by signal: ${exit.signal}.`;
  if (exit.exitCode === null) return "Shell ended. Its exit status could not be read.";
  return `Shell exited with status ${exit.exitCode}.`;
}

/** Whether the key event is the panel's shortcut, Ctrl+` (on every platform). */
export function isTerminalShortcut(event: Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "code" | "key">): boolean {
  return event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey && (event.code === "Backquote" || event.key === "`");
}
