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

/**
 * Type a command from chat into the terminal `id`: `text` alone for the
 * user to review, or with `submit` after emptying the input line and
 * followed by Enter. `text` must be one clean line (see
 * {@link sanitizeTerminalText}). The backend refuses while another
 * program is in the terminal's foreground, and refuses a submit on
 * Windows; the promise rejects with the reason.
 */
export function writeFromChat(id: string, text: string, submit: boolean): Promise<void> {
  return invoke<void>("terminal_write_from_chat", { id, text, submit });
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

/**
 * Characters that must never reach a shell from chat or agent text: every
 * C0 and C1 control except tab and newline (ESC among them, which could end
 * a bracketed paste or move the cursor), DEL, bidirectional overrides and
 * marks, and zero-width characters, which make text read differently from
 * the bytes the shell gets.
 */
const UNSAFE_CHARACTERS = /[\u0000-\u0008\u000B-\u001F\u007F-\u009F\u061C\u200B-\u200F\u202A-\u202E\u2060-\u2069\uFEFF]/g;

/** `text` with Windows and old Mac line ends as `\n`, and unsafe characters removed. */
export function sanitizeTerminalText(text: string): string {
  return text.replace(/\r\n?/g, "\n").replace(UNSAFE_CHARACTERS, "");
}

/** What a chat message that starts with `!` asks for. */
export type BangCommand =
  /** Not a terminal command: the message goes to the agent. */
  | { kind: "none" }
  /** `!` with nothing after it. */
  | { kind: "empty" }
  /** More than one line, which the terminal would run line by line. */
  | { kind: "multiline" }
  /** Run `command` in the session's terminal. */
  | { kind: "command"; command: string };

/** What the composer says when a `!` has no command after it. */
export const EMPTY_BANG_COMMAND = "Type a command after ! to run it in the terminal, for example !npm test.";

/** What the composer says when a `!` command has more than one line. */
export const MULTILINE_BANG_COMMAND = "A ! command must fit on one line. Run each line as its own ! message.";

/**
 * Read a chat message as a terminal command. A message that starts with
 * `!` (after leading spaces) and has no files attached runs in the
 * session's terminal. A message with files attached always goes to the
 * agent, since files cannot be typed into a shell. The command is cleaned
 * of unsafe characters (see {@link sanitizeTerminalText}).
 */
export function parseBangCommand(text: string, attachmentCount: number): BangCommand {
  if (attachmentCount > 0) return { kind: "none" };
  const trimmed = sanitizeTerminalText(text).trim();
  if (!trimmed.startsWith("!")) return { kind: "none" };
  const command = trimmed.slice(1).trim();
  if (command === "") return { kind: "empty" };
  return command.includes("\n") ? { kind: "multiline" } : { kind: "command", command };
}

/** Fence languages whose blocks get a Run button. */
const RUNNABLE_LANGS = new Set(["bash", "sh", "zsh", "shell", "console"]);

/** Whether a code block fenced as `lang` holds shell commands. */
export function isRunnableShellLang(lang: string): boolean {
  return RUNNABLE_LANGS.has(lang.trim().toLowerCase());
}

/** A shell prompt at the start of a `console` line. */
const CONSOLE_PROMPT = /^\s*\$ /;

/** The shell's continuation prompt (PS2), which it prints at the start of a line. */
const CONTINUATION_PROMPT = /^> /;

/** Where a shell's quoting stands at the end of some text. */
interface QuoteState {
  /** Inside single or double quotes that are not closed. */
  open: boolean;
  /** The text ends with a backslash that escapes whatever comes next, such as a newline. */
  trailingEscape: boolean;
}

/**
 * Read `text` the way a POSIX shell reads quotes. Inside single quotes
 * every character is literal up to the next `'`. Elsewhere a backslash
 * escapes the next character, so `\'` and `\"` do not open or close
 * quotes. Inside double quotes `'` is an ordinary character.
 */
function scanQuotes(text: string): QuoteState {
  let single = false;
  let double = false;
  let escaped = false;
  for (const c of text) {
    if (single) {
      if (c === "'") single = false;
    } else if (escaped) {
      escaped = false;
    } else if (c === "\\") {
      escaped = true;
    } else if (c === "'" && !double) {
      single = true;
    } else if (c === '"') {
      double = !double;
    }
  }
  return { open: single || double, trailingEscape: escaped };
}

/** Whether `command`, as typed so far, needs another line before the shell runs it. */
function isIncomplete(command: string, heredoc: string | null): boolean {
  if (heredoc !== null) return true;
  const state = scanQuotes(command);
  if (state.open || state.trailingEscape) return true;
  const lastLine = command.slice(command.lastIndexOf("\n") + 1);
  return /(\|\||&&|\|)\s*$/.test(lastLine);
}

/** The delimiter of a here-document that `line` opens, such as `EOF` in `cat <<'EOF'`. */
function heredocDelimiter(line: string): string | null {
  const match = /<<-?\s*(['"]?)([A-Za-z_][A-Za-z0-9_]*)\1/.exec(line);
  return match ? match[2] : null;
}

/**
 * The commands of a `console` block, without prompts. A line that starts
 * with `$ ` is a command. A line after it belongs to the same command only
 * while that command is incomplete (a trailing `\`, `|`, `&&` or `||`, an
 * open quote, or an open here-document), and loses its `> ` continuation
 * prompt. Any other line is output and dropped, so output that happens to
 * start with `> `, as npm's does, is not taken for input. A block with no
 * `$ ` prompt is kept as written.
 */
function consoleCommands(code: string): string {
  const lines = code.split("\n");
  if (!lines.some((line) => CONSOLE_PROMPT.test(line))) return code;
  const kept: string[] = [];
  let command: string | null = null;
  let heredoc: string | null = null;
  for (const line of lines) {
    if (command !== null && isIncomplete(command, heredoc)) {
      const text = line.replace(CONTINUATION_PROMPT, "");
      kept.push(text);
      command += `\n${text}`;
      if (heredoc !== null && text.trim() === heredoc) heredoc = null;
    } else if (CONSOLE_PROMPT.test(line)) {
      command = line.replace(CONSOLE_PROMPT, "");
      kept.push(command);
      heredoc = heredocDelimiter(command);
    } else {
      command = null;
      heredoc = null;
    }
  }
  return kept.join("\n");
}

/**
 * `text` with each backslash-newline removed, which is exactly how the
 * shell reads a line continuation. Inside single quotes the shell keeps
 * the backslash and the newline, so they are kept there too.
 */
function joinContinuations(text: string): string {
  let out = "";
  let single = false;
  let double = false;
  const chars = [...text];
  for (let i = 0; i < chars.length; i += 1) {
    const c = chars[i];
    if (single) {
      if (c === "'") single = false;
      out += c;
    } else if (c === "\\") {
      const next = chars[i + 1];
      if (next === "\n") {
        // A line continuation: both characters go.
        i += 1;
      } else {
        out += c + (next ?? "");
        i += 1;
      }
    } else {
      if (c === "'" && !double) single = true;
      else if (c === '"') double = !double;
      out += c;
    }
  }
  return out;
}

/** What a shell code block's Run button can do with it. */
export type ShellBlock =
  /** One line, safe to type into the terminal without pressing Enter. */
  | { kind: "line"; command: string }
  /** Still more than one line after joining continuations. Typing it would run each line. */
  | { kind: "multiline"; text: string }
  | { kind: "empty" };

/**
 * The command in a shell code block, ready to type into a terminal. The
 * text is cleaned of unsafe characters, a `console` block loses its prompts
 * and output, and line continuations are joined. A block that still has
 * more than one line is reported as such, since a newline typed into a
 * shell runs the line before it.
 */
export function shellBlockCommand(lang: string, code: string): ShellBlock {
  let text = sanitizeTerminalText(code).replace(/\s+$/, "");
  if (lang.trim().toLowerCase() === "console") text = consoleCommands(text);
  text = joinContinuations(text).replace(/\s+$/, "").replace(/^\s*\n/, "");
  if (text.trim() === "") return { kind: "empty" };
  return text.includes("\n") ? { kind: "multiline", text } : { kind: "line", command: text.trim() };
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
