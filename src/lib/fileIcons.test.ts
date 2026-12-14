import { describe, expect, it } from "vitest";
import { BUNDLED_ICON_MANIFEST, parseIconManifest, resolveFileIcon } from "./fileIcons";

const icon = (name: string, variant: "dark" | "light" = "dark") => resolveFileIcon(name, variant, BUNDLED_ICON_MANIFEST);

describe("resolveFileIcon", () => {
  it.each([
    ["index.ts", "typescript"],
    ["App.tsx", "react_ts"],
    ["foo.test.ts", "test-ts"],
    ["package.json", "nodejs"],
    ["Dockerfile", "docker"],
    ["Cargo.toml", "toml"],
    ["src/main.rs", "rust"],
    ["README.md", "readme"],
    ["notes.md", "markdown"],
    ["data.qqq", "file"],
  ])("gives %s the %s icon", (name, expected) => {
    expect(icon(name)).toBe(expected);
  });

  it("prefers the light variant on light themes", () => {
    expect(icon("Cargo.toml", "light")).toBe("toml_light");
    expect(icon("index.ts", "light")).toBe("typescript");
  });

  it("falls back to the language id table", () => {
    const manifest = parseIconManifest({
      file: "file",
      fileExtensions: {},
      fileNames: {},
      iconDefinitions: { file: { iconPath: "./../icons/file.svg" }, ts: { iconPath: "./../icons/ts.svg" } },
      languageIds: { typescript: "ts" },
      light: { fileExtensions: {}, fileNames: {}, languageIds: {} },
    });
    expect(resolveFileIcon("a.ts", "dark", manifest)).toBe("ts");
    expect(resolveFileIcon("a.rs", "dark", manifest)).toBe("file");
  });

  it("does not read inherited object keys as file names", () => {
    expect(icon("constructor")).toBe("file");
  });

  it("names a bundled SVG for every icon it resolves", () => {
    expect(BUNDLED_ICON_MANIFEST.iconFiles.get(icon("App.tsx"))).toBe("react_ts.svg");
  });

  it("rejects a manifest with an unexpected shape", () => {
    expect(() =>
      parseIconManifest({
        file: "file",
        fileExtensions: { ts: 1 },
        fileNames: {},
        iconDefinitions: { file: { iconPath: "./../icons/file.svg" } },
        languageIds: {},
        light: { fileExtensions: {}, fileNames: {}, languageIds: {} },
      }),
    ).toThrow(/fileExtensions\.ts/);
  });
});
