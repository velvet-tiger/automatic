import { afterEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { useReducedMotion } from "./useReducedMotion";

/** A matchMedia stub whose reduced-motion answer the test can change, firing "change". */
function stubReducedMotion(initial: boolean) {
  let matches = initial;
  const listeners = new Set<EventListenerOrEventListenerObject>();
  vi.spyOn(window, "matchMedia").mockImplementation(
    (query: string) =>
      ({
        get matches() {
          return query === "(prefers-reduced-motion: reduce)" && matches;
        },
        media: query,
        onchange: null,
        addEventListener: (_: string, fn: EventListenerOrEventListenerObject) => {
          listeners.add(fn);
        },
        removeEventListener: (_: string, fn: EventListenerOrEventListenerObject) => {
          listeners.delete(fn);
        },
        addListener: () => {},
        removeListener: () => {},
        dispatchEvent: () => false,
      }) as MediaQueryList,
  );
  return {
    set(next: boolean) {
      matches = next;
      const event = new Event("change");
      for (const fn of listeners) {
        if (typeof fn === "function") fn(event);
        else fn.handleEvent(event);
      }
    },
    listeners,
  };
}

describe("useReducedMotion", () => {
  afterEach(() => vi.restoreAllMocks());

  it("reads the OS setting and follows a change to it", () => {
    const media = stubReducedMotion(false);
    const { result, unmount } = renderHook(() => useReducedMotion());
    expect(result.current).toBe(false);
    act(() => media.set(true));
    expect(result.current).toBe(true);
    unmount();
    expect(media.listeners.size).toBe(0);
  });
});
