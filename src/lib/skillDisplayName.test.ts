import { describe, it, expect } from "vitest";
import { skillDisplayName } from "./skillDisplayName";

describe("skillDisplayName", () => {
  it("reads the frontmatter name", () => {
    const content = "---\nname: Next linear task\ndescription: Pick up work\n---\n\nBody";
    expect(skillDisplayName(content, "linear-next-task")).toBe("Next linear task");
  });

  it("strips matching quotes", () => {
    expect(skillDisplayName('---\nname: "Code Review"\n---\n', "code-review")).toBe("Code Review");
    expect(skillDisplayName("---\nname: 'Code Review'\n---\n", "code-review")).toBe("Code Review");
  });

  it("handles CRLF line endings", () => {
    expect(skillDisplayName("---\r\nname: Deploy\r\n---\r\nBody", "deploy-app")).toBe("Deploy");
  });

  it("returns undefined when the name equals the machine name", () => {
    expect(skillDisplayName("---\nname: bounce-release\n---\n", "bounce-release")).toBeUndefined();
  });

  it("returns undefined without frontmatter or a name field", () => {
    expect(skillDisplayName("", "x")).toBeUndefined();
    expect(skillDisplayName("# Heading\nname: Not frontmatter", "x")).toBeUndefined();
    expect(skillDisplayName("---\ndescription: d\n---\n", "x")).toBeUndefined();
    expect(skillDisplayName("---\nname:\n---\n", "x")).toBeUndefined();
  });

  it("ignores keys that only start with name", () => {
    expect(skillDisplayName("---\nnamespace: foo\n---\n", "x")).toBeUndefined();
  });
});
