import { fireEvent, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { isNewSessionShortcut, useNewSessionShortcut } from "./useNewSessionShortcut";

const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", { key: "n", ...init });

describe("isNewSessionShortcut", () => {
  it("matches Command+N on macOS and Ctrl+N elsewhere", () => {
    expect(isNewSessionShortcut(key({ metaKey: true }), true)).toBe(true);
    expect(isNewSessionShortcut(key({ ctrlKey: true }), false)).toBe(true);
    expect(isNewSessionShortcut(key({ key: "N", metaKey: true }), true)).toBe(true);
  });

  it("ignores other keys, the other platform's modifier, extra modifiers and repeats", () => {
    expect(isNewSessionShortcut(key({}), true)).toBe(false);
    expect(isNewSessionShortcut(key({ key: "m", metaKey: true }), true)).toBe(false);
    expect(isNewSessionShortcut(key({ ctrlKey: true }), true)).toBe(false);
    expect(isNewSessionShortcut(key({ metaKey: true }), false)).toBe(false);
    expect(isNewSessionShortcut(key({ metaKey: true, shiftKey: true }), true)).toBe(false);
    expect(isNewSessionShortcut(key({ metaKey: true, altKey: true }), true)).toBe(false);
    expect(isNewSessionShortcut(key({ metaKey: true, repeat: true }), true)).toBe(false);
  });
});

describe("useNewSessionShortcut", () => {
  // jsdom's user agent is not a Mac one, so the hook expects Ctrl+N here.
  it("calls onNew on the shortcut while enabled", () => {
    const onNew = vi.fn();
    renderHook(() => useNewSessionShortcut(true, onNew));
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNew).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(window, { key: "n" });
    expect(onNew).toHaveBeenCalledTimes(1);
  });

  it("does nothing while disabled or after unmounting", () => {
    const onNew = vi.fn();
    const { rerender, unmount } = renderHook(({ on }) => useNewSessionShortcut(on, onNew), {
      initialProps: { on: false },
    });
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    rerender({ on: true });
    unmount();
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNew).not.toHaveBeenCalled();
  });
});
