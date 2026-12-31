import { act, fireEvent, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FOLLOW_THRESHOLD, isNearBottom, nextFollowing, useFollowLatest } from "./useFollowLatest";

// A 1000 px conversation in a 400 px view: the bottom is at scrollTop 600.
const at = (scrollTop: number) => ({ scrollTop, scrollHeight: 1000, clientHeight: 400 });

describe("isNearBottom", () => {
  it("counts the bottom and anything within the threshold", () => {
    expect(isNearBottom(at(600))).toBe(true);
    expect(isNearBottom(at(600 - FOLLOW_THRESHOLD))).toBe(true);
    expect(isNearBottom(at(600 - FOLLOW_THRESHOLD - 1))).toBe(false);
  });

  it("counts content shorter than the view as at the bottom", () => {
    expect(isNearBottom({ scrollTop: 0, scrollHeight: 300, clientHeight: 400 })).toBe(true);
  });
});

describe("nextFollowing", () => {
  it("stops following when the user scrolls up", () => {
    expect(nextFollowing(true, 600, at(400), true)).toBe(false);
  });

  it("stops following on an upward scroll inside the threshold", () => {
    // The first small step of a trackpad scroll up from the bottom.
    expect(nextFollowing(true, 600, at(597), true)).toBe(false);
  });

  it("keeps following when a layout change, not the user, moves the view up", () => {
    // The end of the chat was redrawn: it shrank by 100 px and grew back.
    expect(nextFollowing(true, 600, at(500), false)).toBe(true);
    expect(nextFollowing(false, 600, at(500), false)).toBe(false);
  });

  it("keeps following when shrinking content clamps the view to the bottom", () => {
    // The conversation shrank from 1000 to 900 px; the browser moved scrollTop to 500.
    expect(nextFollowing(true, 600, { scrollTop: 500, scrollHeight: 900, clientHeight: 400 }, true)).toBe(true);
  });

  it("follows again on a downward scroll into the threshold", () => {
    expect(nextFollowing(false, 500, at(600 - FOLLOW_THRESHOLD), true)).toBe(true);
  });

  it("keeps following while a smooth scroll moves down", () => {
    // New content grew the conversation; the scroll toward it is part way.
    expect(nextFollowing(true, 300, at(450), true)).toBe(true);
  });

  it("does not follow again on a downward scroll short of the bottom", () => {
    expect(nextFollowing(false, 200, at(400), true)).toBe(false);
  });

  it("follows again once the user reaches the bottom", () => {
    expect(nextFollowing(false, 400, at(590), true)).toBe(true);
  });
});

describe("useFollowLatest", () => {
  /** The hook on a 1000 px conversation in a 400 px view, at the bottom. */
  const atBottom = () => {
    const el = document.createElement("div");
    let top = 600;
    Object.defineProperties(el, {
      scrollHeight: { value: 1000 },
      clientHeight: { value: 400 },
      scrollTop: { get: () => top },
    });
    const scrollTo = vi.fn();
    el.scrollTo = scrollTo;
    const { result } = renderHook(() => useFollowLatest({ current: el }));
    const moveTo = (next: number) => {
      top = next;
      act(() => result.current.onScroll());
    };
    moveTo(600);
    return { el, scrollTo, result, moveTo };
  };

  it("returns to the bottom after a layout change moves the view up", () => {
    const { scrollTo, result, moveTo } = atBottom();
    moveTo(500);
    expect(result.current.following).toBe(true);
    expect(scrollTo).toHaveBeenCalledTimes(1);
  });

  it("stops when the user drags the scrollbar up", () => {
    const { el, scrollTo, result, moveTo } = atBottom();
    fireEvent.pointerDown(el);
    moveTo(500);
    expect(result.current.following).toBe(false);
    expect(scrollTo).not.toHaveBeenCalled();
  });

  it("stops when an upward key scrolls while the page has the focus", () => {
    const { result, moveTo } = atBottom();
    fireEvent.keyDown(document.body, { key: "PageUp" });
    moveTo(500);
    expect(result.current.following).toBe(false);
  });
});
