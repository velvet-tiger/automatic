import { afterEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { applyStoredUi2, isUi2On, setUi2, useUi2 } from "./ui2";

const rootUi = () => document.documentElement.getAttribute("data-ui");

afterEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("data-ui");
});

describe("UI 2.0 setting", () => {
  it("is off by default and leaves the root element alone", () => {
    applyStoredUi2();
    expect(isUi2On()).toBe(false);
    expect(rootUi()).toBeNull();
  });

  it("treats an unknown stored value as off", () => {
    localStorage.setItem("automatic.ui2", "yes please");
    applyStoredUi2();
    expect(isUi2On()).toBe(false);
    expect(rootUi()).toBeNull();
  });

  it("marks the root element when turned on, and clears the mark when turned off", () => {
    setUi2(true);
    expect(rootUi()).toBe("2");
    setUi2(false);
    expect(rootUi()).toBeNull();
    expect(localStorage.length).toBe(0);
  });

  it("applies a choice stored by an earlier run", () => {
    setUi2(true);
    document.documentElement.removeAttribute("data-ui");
    applyStoredUi2();
    expect(rootUi()).toBe("2");
  });
});

describe("useUi2", () => {
  it("follows the setting both ways", () => {
    const { result } = renderHook(() => useUi2());
    expect(result.current).toBe(false);
    act(() => setUi2(true));
    expect(result.current).toBe(true);
    act(() => setUi2(false));
    expect(result.current).toBe(false);
  });

  it("is on for a component that mounts after localStorage refused the write", () => {
    const setItem = vi.fn(() => {
      throw new DOMException("full", "QuotaExceededError");
    });
    vi.stubGlobal("localStorage", { getItem: () => null, setItem });
    try {
      setUi2(true);
      expect(setItem).toHaveBeenCalled();
      expect(isUi2On()).toBe(false);
      expect(renderHook(() => useUi2()).result.current).toBe(true);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("follows a change made in another window", () => {
    const { result } = renderHook(() => useUi2());
    localStorage.setItem("automatic.ui2", "on");
    act(() => {
      window.dispatchEvent(new StorageEvent("storage", { key: "automatic.ui2" }));
    });
    expect(result.current).toBe(true);
    expect(rootUi()).toBe("2");
  });
});
