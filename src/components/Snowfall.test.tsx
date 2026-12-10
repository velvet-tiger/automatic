import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setStoredTheme } from "../lib/theme";
import { Snowfall, SNOWFALL_DURATION_MS } from "./Snowfall";

function setReducedMotion(reduce: boolean) {
  vi.spyOn(window, "matchMedia").mockImplementation(
    (query: string) =>
      ({
        matches: reduce && query === "(prefers-reduced-motion: reduce)",
        media: query,
        onchange: null,
        addEventListener: () => {},
        removeEventListener: () => {},
        addListener: () => {},
        removeListener: () => {},
        dispatchEvent: () => false,
      }) as MediaQueryList,
  );
}

const snow = () => screen.queryByTestId("snowfall");

describe("Snowfall", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
    setReducedMotion(false);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("snows when the user turns on a Christmas theme, then stops after ten seconds", () => {
    localStorage.setItem("automatic.theme", "dark");
    render(<Snowfall />);
    expect(snow()).toBeNull();

    act(() => setStoredTheme("christmas"));
    expect(snow()).not.toBeNull();
    expect(snow()?.children.length).toBeGreaterThan(0);

    act(() => vi.advanceTimersByTime(SNOWFALL_DURATION_MS - 1));
    expect(snow()).not.toBeNull();
    act(() => vi.advanceTimersByTime(1));
    expect(snow()).toBeNull();
  });

  it("does not snow at startup when a Christmas theme is already saved", () => {
    localStorage.setItem("automatic.theme", "christmas");
    render(<Snowfall />);
    expect(snow()).toBeNull();
  });

  it("does not snow when moving between the two Christmas themes", () => {
    localStorage.setItem("automatic.theme", "christmas");
    render(<Snowfall />);
    act(() => setStoredTheme("christmas-light"));
    expect(snow()).toBeNull();
  });

  it("stops snowing when the user leaves the Christmas themes", () => {
    localStorage.setItem("automatic.theme", "system");
    render(<Snowfall />);
    act(() => setStoredTheme("christmas-light"));
    expect(snow()).not.toBeNull();
    act(() => setStoredTheme("coral"));
    expect(snow()).toBeNull();
  });

  it("does not snow when the OS asks for reduced motion", () => {
    setReducedMotion(true);
    localStorage.setItem("automatic.theme", "dark");
    render(<Snowfall />);
    act(() => setStoredTheme("christmas"));
    expect(snow()).toBeNull();
  });
});
