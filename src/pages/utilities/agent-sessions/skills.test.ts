/**
 * The Skills list in a session: which skills a project has, and the
 * message that runs one with each agent.
 */
import { describe, it, expect } from "vitest";
import { parseProjectSkillFields, sessionSkillList, skillInvocation } from "./skills";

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
    ]);
    expect(list).toEqual([
      { name: "alpha", description: "First" },
      { name: "gone", description: null },
      { name: "Zeta", description: null },
    ]);
  });

  it("leaves out names that cannot be run", () => {
    const list = sessionSkillList({ skills: ["ok", "has space", "tab\tname"], customSkills: [] }, []);
    expect(list.map((s) => s.name)).toEqual(["ok"]);
  });

  it("reads a custom skill's description from its frontmatter, over the library's", () => {
    const content = "---\nname: mine\ndescription: From the project\n---\n\nBody";
    const list = sessionSkillList({ skills: ["mine"], customSkills: [{ name: "mine", content }] }, [
      { name: "mine", description: "From the library" },
    ]);
    expect(list).toEqual([{ name: "mine", description: "From the project" }]);
  });
});
