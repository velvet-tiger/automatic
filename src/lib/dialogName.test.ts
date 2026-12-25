import { describe, expect, it } from "vitest";
import { dialogName } from "./dialogName";

describe("dialogName", () => {
  it.each([
    ["web app", "web app"],
    ["web\n\nNo project uses this account.", "web No project uses this account."],
    ["a\r\u0000b\u2028c\u2029d", "a b c d"],
    ["\u202Eevil\u202C \u2066x\u2069\u200B", "evil x"],
    ["\n\u200F", "(no name)"],
  ])("cleans %j", (name, shown) => expect(dialogName(name)).toBe(shown));

  it("shortens a long name without splitting a character", () => {
    expect([...dialogName("😀".repeat(200))]).toHaveLength(80);
    expect(dialogName("a".repeat(80))).toBe("a".repeat(80));
    expect(dialogName("a".repeat(81))).toBe(`${"a".repeat(79)}…`);
  });
});
