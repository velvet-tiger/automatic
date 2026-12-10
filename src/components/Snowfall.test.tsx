import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setStoredTheme } from "../lib/theme";
import { Snowfall, SnowButton, SNOWFALL_DURATION_MS } from "./Snowfall";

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

describe("SnowButton", () => {
  const button = () => screen.queryByRole("button", { name: "Let it snow" });

  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
    setReducedMotion(false);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("is hidden outside the Christmas themes", () => {
    localStorage.setItem("automatic.theme", "dark");
    render(<SnowButton />);
    expect(button()).toBeNull();
  });

  it("shows in both Christmas themes and hides when the user leaves them", () => {
    localStorage.setItem("automatic.theme", "christmas");
    render(<SnowButton />);
    expect(button()).not.toBeNull();
    act(() => setStoredTheme("christmas-light"));
    expect(button()).not.toBeNull();
    act(() => setStoredTheme("coral"));
    expect(button()).toBeNull();
  });

  it("starts the snow when clicked", () => {
    localStorage.setItem("automatic.theme", "christmas");
    render(<><Snowfall /><SnowButton /></>);
    expect(snow()).toBeNull();
    fireEvent.click(button()!);
    expect(snow()).not.toBeNull();
    act(() => vi.advanceTimersByTime(SNOWFALL_DURATION_MS));
    expect(snow()).toBeNull();
  });

  it("restarts the ten seconds when clicked during snow", () => {
    localStorage.setItem("automatic.theme", "christmas-light");
    render(<><Snowfall /><SnowButton /></>);
    fireEvent.click(button()!);
    act(() => vi.advanceTimersByTime(SNOWFALL_DURATION_MS - 1000));
    fireEvent.click(button()!);
    act(() => vi.advanceTimersByTime(SNOWFALL_DURATION_MS - 1));
    expect(snow()).not.toBeNull();
    act(() => vi.advanceTimersByTime(1));
    expect(snow()).toBeNull();
  });

  it("snows on a click even when the OS asks for reduced motion", () => {
    setReducedMotion(true);
    localStorage.setItem("automatic.theme", "christmas");
    render(<><Snowfall /><SnowButton /></>);
    fireEvent.click(button()!);
    expect(snow()).not.toBeNull();
  });
});
