/**
 * `read_rule` returns `{ name, content }` as JSON. The Rules tab preview and
 * the token pill both need the body only, so both go through this parser.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../../../../test/tauriMock";
import { parseRuleContent, readRuleContent } from "./ruleContent";

describe("parseRuleContent", () => {
  it("returns the body, not the JSON wrapper", () => {
    const raw = JSON.stringify({ name: "Style guide", content: "Use short sentences." });
    expect(parseRuleContent(raw)).toBe("Use short sentences.");
  });

  it("keeps an empty body", () => {
    expect(parseRuleContent(JSON.stringify({ name: "Empty", content: "" }))).toBe("");
  });

  it("throws when content is missing or not a string", () => {
    expect(() => parseRuleContent(JSON.stringify({ name: "x" }))).toThrow("no content field");
    expect(() => parseRuleContent(JSON.stringify({ content: 3 }))).toThrow("no content field");
    expect(() => parseRuleContent("null")).toThrow("no content field");
  });

  it("throws on a value that is not JSON", () => {
    expect(() => parseRuleContent("# plain markdown")).toThrow();
  });
});

describe("readRuleContent", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      read_rule: JSON.stringify({ name: "Style guide", content: "Body text" }),
    });
  });

  it("reads the rule by machine name and returns its body", async () => {
    await expect(readRuleContent("style-guide")).resolves.toBe("Body text");
    expect(invokeMock).toHaveBeenCalledWith("read_rule", { machineName: "style-guide" });
  });
});
