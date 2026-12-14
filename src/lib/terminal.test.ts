import { describe, expect, it } from "vitest";
import {
  clampTerminalHeight,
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

  it("strips console prompts and drops output lines", () => {
    expect(shellBlockCommand("console", "$ npm install\nadded 3 packages\n$ npm test\n")).toBe("npm install\nnpm test");
    expect(shellBlockCommand("console", "  $ ls -la")).toBe("ls -la");
  });

  it("keeps a console block with no prompts, and other languages, as written", () => {
    expect(shellBlockCommand("console", "npm test\n")).toBe("npm test");
    expect(shellBlockCommand("bash", "$ not a prompt here\necho hi\n")).toBe("$ not a prompt here\necho hi");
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
