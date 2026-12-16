/**
 * Dictation: how dictated words join the typed text, and how the hook
 * starts, follows and stops a dictation.
 */
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { act, renderHook, waitFor } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DICTATION_EVENT, mergeDictation, useDictation, type DictationEvent } from "./dictation";

describe("mergeDictation", () => {
  it("puts a space between typed text and dictated words", () => {
    expect(mergeDictation("Fix the", "login bug")).toBe("Fix the login bug");
  });

  it("adds no space after typed whitespace or into an empty box", () => {
    expect(mergeDictation("Fix the ", "login bug")).toBe("Fix the login bug");
    expect(mergeDictation("First line\n", "second")).toBe("First line\nsecond");
    expect(mergeDictation("", "hello")).toBe("hello");
  });

  it("keeps the typed text when nothing was heard", () => {
    expect(mergeDictation("Fix the", "   ")).toBe("Fix the");
    expect(mergeDictation("", "")).toBe("");
  });

  it("trims the recognizer's own padding", () => {
    expect(mergeDictation("a", "  b  ")).toBe("a b");
  });
});

describe("useDictation", () => {
  let send: (event: DictationEvent) => void;

  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ speech_available: true });
    vi.mocked(listen).mockImplementation((name, handler) => {
      if (name === DICTATION_EVENT) {
        send = (payload) => handler({ event: name, id: 0, payload } as Parameters<typeof handler>[0]);
      }
      return Promise.resolve(() => {});
    });
  });

  /** A message box that keeps its own text, as the session screens do. */
  function setup(initial: string, enabled = true) {
    let value = initial;
    const hook = renderHook(
      ({ on }: { on: boolean }) =>
        useDictation({
          value,
          onChange: (next) => {
            value = next;
            hook.rerender({ on });
          },
          enabled: on,
        }),
      { initialProps: { on: enabled } },
    );
    return { hook, text: () => value, setText: (next: string, on = true) => ((value = next), hook.rerender({ on })) };
  }

  function startedId(): number {
    const call = invokeMock.mock.calls.find(([cmd]) => cmd === "speech_start");
    return (call?.[1] as { id: number }).id;
  }

  it("appends dictated words to the typed text and replaces them as they change", async () => {
    const { hook, text } = setup("Fix the");
    await waitFor(() => expect(hook.result.current.available).toBe(true));

    act(() => hook.result.current.toggle());
    expect(hook.result.current.listening).toBe(true);
    const id = startedId();

    act(() => send({ kind: "text", id, text: "log", isFinal: false }));
    expect(text()).toBe("Fix the log");
    act(() => send({ kind: "text", id, text: "login bug", isFinal: true }));
    expect(text()).toBe("Fix the login bug");
    expect(hook.result.current.listening).toBe(true);

    act(() => send({ kind: "ended", id }));
    expect(hook.result.current.listening).toBe(false);
  });

  it("ignores updates from another dictation", async () => {
    const { hook, text } = setup("");
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    act(() => send({ kind: "text", id: id + 1000, text: "not mine", isFinal: false }));
    expect(text()).toBe("");
  });

  it("stops when toggled again and drops late words", async () => {
    const { hook, text } = setup("");
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    act(() => hook.result.current.toggle());
    expect(hook.result.current.listening).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith("speech_stop", { id });
    act(() => send({ kind: "text", id, text: "late", isFinal: false }));
    expect(text()).toBe("");
  });

  it("stops when the user changes the text, such as a send clearing it", async () => {
    const { hook, setText } = setup("draft");
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    act(() => setText(""));
    expect(hook.result.current.listening).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith("speech_stop", { id });
  });

  it("stops when the box is disabled and when it unmounts", async () => {
    const { hook, setText } = setup("");
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const first = startedId();
    act(() => setText("", false));
    expect(invokeMock).toHaveBeenCalledWith("speech_stop", { id: first });

    invokeMock.mockClear();
    act(() => setText("", true));
    act(() => hook.result.current.toggle());
    const second = startedId();
    hook.unmount();
    expect(invokeMock).toHaveBeenCalledWith("speech_stop", { id: second });
  });

  it("shows why dictation could not start and leaves the box alone", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "speech_available") return Promise.resolve(true);
      if (cmd === "speech_start") return Promise.reject("Automatic is not allowed to use the microphone.");
      return Promise.resolve(undefined);
    });
    const { hook, text } = setup("typed");
    await waitFor(() => expect(hook.result.current.available).toBe(true));

    act(() => hook.result.current.toggle());
    await waitFor(() => expect(hook.result.current.listening).toBe(false));
    expect(hook.result.current.notice).toBe("Automatic is not allowed to use the microphone.");
    expect(text()).toBe("typed");

    act(() => hook.result.current.dismissNotice());
    expect(hook.result.current.notice).toBeNull();
  });

  it("stops a start that finishes after the user already stopped it", async () => {
    let finishStart: () => void = () => {};
    mockInvoke({
      speech_available: true,
      speech_start: () => new Promise<void>((resolve) => (finishStart = resolve)),
    });
    const { hook } = setup("");
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    // The stop reaches the backend first and finds nothing to stop.
    act(() => hook.result.current.toggle());
    invokeMock.mockClear();
    await act(async () => finishStart());
    expect(invokeMock).toHaveBeenCalledWith("speech_stop", { id });
    expect(hook.result.current.listening).toBe(false);
  });

  it("does not stop when a render shows an older dictated text", async () => {
    // The parent stores the text but renders only when the test says so,
    // as React may when updates arrive faster than it renders.
    let value = "";
    const hook = renderHook(() =>
      useDictation({
        value,
        onChange: (next) => {
          value = next;
        },
        enabled: true,
      }),
    );
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    act(() => send({ kind: "text", id, text: "fix", isFinal: false }));
    const older = value;
    act(() => send({ kind: "text", id, text: "fix the bug", isFinal: false }));
    value = older;
    hook.rerender();
    expect(hook.result.current.listening).toBe(true);

    // Text the dictation never wrote is the user's, and stops it.
    value = "fix the bug and";
    hook.rerender();
    expect(hook.result.current.listening).toBe(false);
  });

  it("stops when the user edits back to an earlier dictated text", async () => {
    let value = "";
    const hook = renderHook(() =>
      useDictation({
        value,
        onChange: (next) => {
          value = next;
        },
        enabled: true,
      }),
    );
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    act(() => send({ kind: "text", id, text: "fix", isFinal: false }));
    hook.rerender();
    act(() => send({ kind: "text", id, text: "fix the", isFinal: false }));
    hook.rerender();
    expect(hook.result.current.listening).toBe(true);

    // Deleting the last word matches an earlier result, but it is an edit.
    value = "fix";
    hook.rerender();
    expect(hook.result.current.listening).toBe(false);
  });

  it("shows a recognizer error", async () => {
    const { hook } = setup("");
    await waitFor(() => expect(hook.result.current.available).toBe(true));
    act(() => hook.result.current.toggle());
    const id = startedId();

    act(() => send({ kind: "error", id, message: "No speech was heard." }));
    act(() => send({ kind: "ended", id }));
    expect(hook.result.current.notice).toBe("No speech was heard.");
    expect(hook.result.current.listening).toBe(false);
  });
});
