import { describe, expect, it } from "vitest";
import { groupScripts, scriptInstruction, type ScriptEntry } from "./types";

const script = (over: Partial<ScriptEntry>): ScriptEntry => ({
  origin: "found",
  id: null,
  name: "check",
  command: "make check",
  detail: null,
  file: "Makefile",
  subdirectory: "",
  folder: "/work/a",
  ...over,
});

describe("groupScripts", () => {
  it("keeps list order, with one group per source", () => {
    const groups = groupScripts([
      script({ origin: "saved", id: "1", file: null }),
      script({ name: "dev", file: "package.json" }),
      script({ name: "a" }),
      script({ name: "b" }),
    ]);
    expect(groups.map((g) => [g.title, g.scripts.length])).toEqual([["Saved", 1], ["package.json", 1], ["Makefile", 2]]);
  });
});

describe("scriptInstruction", () => {
  it("names the command, and the folder when it is not the project's", () => {
    expect(scriptInstruction(script({}))).toBe("Run `make check` and tell me the result.");
    expect(scriptInstruction(script({ subdirectory: "apps/web" }))).toBe("Run `make check` in apps/web and tell me the result.");
  });
});
