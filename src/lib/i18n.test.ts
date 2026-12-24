import { afterEach, describe, expect, it, vi } from "vitest";
import { initialLanguage, setLanguage, uiText } from "./i18n";
import chinese from "./zh-CN.json";

describe("desktop language", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    setLanguage("en");
    localStorage.removeItem("automatic.language");
  });

  it("uses the device language until a valid choice is saved", () => {
    const locale = vi.spyOn(navigator, "language", "get").mockReturnValue("zh-Hans-CN");
    localStorage.setItem("automatic.language", "unknown");
    expect(initialLanguage()).toBe("zh-CN");
    locale.mockReturnValue("fr-FR");
    expect(initialLanguage()).toBe("en");
    setLanguage("zh-CN");
    expect(initialLanguage()).toBe("zh-CN");
    expect(document.documentElement.lang).toBe("zh-CN");
    setLanguage("en");
    locale.mockReturnValue("zh-CN");
    expect(initialLanguage()).toBe("en");
  });

  it("keeps identifiers and unknown copy intact, even without storage", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("unavailable"); });
    setLanguage("zh-CN");
    expect(uiText("Select {0}", "Save $& {1}")).toBe("选择 Save $& {1}");
    expect(uiText("Missing {0}", "Save")).toBe("Missing Save");
    expect(uiText("constructor")).toBe("constructor");
  });

  it("preserves every substitution in the bundled catalog", () => {
    const fields = (s: string) => (s.match(/\{\d+\}/g) ?? []).sort().join();
    expect(Object.entries(chinese).filter(([key, value]) => fields(key) !== fields(value))).toEqual([]);
  });
});
