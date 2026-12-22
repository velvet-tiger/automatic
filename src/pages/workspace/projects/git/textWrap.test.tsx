import { act, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CommitText } from "./CommitText";
import { parseTextWrap, resetTextWrapForTests, setTextWrap, TEXT_WRAP_STORAGE_KEY, useTextWrap } from "./textWrap";

beforeEach(() => {
  localStorage.clear();
  resetTextWrapForTests();
});
afterEach(() => vi.restoreAllMocks());

describe("the text wrap choice", () => {
  it("is off unless storage holds true", () => {
    expect(parseTextWrap(null)).toBe(false);
    expect(parseTextWrap("yes")).toBe(false);
    expect(parseTextWrap("false")).toBe(false);
    expect(parseTextWrap("true")).toBe(true);
  });

  it("starts from storage, and a change reaches every user of it and storage", () => {
    localStorage.setItem(TEXT_WRAP_STORAGE_KEY, "true");
    const one = renderHook(() => useTextWrap());
    const two = renderHook(() => useTextWrap());
    expect([one.result.current, two.result.current]).toEqual([true, true]);
    act(() => setTextWrap(false));
    expect([one.result.current, two.result.current]).toEqual([false, false]);
    expect(localStorage.getItem(TEXT_WRAP_STORAGE_KEY)).toBe("false");
  });

  it("keeps the choice in memory when storage fails", () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.stubGlobal("localStorage", {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    });
    try {
      const { result } = renderHook(() => useTextWrap());
      expect(result.current).toBe(false);
      act(() => setTextWrap(true));
      expect(result.current).toBe(true);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("CommitText", () => {
  it("joins the tab order only while its text is cut off", () => {
    const width = vi.spyOn(HTMLElement.prototype, "scrollWidth", "get").mockReturnValue(500);
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(100);
    const { unmount } = render(<CommitText text="a long message" />);
    const text = screen.getByText("a long message");
    expect(text).toHaveAttribute("tabindex", "0");
    expect(text).toHaveClass("overflow-x-auto");
    act(() => setTextWrap(true));
    expect(text).not.toHaveAttribute("tabindex");
    expect(text).toHaveClass("wrap-anywhere");
    expect(text).not.toHaveClass("overflow-x-auto");
    unmount();

    act(() => setTextWrap(false));
    width.mockReturnValue(100);
    render(<CommitText text="short" />);
    expect(screen.getByText("short")).not.toHaveAttribute("tabindex");
  });
});
