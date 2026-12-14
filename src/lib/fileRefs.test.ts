import { describe, expect, it } from "vitest";
import { isExactFileName, isKnownFileName } from "./fileIcons";
import { lineLabel, parseCodeSpanFileRef, parseFileLinkTarget, parseFileRef } from "./fileRefs";

const parse = (text: string) => parseFileRef(text, isKnownFileName);

describe("parseFileRef", () => {
  it("reads a bare path", () => {
    expect(parse("src/App.tsx")).toEqual({ path: "src/App.tsx", name: "App.tsx" });
    expect(parse("README.md")).toEqual({ path: "README.md", name: "README.md" });
  });

  it("reads a line after a colon, ignoring the column", () => {
    expect(parse("src/App.tsx:42")).toEqual({ path: "src/App.tsx", name: "App.tsx", line: 42 });
    expect(parse("src/App.tsx:42:7")).toEqual({ path: "src/App.tsx", name: "App.tsx", line: 42 });
  });

  it("reads a line range after a colon", () => {
    expect(parse("src/lib.rs:42-50")).toEqual({ path: "src/lib.rs", name: "lib.rs", line: 42, endLine: 50 });
  });

  it("reads GitHub-style line anchors", () => {
    expect(parse("src/App.tsx#L42")).toEqual({ path: "src/App.tsx", name: "App.tsx", line: 42 });
    expect(parse("src/App.tsx#L42-L50")).toEqual({ path: "src/App.tsx", name: "App.tsx", line: 42, endLine: 50 });
  });

  it("accepts known file names without an extension", () => {
    expect(parse("Dockerfile")).toEqual({ path: "Dockerfile", name: "Dockerfile" });
    expect(parse("build/Makefile:3")).toEqual({ path: "build/Makefile", name: "Makefile", line: 3 });
  });

  it("accepts absolute and Windows paths", () => {
    expect(parse("/Users/me/app/src/main.rs")?.name).toBe("main.rs");
    expect(parse("C:\\work\\app\\main.rs:9")).toEqual({ path: "C:\\work\\app\\main.rs", name: "main.rs", line: 9 });
  });

  it.each([
    ["empty", ""],
    ["http", "http://example.com/a.ts"],
    ["https", "https://example.com/a.ts"],
    ["mailto", "mailto:me@example.com"],
    ["file", "file:///Users/me/a.ts"],
    ["javascript", "javascript:alert(1)"],
    ["a scheme on a known extension", "data:a.ts"],
    ["protocol-relative", "//example.com/a.ts"],
    ["whitespace", "src/my file.ts"],
    ["a command", "npm test"],
    ["a version", "1.2.0"],
    ["a tagged version", "v2.0"],
    ["an abbreviation", "e.g."],
    ["a call", "foo.bar()"],
    ["a property", "obj.method"],
    ["dotted words with an unknown extension", "a.b.qqq"],
    ["a plain word", "Makefiles"],
    ["a folder", "src/components/"],
    ["an anchor", "#section"],
    ["a digits-only extension", "notes.60"],
    ["line zero", "src/a.ts:0"],
    ["a backwards range", "src/a.ts:50-42"],
  ])("rejects %s", (_label, text) => {
    expect(parse(text)).toBeNull();
  });
});

describe("parseFileRef length limits", () => {
  it("rejects a long dotted string quickly", () => {
    const text = "a.".repeat(50_000) + "ts";
    const started = performance.now();
    expect(parse(text)).toBeNull();
    expect(parseCodeSpanFileRef(text, isKnownFileName, isExactFileName)).toBeNull();
    expect(performance.now() - started).toBeLessThan(50);
  });

  it("rejects a last segment over 255 characters", () => {
    expect(parse(`src/${"x".repeat(253)}.ts`)).toBeNull();
    expect(parse(`src/${"x".repeat(252)}.ts`)?.name).toHaveLength(255);
  });

  it("rejects a path over 1,024 characters", () => {
    expect(parse(`${"d/".repeat(512)}a.ts`)).toBeNull();
  });
});

describe("parseCodeSpanFileRef", () => {
  const span = (text: string) => parseCodeSpanFileRef(text, isKnownFileName, isExactFileName);

  it.each([
    "study-overview.ts",
    "report-catalog.ts",
    "explore.tsx",
    "pepe-province-tables.json",
    "App.tsx",
    "main.rs",
    "package.json",
    "Cargo.toml",
    "README.md",
    "Dockerfile",
    ".env",
  ])("accepts the file name %s", (text) => {
    expect(span(text)?.name).toBe(text);
  });

  it.each([
    "console.log",
    "process.env",
    "obj.env",
    "res.json",
    "ctx.json",
    "item.key",
    "this.props",
    "self.data",
    "ctx.db",
    "a.b",
    "Next.js",
    "Node.js",
    "Vue.js",
    "React.js",
    "Express.js",
    "D3.js",
    "Three.js",
    "Nuxt.js",
    "Chart.js",
  ])("rejects the code %s", (text) => {
    expect(span(text)).toBeNull();
  });

  it("keeps the path rules for spans with a separator or a line", () => {
    expect(span("src/console.log")?.name).toBe("console.log");
    expect(span("process.env:3")).toEqual({ path: "process.env", name: "process.env", line: 3 });
  });
});

describe("parseFileLinkTarget", () => {
  it("decodes the target before reading it", () => {
    expect(parseFileLinkTarget("src/caf%C3%A9.ts#L3", isKnownFileName)).toEqual({ path: "src/café.ts", name: "café.ts", line: 3 });
  });

  it("rejects a target that does not decode", () => {
    expect(parseFileLinkTarget("src/a%E0%A4%A.ts", isKnownFileName)).toBeNull();
  });

  it("rejects an encoded space", () => {
    expect(parseFileLinkTarget("src/my%20file.ts", isKnownFileName)).toBeNull();
  });
});

describe("lineLabel", () => {
  it("names a line or a range", () => {
    expect(lineLabel({ path: "a.ts", name: "a.ts" })).toBeNull();
    expect(lineLabel({ path: "a.ts", name: "a.ts", line: 4 })).toBe("L4");
    expect(lineLabel({ path: "a.ts", name: "a.ts", line: 4, endLine: 9 })).toBe("L4-9");
  });
});
