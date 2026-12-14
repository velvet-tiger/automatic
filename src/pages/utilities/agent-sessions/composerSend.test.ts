import { describe, expect, it, vi } from "vitest";
import { EMPTY_BANG_COMMAND, MULTILINE_BANG_COMMAND } from "../../../lib/terminal";
import { sendFromComposer, type ComposerSendDeps } from "./composerSend";

function deps(overrides: Partial<ComposerSendDeps> = {}) {
  const all = {
    agent: "claude" as const,
    sendPrompt: vi.fn().mockResolvedValue("sent"),
    compact: vi.fn().mockResolvedValue("sent"),
    runInTerminal: vi.fn().mockResolvedValue(null),
    setError: vi.fn(),
    ...overrides,
  };
  return all;
}

describe("sendFromComposer", () => {
  it("runs !cmd in the terminal and does not send it to the agent", async () => {
    const d = deps();
    expect(await sendFromComposer("!npm test", [], d)).toBe(true);
    expect(d.runInTerminal).toHaveBeenCalledWith("npm test");
    expect(d.sendPrompt).not.toHaveBeenCalled();
    expect(d.compact).not.toHaveBeenCalled();
  });

  it("refuses a bare ! and keeps the message", async () => {
    const d = deps();
    expect(await sendFromComposer("!", [], d)).toBe(false);
    expect(d.setError).toHaveBeenLastCalledWith(EMPTY_BANG_COMMAND);
    expect(d.runInTerminal).not.toHaveBeenCalled();
    expect(d.sendPrompt).not.toHaveBeenCalled();
  });

  it("refuses a multi-line ! command and keeps the message", async () => {
    const d = deps();
    expect(await sendFromComposer("!npm install\nnpm test", [], d)).toBe(false);
    expect(d.setError).toHaveBeenLastCalledWith(MULTILINE_BANG_COMMAND);
    expect(d.runInTerminal).not.toHaveBeenCalled();
  });

  it("shows the terminal's refusal and keeps the message", async () => {
    const d = deps({ runInTerminal: vi.fn().mockResolvedValue("Not on Windows.") });
    expect(await sendFromComposer("!ls", [], d)).toBe(false);
    expect(d.setError).toHaveBeenLastCalledWith("Not on Windows.");
    expect(d.sendPrompt).not.toHaveBeenCalled();
  });

  it("sends a ! message with files to the agent", async () => {
    const d = deps();
    expect(await sendFromComposer("!look at this", ["/tmp/a.png"], d)).toBe(true);
    expect(d.sendPrompt).toHaveBeenCalledWith("!look at this", ["/tmp/a.png"]);
    expect(d.runInTerminal).not.toHaveBeenCalled();
  });

  it("says so when there is no terminal panel", async () => {
    const d = deps({ runInTerminal: null });
    expect(await sendFromComposer("!ls", [], d)).toBe(false);
    expect(d.setError).toHaveBeenLastCalledWith("The terminal panel is not available here.");
    expect(d.sendPrompt).not.toHaveBeenCalled();
  });

  it("still compacts on /compact and sends other messages", async () => {
    const d = deps();
    expect(await sendFromComposer("/compact", [], d)).toBe(true);
    expect(d.compact).toHaveBeenCalled();
    expect(await sendFromComposer("hello", [], d)).toBe(true);
    expect(d.sendPrompt).toHaveBeenCalledWith("hello", []);
  });
});
