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
 * Run `command` with the user's login shell in a new terminal in `cwd`,
 * and return the terminal's id. The command is one argument to the shell,
 * never typed into an interactive one. Fails when `cwd` is not an existing
 * folder or `command` is not one clean line (see {@link sanitizeTerminalText}).
 */
export function runTerminalCommand(cwd: string, command: string, cols: number, rows: number): Promise<string> {
  return invoke<string>("terminal_run_command", { cwd, command, cols, rows });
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
 * C0 and C1 control except tab and newline (ESC among them, which could
 * move the cursor or redraw the screen), DEL, bidirectional overrides and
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

/** What a shell reads in some text: see {@link scanShell}. */
interface ShellScan {
  /** Inside single, double or `$'...'` quotes that are not closed. */
  open: boolean;
  /** The text ends with a backslash that escapes whatever comes next, such as a newline. */
  trailingEscape: boolean;
  /** The text without its comments, for finding a trailing `|`, `&&` or `||`. */
  code: string;
  /** The text with each line continuation (backslash-newline) removed. */
  joined: string;
}

/** Characters after which the next character starts a word. */
const WORD_BREAK = /\s|[;&|()<>]/;

/**
 * Read `text` the way a POSIX shell (and bash, for `$'...'`) reads it:
 *
 * - Inside single quotes every character is literal up to the next `'`.
 * - Inside `$'...'` a backslash escapes the next character, so `\'` does
 *   not end it.
 * - Elsewhere a backslash escapes the next character, and a backslash
 *   before a newline is a line continuation, which the shell removes.
 *   Inside double quotes `'` is an ordinary character.
 * - An unquoted, unescaped `#` at the start of a word begins a comment to
 *   the end of the line. Nothing inside a comment counts, not even a
 *   backslash at its end.
 */
function scanShell(text: string): ShellScan {
  type Mode = "plain" | "single" | "double" | "ansi" | "comment";
  let mode: Mode = "plain";
  let escaped = false;
  let wordStart = true;
  let afterDollar = false;
  let code = "";
  let joined = "";
  const chars = [...text];
  for (let i = 0; i < chars.length; i += 1) {
    const c = chars[i];
    if (mode === "comment") {
      if (c === "\n") {
        mode = "plain";
        wordStart = true;
        code += c;
      }
      joined += c;
      continue;
    }
    if (mode === "single") {
      if (c === "'") mode = "plain";
      code += c;
      joined += c;
      continue;
    }
    if (escaped) {
      escaped = false;
      wordStart = false;
      afterDollar = false;
      code += c;
      joined += c;
      continue;
    }
    if (c === "\\") {
      if (chars[i + 1] === "\n" && mode !== "ansi") {
        // A line continuation: both characters go.
        i += 1;
        continue;
      }
      escaped = true;
      code += c;
      joined += c;
      continue;
    }
    code += c;
    joined += c;
    if (mode === "ansi") {
      if (c === "'") mode = "plain";
      continue;
    }
    if (mode === "double") {
      if (c === '"') mode = "plain";
      continue;
    }
    if (c === "#" && wordStart) {
      mode = "comment";
      code = code.slice(0, -1);
      continue;
    }
    if (c === "'") mode = afterDollar ? "ansi" : "single";
    else if (c === '"') mode = "double";
    afterDollar = c === "$";
    wordStart = WORD_BREAK.test(c);
  }
  return { open: mode === "single" || mode === "double" || mode === "ansi", trailingEscape: escaped, code, joined };
}

/** Whether `command`, as typed so far, needs another line before the shell runs it. */
function isIncomplete(command: string, heredoc: string | null): boolean {
  if (heredoc !== null) return true;
  const state = scanShell(command);
  if (state.open || state.trailingEscape) return true;
  const lastLine = state.code.slice(state.code.lastIndexOf("\n") + 1);
  return /(\|\||&&|\|)\s*$/.test(lastLine);
}

/** The delimiter of a here-document that `line` opens, such as `EOF` in `cat <<'EOF'`. */
function heredocDelimiter(line: string): string | null {
  // `<<<` is a here-string, which takes no further lines.
  const match = /(?<!<)<<(?!<)-?\s*(['"]?)([A-Za-z_][A-Za-z0-9_]*)\1/.exec(line);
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

/** What a shell code block's Run button can do with it. */
export type ShellBlock =
  /** One line, which Run can start as a command once the user confirms it. */
  | { kind: "line"; command: string }
  /** Still more than one line after joining continuations. Run refuses it. */
  | { kind: "multiline"; text: string }
  | { kind: "empty" };

/**
 * The command in a shell code block, ready for Run. The text is cleaned of
 * unsafe characters, a `console` block loses its prompts and output, and
 * line continuations are joined. A block that still has more than one line
 * is reported as such: Run starts one single-line command only.
 */
export function shellBlockCommand(lang: string, code: string): ShellBlock {
  let text = sanitizeTerminalText(code).replace(/\s+$/, "");
  if (lang.trim().toLowerCase() === "console") text = consoleCommands(text);
  text = scanShell(text).joined.replace(/\s+$/, "").replace(/^\s*\n/, "");
  if (text.trim() === "") return { kind: "empty" };
  return text.includes("\n") ? { kind: "multiline", text } : { kind: "line", command: text.trim() };
}

/**
 * What a code block fenced as `lang` offers to Run, or null for no Run
 * button. A shell-fenced block always offers Run (see
 * {@link shellBlockCommand}). Agents often leave a command block
 * unfenced, so a block with no language offers Run too, but only when it
 * is one line that {@link checkChatCommand} accepts. An unfenced block of
 * several lines is more often output or file text than commands, so it
 * gets no button. Run only shows the command in the terminal panel; it
 * starts after the user confirms there.
 */
export function runnableBlockCommand(lang: string, code: string): ShellBlock | null {
  if (isRunnableShellLang(lang)) return shellBlockCommand(lang, code);
  if (lang.trim() !== "") return null;
  const block = shellBlockCommand(lang, code);
  return block.kind === "line" && checkChatCommand(block.command).ok ? block : null;
}

/** The longest command a chat may run. Mirrors `MAX_CHAT_COMMAND` in `terminal/shell.rs`. */
export const MAX_CHAT_COMMAND = 500;

/** A character a chat command may hold: printable ASCII (0x20 to 0x7E) or tab. */
const ALLOWED_CHARACTER = /^[\x20-\x7E\t]$/;

/**
 * `command` ready to run from chat, or why it cannot run. The same rules
 * as `checked_command` in `terminal/shell.rs`: one line, at most
 * {@link MAX_CHAT_COMMAND} characters, only printable ASCII and tab, and
 * not starting with `>`. A character outside printable ASCII, such as a
 * wide space or a bidi control, could make the command read differently
 * from what runs, so it is refused, never escaped.
 */
export function checkChatCommand(command: string): { ok: true; command: string } | { ok: false; reason: string } {
  const cleaned = sanitizeTerminalText(command).replace(/^[ \t]+|[ \t]+$/g, "");
  if (cleaned === "") return { ok: false, reason: "There is no command to run." };
  if (cleaned.includes("\n")) return { ok: false, reason: "Only a single-line command can run from chat." };
  const characters = [...cleaned];
  if (characters.length > MAX_CHAT_COMMAND) {
    return {
      ok: false,
      reason: `The command is ${characters.length} characters long. A command from chat can be at most ${MAX_CHAT_COMMAND} characters.`,
    };
  }
  const index = characters.findIndex((c) => !ALLOWED_CHARACTER.test(c));
  if (index >= 0) {
    const code = (characters[index].codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0");
    return {
      ok: false,
      reason: `The command has a character that is not plain printable ASCII (U+${code}) at position ${index + 1}. A command from chat may use only printable ASCII characters and tabs.`,
    };
  }
  if (cleaned.startsWith(">")) {
    return { ok: false, reason: "The command starts with >, which the shell reads as a redirect that empties a file. It was not run." };
  }
  return { ok: true, command: cleaned };
}

/** A registered project's key and folder, as the panel needs them. */
export interface ProjectFolder {
  key: string;
  /** Empty for a project with no folder. */
  directory: string;
}

/**
 * The folder a new shell tab starts in: the selected project's folder, or
 * null (the home folder) when no project is selected or the project has
 * no folder. Throws when `selectedKey` names no registered project, so the
 * tab can say so instead of starting somewhere unexpected.
 */
export function shellFolderFor(selectedKey: string | null, projects: readonly ProjectFolder[]): string | null {
  if (selectedKey === null) return null;
  const project = projects.find((p) => p.key === selectedKey);
  if (!project) throw new Error(`the project ${selectedKey} is no longer registered`);
  return project.directory === "" ? null : project.directory;
}

/** A saved session's id, project and working folder, as the panel needs them. */
export interface SessionFolder {
  id: string;
  /** The project's local key or name. */
  project: string;
  /** The session's worktree, or its project folder. */
  folder: string;
  archived?: boolean;
}

/**
 * The folder a new shell tab starts in while a session is open: the
 * session's own folder, so the shell works where the agent does. Archiving
 * may remove a session's worktree, so an archived session uses its
 * project's folder from `projectDirectory`. Null when no session is open,
 * the open one is not in `sessions`, or no folder is known; the caller
 * then uses {@link shellFolderFor}.
 *
 * @param openSessionId the open session's id, or null when none is open
 * @param sessions the saved sessions
 * @param projectDirectory the folder of the project a session names, or null
 */
export function sessionShellFolder(
  openSessionId: string | null,
  sessions: readonly SessionFolder[],
  projectDirectory: (project: string) => string | null,
): string | null {
  if (openSessionId === null) return null;
  const session = sessions.find((s) => s.id === openSessionId);
  if (!session) return null;
  const folder = session.archived === true ? projectDirectory(session.project) : session.folder;
  return folder === null || folder === "" ? null : folder;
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

/** The line a tab shows when its shell, or its command for a command tab, ends. */
export function describeExit(exit: TerminalExit, what: "Shell" | "Command" = "Shell"): string {
  if (exit.signal) return `${what} ended by signal: ${exit.signal}.`;
  if (exit.exitCode === null) return `${what} ended. Its exit status could not be read.`;
  return `${what} exited with status ${exit.exitCode}.`;
}

/**
 * The dimmed `$ command` line a command tab starts with, so the tab shows
 * what it ran after the label is cut short. The command is cleaned and
 * kept on one line, so it cannot move the cursor or redraw the screen.
 */
export function commandHeaderLine(command: string): string {
  const shown = sanitizeTerminalText(command).replace(/[\t\n]/g, " ").trim();
  return `\x1b[2m$ ${shown}\x1b[0m\r\n`;
}

/** Whether the key event is the panel's shortcut, Ctrl+` (on every platform). */
export function isTerminalShortcut(event: Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "code" | "key">): boolean {
  return event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey && (event.code === "Backquote" || event.key === "`");
}

// ── Send to chat ──────────────────────────────────────────────────────────────

/** The longest terminal output put in a chat message, in characters. The end is kept. */
export const MAX_CHAT_OUTPUT = 20_000;

/** One line of a terminal's screen. Matches xterm's `IBufferLine`. */
export interface TerminalBufferLine {
  /** Whether this line continues the line above, which was too long for the screen. */
  isWrapped: boolean;
  translateToString(trimRight?: boolean): string;
}

/** A terminal's scrollback and screen. Matches xterm's `IBuffer`. */
export interface TerminalBuffer {
  length: number;
  getLine(y: number): TerminalBufferLine | undefined;
}

/**
 * The text of a terminal's scrollback and screen, as the user sees it.
 * Lines the screen wrapped are joined again, trailing spaces are dropped,
 * and empty lines at the end (the unused part of the screen) are left out.
 */
export function bufferText(buffer: TerminalBuffer): string {
  const lines: string[] = [];
  for (let y = 0; y < buffer.length; y++) {
    const line = buffer.getLine(y);
    if (!line) continue;
    // A line that continues on the next row keeps its trailing spaces, which are part of the text.
    const continues = buffer.getLine(y + 1)?.isWrapped === true;
    const text = line.translateToString(!continues);
    if (line.isWrapped && lines.length > 0) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  while (lines.length > 0 && lines[lines.length - 1].trim() === "") lines.pop();
  return lines.join("\n");
}

/** What a terminal tab holds, for {@link terminalChatMessage}. */
export interface TerminalChatSource {
  /** The folder the tab started in. Null for the home folder. */
  cwd: string | null;
  /** The command a command tab runs. Null for an interactive shell. */
  command: string | null;
  /** The tab's output, or why its terminal could not start. */
  text: string;
}

/**
 * A chat message holding a terminal tab's output: where it ran, then the
 * output in a code block. The fence is longer than any run of backticks in
 * the output, so the output cannot end the block early. Output longer than
 * `maxChars` keeps its end, where errors usually are, and says how much was
 * left out. Control, bidirectional and zero-width characters are removed
 * (see {@link sanitizeTerminalText}), so the user reviews the same text the
 * agent reads.
 */
export function terminalChatMessage(source: TerminalChatSource, maxChars: number = MAX_CHAT_OUTPUT): string {
  let text = sanitizeTerminalText(source.text);
  let note = "";
  if (text.length > maxChars) {
    const cut = text.length - maxChars;
    // Start at the next whole line, so the first line is not a fragment.
    const lineStart = text.indexOf("\n", cut);
    const start = lineStart >= 0 && lineStart < text.length - 1 ? lineStart + 1 : cut;
    text = text.slice(start);
    note = `The first ${start.toLocaleString("en")} characters are left out.\n`;
  }
  const longestRun = Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
  const fence = "`".repeat(Math.max(3, longestRun + 1));
  const where = source.cwd ?? "the home folder";
  const header =
    source.command === null
      ? `Output from the terminal in ${where}:`
      : `Output from this command, run in ${where}:\n${source.command}`;
  return `${header}\n${note}\n${fence}text\n${text}\n${fence}`;
}
