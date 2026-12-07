import { describe, it, expect } from "vitest";
import { buildCommandContent, parseCommandContent } from "./commandDocument";

describe("command document", () => {
  const descriptions = [
    "two: lines\nhere",
    "  padded  ",
    "- item",
    "> quote",
    "[x]",
    "C:\\path \\n literal",
    "#1",
    "See https://example.com/docs#frag and # more",
    `He said "hi" and 'bye'`,
  ];

  it.each(descriptions)("round-trips %j", (description) => {
    const parsed = parseCommandContent(buildCommandContent(description, "Do the thing.\n"));
    expect(parsed).toEqual({ description, body: "Do the thing.\n" });
  });

  it("reads existing unquoted and quoted descriptions", () => {
    expect(parseCommandContent("---\ndescription: Review the diff\n---\n\nBody").description).toBe("Review the diff");
    expect(parseCommandContent('---\ndescription: "Old: quoted"\n---\n\nBody').description).toBe("Old: quoted");
  });

  it("returns the whole content as body without frontmatter", () => {
    expect(parseCommandContent("Just a prompt")).toEqual({ description: "", body: "Just a prompt" });
  });
});
