import { describe, expect, it } from "vitest";
import { DEFAULT_SESSION_NAMING, parseSessionNaming } from "./sessionNamingSetting";

describe("parseSessionNaming", () => {
  it("is on with Claude Haiku when missing or null", () => {
    const on = { enabled: true, agent: "claude", plan: null, model: "haiku", effort: null };
    expect(parseSessionNaming(undefined)).toEqual(on);
    expect(parseSessionNaming(null)).toEqual(on);
    expect(parseSessionNaming({})).toEqual(on);
  });

  it("keeps a saved choice, and null as the CLI's own model", () => {
    const codex = { enabled: true, agent: "codex", plan: "0123456789abcdef0123456789abcdef", model: "gpt-5.5", effort: "low" };
    expect(parseSessionNaming(codex)).toEqual(codex);
    expect(parseSessionNaming({ agent: "claude", model: null }).model).toBeNull();
    expect(parseSessionNaming({ agent: "codex" }).model).toBeNull();
  });

  it.each([["claude"], [[]], [{ enabled: "yes" }], [{ agent: "cursor" }], [{ model: 5 }], [{ plan: 1 }]])("reads %j as off", (raw) => {
    expect(parseSessionNaming(raw)).toEqual({ ...DEFAULT_SESSION_NAMING, enabled: false });
  });
});
