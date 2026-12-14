import { describe, it, expect, afterEach } from "vitest";
import { isLightColour, themeFromTokens } from "./terminalTheme";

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
});
