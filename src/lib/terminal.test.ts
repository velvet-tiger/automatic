import { describe, expect, it } from "vitest";
import {
  clampTerminalHeight,
  sanitizeTerminalText,
  DEFAULT_TERMINAL_HEIGHT,
  describeExit,
  isRunnableShellLang,
  isTerminalShortcut,
  MIN_TERMINAL_HEIGHT,
  parseBangCommand,
  parseTerminalHeight,
  shellBlockCommand,
} from "./terminal";

describe("parseBangCommand", () => {
  it("reads the command after !", () => {
    expect(parseBangCommand("!npm test", 0)).toEqual({ kind: "command", command: "npm test" });
    expect(parseBangCommand("  ! git status \n", 0)).toEqual({ kind: "command", command: "git status" });
  });

  it("refuses a ! command with more than one line, and cleans the command", () => {
    expect(parseBangCommand("!npm install\nnpm test", 0)).toEqual({ kind: "multiline" });
    expect(parseBangCommand("!ls\u001b[2J\u202E", 0)).toEqual({ kind: "command", command: "ls[2J" });
  });

  it("refuses a ! with nothing after it", () => {
    expect(parseBangCommand("!", 0)).toEqual({ kind: "empty" });
    expect(parseBangCommand(" !  \n", 0)).toEqual({ kind: "empty" });
  });

  it("leaves other messages, and any message with files, for the agent", () => {
    expect(parseBangCommand("run npm test!", 0)).toEqual({ kind: "none" });
    expect(parseBangCommand("/compact", 0)).toEqual({ kind: "none" });
    expect(parseBangCommand("!npm test", 1)).toEqual({ kind: "none" });
    expect(parseBangCommand("!", 2)).toEqual({ kind: "none" });
  });
});

