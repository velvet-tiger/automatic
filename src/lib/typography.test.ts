import { afterEach, describe, expect, it } from "vitest";
import { act, renderHook } from "@testing-library/react";
import {
  INTERFACE_FONTS,
  MONOSPACE_FONTS,
  applyStoredFonts,
  getFont,
  resolveFont,
  setFont,
  useFont,
} from "./typography";

const rootVar = (name: string) => document.documentElement.style.getPropertyValue(name);

afterEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("style");
});

describe("resolveFont", () => {
  it("returns the default for a missing or unknown id", () => {
    expect(resolveFont("interface", null)).toBe(INTERFACE_FONTS[0]);
    expect(resolveFont("monospace", "comic-sans")).toBe(MONOSPACE_FONTS[0]);
  });

  it("finds a known id", () => {
    expect(resolveFont("monospace", "menlo").label).toBe("Menlo");
  });
});

describe("font lists", () => {
  it("ends every stack with a generic family so missing fonts fall back", () => {
    for (const f of INTERFACE_FONTS) expect(f.stack).toMatch(/sans-serif$/);
    for (const f of MONOSPACE_FONTS) expect(f.stack).toMatch(/monospace$/);
  });

  it("falls back to the bundled copy of each shipped font", () => {
    for (const name of ["JetBrains Mono", "Fira Code", "Cascadia Code"]) {
      const font = MONOSPACE_FONTS.find((f) => f.label === name);
      expect(font?.stack).toContain(`"${name}", "${name} Variable",`);
    }
  });

  it("has unique ids", () => {
    for (const list of [INTERFACE_FONTS, MONOSPACE_FONTS]) {
      expect(new Set(list.map((f) => f.id)).size).toBe(list.length);
    }
  });
});

describe("setFont", () => {
  it("stores the choice and sets the CSS variable", () => {
    setFont("monospace", "fira-code");
    expect(getFont("monospace").id).toBe("fira-code");
    expect(rootVar("--font-mono")).toContain('"Fira Code"');
    expect(rootVar("--font-sans")).toBe("");
  });

  it("stores the default for an unknown id", () => {
    setFont("interface", "not-a-font");
    expect(localStorage.getItem("automatic.font_interface")).toBe("inter");
  });
});

describe("applyStoredFonts", () => {
  it("applies stored fonts and defaults for bad values", () => {
    localStorage.setItem("automatic.font_interface", "sf-pro");
    localStorage.setItem("automatic.font_monospace", "garbage");
    applyStoredFonts();
    expect(rootVar("--font-sans")).toContain("-apple-system");
    expect(rootVar("--font-mono")).toBe(MONOSPACE_FONTS[0]!.stack);
  });
});

describe("useFont", () => {
  it("updates when the font changes", () => {
    const { result } = renderHook(() => useFont("interface"));
    expect(result.current.id).toBe("inter");
    act(() => setFont("interface", "system"));
    expect(result.current.id).toBe("system");
  });
});
