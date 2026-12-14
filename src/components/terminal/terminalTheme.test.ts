import { describe, it, expect, afterEach } from "vitest";
import type { ITheme } from "@xterm/xterm";
import { contrastRatio, DARK_ANSI, isLightColour, themeFromTokens } from "./terminalTheme";

describe("terminal theme", () => {
  afterEach(() => {
    document.documentElement.style.removeProperty("--bg-input");
  });

  it("tells light backgrounds from dark ones", () => {
    expect(isLightColour("#ffffff")).toBe(true);
    expect(isLightColour("rgb(245, 245, 245)")).toBe(true);
    expect(isLightColour("#2e2e34")).toBe(false);
    expect(isLightColour(undefined)).toBe(false);
  });

  it("uses dark ANSI whites on a light background, so they stay readable", () => {
    document.documentElement.style.setProperty("--bg-input", "#ffffff");
    const light = themeFromTokens();
    expect(light.background).toBe("#ffffff");
    expect(isLightColour(light.white)).toBe(false);
    expect(isLightColour(light.brightWhite)).toBe(false);
    expect(isLightColour(light.brightYellow)).toBe(false);

    document.documentElement.style.setProperty("--bg-input", "#2e2e34");
    const dark = themeFromTokens();
    expect(isLightColour(dark.white)).toBe(true);
    expect(isLightColour(dark.brightWhite)).toBe(true);
  });

  const ANSI_KEYS = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite",
  ] as const satisfies readonly (keyof ITheme)[];

  it.each(["#ffffff", "#f4f4f5", "#fafafa"])("keeps every ANSI colour readable (4.5:1) on the light background %s", (background) => {
    document.documentElement.style.setProperty("--bg-input", background);
    const theme = themeFromTokens();
    for (const key of ANSI_KEYS) {
      const colour = theme[key];
      if (typeof colour !== "string") throw new Error(`${key} is not set`);
      expect(contrastRatio(colour, background), `${key} ${colour} on ${background}`).toBeGreaterThanOrEqual(4.5);
    }
    // The selection must be visible against the background.
    expect(contrastRatio(String(theme.selectionBackground), background)).toBeGreaterThanOrEqual(1.4);
  });

  it("keeps the dark palette's own colours readable (3:1) on a dark background", () => {
    const background = "#2e2e34";
    for (const [key, colour] of Object.entries(DARK_ANSI)) {
      // Black is meant to sit close to a dark background.
      if (key === "black" || typeof colour !== "string") continue;
      expect(contrastRatio(colour, background), `${key} ${colour}`).toBeGreaterThanOrEqual(3);
    }
  });
});
