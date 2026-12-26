/**
 * The Skills list in a session: which skills a project has, and the
 * message that runs one with each agent.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import {
  librarySkillList,
  librarySkillMessage,
  loadSessionSkills,
  parseProjectSkillFields,
  parseSkillRunBrief,
  sessionSkillList,
  skillInvocation,
  skillMessage,
} from "./skills";

describe("skillInvocation", () => {
  it("runs a skill with a slash for Claude and a dollar mention for Codex", () => {
    expect(skillInvocation("claude", "git-commit", "")).toBe("/git-commit");
    expect(skillInvocation("codex", "git-commit", "")).toBe("$git-commit");
  });

  it("refuses a name that would split the message", () => {
    expect(() => skillInvocation("claude", "a b", "")).toThrow("not a skill name");
    expect(() => skillInvocation("claude", "a\nb", "")).toThrow("not a skill name");
    expect(() => skillInvocation("codex", "", "")).toThrow("not a skill name");
  });

  it("sends the typed text after the name, trimmed", () => {
    expect(skillInvocation("claude", "release-prep", "  1.2.0 \n")).toBe("/release-prep 1.2.0");
    expect(skillInvocation("codex", "release-prep", "1.2.0")).toBe("$release-prep 1.2.0");
  });
});

describe("parseProjectSkillFields", () => {
  it("reads the skills and custom skills", () => {
    const raw = JSON.stringify({
      name: "p",
      skills: ["a", "b"],
      custom_skills: [{ name: "c", content: "body" }],
    });
    expect(parseProjectSkillFields(raw)).toEqual({
      skills: ["a", "b"],
      customSkills: [{ name: "c", content: "body" }],
    });
  });

  it("treats missing fields as no skills", () => {
    expect(parseProjectSkillFields('{"name":"p"}')).toEqual({ skills: [], customSkills: [] });
  });

  it("refuses JSON that is not a project", () => {
    expect(() => parseProjectSkillFields("[]")).toThrow("not a JSON object");
    expect(() => parseProjectSkillFields('{"skills":[1]}')).toThrow("not a list of names");
    expect(() => parseProjectSkillFields('{"custom_skills":[{"name":"x"}]}')).toThrow("no name or content");
  });
});

describe("sessionSkillList", () => {
  it("adds library descriptions and sorts by name", () => {
    const list = sessionSkillList({ skills: ["Zeta", "alpha", "gone"], customSkills: [] }, [
      { name: "alpha", description: "First" },
      { name: "Zeta", description: null },
    ], new Set(["gone"]));
    expect(list).toEqual([
      { name: "alpha", description: "First", missing: false },
      { name: "gone", description: null, missing: true },
      { name: "Zeta", description: null, missing: false },
    ]);
  });

  it("leaves out names that cannot be run", () => {
    const list = sessionSkillList({ skills: ["ok", "has space", "tab\tname"], customSkills: [] }, [], new Set());
    expect(list.map((s) => s.name)).toEqual(["ok"]);
  });

  it("reads a custom skill's description from its frontmatter, over the library's", () => {
    const content = "---\nname: mine\ndescription: From the project\n---\n\nBody";
    const list = sessionSkillList({ skills: ["mine"], customSkills: [{ name: "mine", content }] }, [
      { name: "mine", description: "From the library" },
    ], new Set());
    expect(list).toEqual([{ name: "mine", description: "From the project", missing: false }]);
  });
});

describe("librarySkillList", () => {
  it("lists library skills the project lacks, sorted by name", () => {
    const list = librarySkillList([{ name: "have", description: null, missing: false }], [
      { name: "zed", description: "Z" },
      { name: "have", description: "In the project" },
      { name: "Alpha", description: null },
      { name: "bad name", description: null },
    ]);
    expect(list).toEqual([
      { name: "Alpha", description: null, missing: false },
      { name: "zed", description: "Z", missing: false },
    ]);
  });
});

describe("loadSessionSkills", () => {
  beforeEach(() => resetInvokeMock());

  it("marks only the skills that Automatic cannot read and the project does not define", async () => {
    mockInvoke({
      read_project: JSON.stringify({
        skills: ["listed", "unlisted", "gone", "mine"],
        custom_skills: [{ name: "mine", content: "Body" }],
      }),
      get_skills: [{ name: "listed", description: null }],
      // `get_skills` can leave out a skill that can still be read.
      read_skill: (args: unknown) => ((args as { name: string }).name === "unlisted" ? "# Unlisted" : ""),
    });
    const { project } = await loadSessionSkills("app");
    expect(project.filter((s) => s.missing).map((s) => s.name)).toEqual(["gone"]);
  });

  it("still lists every skill when one cannot be read", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    mockInvoke({
      read_project: JSON.stringify({ skills: ["listed", "unlisted", "broken"] }),
      get_skills: [{ name: "listed", description: null }],
      read_skill: (args: unknown) =>
        (args as { name: string }).name === "broken" ? Promise.reject("permission denied") : "# Unlisted",
    });
    const { project } = await loadSessionSkills("app");
    expect(project.map((s) => [s.name, s.missing])).toEqual([
      ["broken", true],
      ["listed", false],
      ["unlisted", false],
    ]);
  });
});

describe("parseSkillRunBrief", () => {
  it("reads the reply and its scan result", () => {
    expect(parseSkillRunBrief({ name: "a", content: "x", dir: "/lib/a", blocked_reason: null })).toEqual({
      name: "a",
      content: "x",
      dir: "/lib/a",
      blockedReason: null,
    });
    expect(parseSkillRunBrief({ name: "a", content: "x", dir: "/d", blocked_reason: "no" }).blockedReason).toBe("no");
  });

  it("refuses a reply of another shape", () => {
    expect(() => parseSkillRunBrief(null)).toThrow("not an object");
    expect(() => parseSkillRunBrief({ name: "a", content: "x" })).toThrow("no name, text or folder");
    expect(() => parseSkillRunBrief({ name: "a", content: "x", dir: "/d", blocked_reason: 1 })).toThrow("not text");
  });
});

describe("librarySkillMessage", () => {
  const brief = {
    name: "debugging",
    content: "---\nname: debugging\ndescription: Find bugs\n---\n\n# Steps\nRead scripts/check.sh\n",
    dir: "/home/u/.automatic/library/skills/debugging",
    blockedReason: null,
  };

  it("sends the skill text without frontmatter, with its folder and the input", () => {
    const message = librarySkillMessage(brief, "  the login test fails \n");
    expect(message).toContain('Run the "debugging" skill from the Automatic library.');
    expect(message).toContain("The skill's folder is /home/u/.automatic/library/skills/debugging.");
    expect(message).toContain("Input: the login test fails");
    expect(message).toContain('<skill name="debugging">\n# Steps\nRead scripts/check.sh\n</skill>');
    expect(message).not.toContain("description: Find bugs");
  });

  it("says when no input was given", () => {
    expect(librarySkillMessage(brief, " ")).toContain("No input was given.");
  });
});

describe("skillMessage", () => {
  beforeEach(() => resetInvokeMock());

  it("runs a project skill by name", async () => {
    await expect(skillMessage("codex", { name: "git-commit", scope: "project" }, "x")).resolves.toBe("$git-commit x");
  });

  it("reads a library skill and sends its text", async () => {
    mockInvoke({
      get_skill_run_brief: { name: "lib", content: "Do it.", dir: "/lib/lib", blocked_reason: null },
    });
    const message = await skillMessage("claude", { name: "lib", scope: "library" }, "");
    expect(message).toContain('<skill name="lib">\nDo it.\n</skill>');
  });

  it("refuses a library skill the security scan blocks", async () => {
    mockInvoke({
      get_skill_run_brief: { name: "bad", content: "x", dir: "/lib/bad", blocked_reason: "Blocked unsafe skill 'bad'" },
    });
    await expect(skillMessage("claude", { name: "bad", scope: "library" }, "")).rejects.toThrow(
      "Blocked unsafe skill 'bad'",
    );
  });
});
