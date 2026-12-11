import { describe, expect, it } from "vitest";
import { highlightTokens, resolveLanguage } from "./codeHighlighter";

describe("resolveLanguage", () => {
  it("maps fence labels to loaded grammars", () => {
    expect(resolveLanguage("ts")).toBe("ts");
    expect(resolveLanguage("TypeScript")).toBe("typescript");
    expect(resolveLanguage("zsh")).toBe("bash");
    expect(resolveLanguage("rs")).toBe("rs");
  });

  it("returns null for an empty or unknown label", () => {
    expect(resolveLanguage("")).toBeNull();
    expect(resolveLanguage("cobol")).toBeNull();
  });
});

describe("highlightTokens", () => {
  it("colours keywords and strings with theme variables", () => {
    const lines = highlightTokens('const name = "x";', "ts")!;
    const byText = new Map(lines[0]!.map((t) => [t.content.trim(), t.color]));

    expect(byText.get("const")).toBe("var(--shiki-token-keyword)");
    expect(byText.get("\"x\"")).toBe("var(--shiki-token-string-expression)");
  });

  it("keeps one array per line and the full text", () => {
    const code = "fn main() {\n    println!(\"hi\");\n}";
    const lines = highlightTokens(code, "rust")!;

    expect(lines).toHaveLength(3);
    expect(lines.map((l) => l.map((t) => t.content).join("")).join("\n")).toBe(code);
  });

  it("returns null for an unknown language", () => {
    expect(highlightTokens("anything", "cobol")).toBeNull();
  });
});