describe("shell code blocks", () => {
  it("knows the shell languages", () => {
    for (const lang of ["bash", "sh", "zsh", "shell", "console", "Bash"]) {
      expect(isRunnableShellLang(lang)).toBe(true);
    }
    for (const lang of ["", "ts", "powershell", "text"]) {
      expect(isRunnableShellLang(lang)).toBe(false);
    }
  });

  it("gives one line to type, never with a newline", () => {
    expect(shellBlockCommand("bash", "npm test\n")).toEqual({ kind: "line", command: "npm test" });
    expect(shellBlockCommand("sh", "\n\n")).toEqual({ kind: "empty" });
  });

  it("reports a block with several commands as multi-line", () => {
    expect(shellBlockCommand("bash", "npm install\nnpm test")).toEqual({ kind: "multiline", text: "npm install\nnpm test" });
  });

  it("joins backslash continuations exactly as the shell reads them", () => {
    expect(shellBlockCommand("bash", "docker run \\\n  -it img")).toEqual({ kind: "line", command: "docker run   -it img" });
    // An escaped backslash does not continue the line.
    expect(shellBlockCommand("bash", "echo a\\\\\necho b").kind).toBe("multiline");
    // Inside single quotes the backslash and newline are kept, so the block stays multi-line.
    expect(shellBlockCommand("bash", "echo 'a \\\nb'").kind).toBe("multiline");
  });

  it("strips console prompts and drops output lines", () => {
    expect(shellBlockCommand("console", "$ npm install\nadded 3 packages\n$ npm test\n")).toEqual({
      kind: "multiline",
      text: "npm install\nnpm test",
    });
    expect(shellBlockCommand("console", "  $ ls -la")).toEqual({ kind: "line", command: "ls -la" });
  });

  it("keeps console continuation lines after a backslash or a > prompt", () => {
    expect(shellBlockCommand("console", "$ docker run \\\n  -it img\nHello from img")).toEqual({
      kind: "line",
      command: "docker run   -it img",
    });
    expect(shellBlockCommand("console", "$ cat <<EOF\n> one\n> EOF\none")).toEqual({
      kind: "multiline",
      text: "cat <<EOF\none\nEOF",
    });
  });

  it("reads apostrophes inside double quotes and escaped quotes as the shell does", () => {
    expect(shellBlockCommand("console", "$ git commit -m \"it's done\"\n[main 1a2b3c] it's done")).toEqual({
      kind: "line",
      command: "git commit -m \"it's done\"",
    });
    expect(shellBlockCommand("bash", "git commit -m \"it's done\"")).toEqual({ kind: "line", command: "git commit -m \"it's done\"" });
    expect(shellBlockCommand("console", "$ echo don\\'t\nok")).toEqual({ kind: "line", command: "echo don\\'t" });
    expect(shellBlockCommand("console", "$ echo \"say \\\"hi\\\"\"\nok")).toEqual({ kind: "line", command: "echo \"say \\\"hi\\\"\"" });
    // A backslash inside single quotes is literal, so the quote still closes.
    expect(shellBlockCommand("console", "$ echo 'a\\'\nok")).toEqual({ kind: "line", command: "echo 'a\\'" });
  });

  it("reads an unquoted # at the start of a word as a comment", () => {
    expect(shellBlockCommand("console", "$ ls # don't\nfile.txt")).toEqual({ kind: "line", command: "ls # don't" });
    // A # inside a word, or in quotes, is not a comment.
    expect(shellBlockCommand("console", "$ echo a#'b\n> c'\nout")).toEqual({ kind: "multiline", text: "echo a#'b\nc'" });
    // A backslash at the end of a comment does not join the next line.
    expect(shellBlockCommand("bash", "ls # see \\\nls").kind).toBe("multiline");
  });

  it("joins a continuation after a double-quoted apostrophe", () => {
    expect(shellBlockCommand("bash", "git commit -m \"it's\" \\\n  --amend")).toEqual({
      kind: "line",
      command: "git commit -m \"it's\"   --amend",
    });
    expect(shellBlockCommand("console", "$ git commit -m \"it's\" \\\n> --amend\n[main 1a2b3c] it's")).toEqual({
      kind: "line",
      command: "git commit -m \"it's\" --amend",
    });
  });

  it("does not take output that starts with > for a continuation", () => {
    expect(shellBlockCommand("console", "$ npm test\n> app@1.0.0 test\n> vitest run\nok")).toEqual({
      kind: "line",
      command: "npm test",
    });
    expect(shellBlockCommand("console", "$ echo 'one\n> two'\none\ntwo")).toEqual({ kind: "multiline", text: "echo 'one\ntwo'" });
  });

  it("keeps a console block with no prompts, and other languages, as written", () => {
    expect(shellBlockCommand("console", "npm test\n")).toEqual({ kind: "line", command: "npm test" });
    expect(shellBlockCommand("bash", "$ not a prompt")).toEqual({ kind: "line", command: "$ not a prompt" });
  });

  it("removes escapes, controls, bidi overrides and zero-width characters", () => {
    const hostile = "echo hi\u001b[201~\u0007\u009b\u202Eevil\u2066\u200B\uFEFF\r";
    expect(sanitizeTerminalText(hostile)).toBe("echo hi[201~evil\n");
    expect(sanitizeTerminalText("a\tb\r\nc")).toBe("a\tb\nc");
    expect(shellBlockCommand("bash", "ls\u001b[201~; rm -rf x")).toEqual({ kind: "line", command: "ls[201~; rm -rf x" });
  });
});

describe("panel height", () => {
  it("keeps the height between the minimum and the window's share", () => {
    expect(clampTerminalHeight(10, 800)).toBe(MIN_TERMINAL_HEIGHT);
    expect(clampTerminalHeight(5000, 800)).toBe(800);
    expect(clampTerminalHeight(300.4, 800)).toBe(300);
  });

  it("reads a saved height, or the default for a missing or bad one", () => {
    expect(parseTerminalHeight("320")).toBe(320);
    expect(parseTerminalHeight(null)).toBe(DEFAULT_TERMINAL_HEIGHT);
    expect(parseTerminalHeight("tall")).toBe(DEFAULT_TERMINAL_HEIGHT);
    expect(parseTerminalHeight("5")).toBe(DEFAULT_TERMINAL_HEIGHT);
  });
});

describe("exit and shortcut", () => {
  it("describes how a shell ended", () => {
    expect(describeExit({ exitCode: 0, signal: null })).toBe("Shell exited with status 0.");
    expect(describeExit({ exitCode: 1, signal: "Hangup: 1" })).toBe("Shell ended by signal: Hangup: 1.");
    expect(describeExit({ exitCode: null, signal: null })).toContain("could not be read");
  });

  it("matches Ctrl+` only", () => {
    const key = { ctrlKey: true, metaKey: false, altKey: false, shiftKey: false, code: "Backquote", key: "`" };
    expect(isTerminalShortcut(key)).toBe(true);
    expect(isTerminalShortcut({ ...key, metaKey: true })).toBe(false);
    expect(isTerminalShortcut({ ...key, ctrlKey: false })).toBe(false);
    expect(isTerminalShortcut({ ...key, code: "KeyA", key: "a" })).toBe(false);
  });
});
