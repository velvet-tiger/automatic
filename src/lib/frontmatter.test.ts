import { describe, it, expect } from "vitest";
import { buildFrontmatter, parseFrontmatter } from "./frontmatter";

describe("parseFrontmatter", () => {
  it("reads fields and the body", () => {
    const { meta, body } = parseFrontmatter("---\nname: Deploy\ndescription: Ship it\n---\n\n# Body\n");
    expect(meta).toEqual({ name: "Deploy", description: "Ship it" });
    expect(body).toBe("# Body\n");
  });

  it("returns the content as body when there is no frontmatter", () => {
    expect(parseFrontmatter("# Just a heading")).toEqual({ meta: {}, body: "# Just a heading" });
  });

  it("handles CRLF line endings", () => {
    expect(parseFrontmatter("---\r\nname: Deploy\r\n---\r\nBody").meta.name).toBe("Deploy");
  });

  it("strips only matching quotes", () => {
    expect(parseFrontmatter('---\nname: "Code Review"\n---\n').meta.name).toBe("Code Review");
    expect(parseFrontmatter("---\nname: 'Code Review'\n---\n").meta.name).toBe("Code Review");
    expect(parseFrontmatter("---\nname: it's done'\n---\n").meta.name).toBe("it's done'");
    expect(parseFrontmatter('---\nname: "unclosed\n---\n').meta.name).toBe('"unclosed');
  });

  it("unescapes quoted values", () => {
    expect(parseFrontmatter('---\ndescription: "Say \\"hi\\": now \\\\ later"\n---\n').meta.description)
      .toBe('Say "hi": now \\ later');
    expect(parseFrontmatter("---\nname: 'it''s'\n---\n").meta.name).toBe("it's");
  });

  it("drops a trailing comment", () => {
    expect(parseFrontmatter("---\nname: Deploy # the release skill\n---\n").meta.name).toBe("Deploy");
    expect(parseFrontmatter('---\nname: "Deploy # kept" # dropped\n---\n').meta.name).toBe("Deploy # kept");
    expect(parseFrontmatter("---\nname: C#\n---\n").meta.name).toBe("C#");
  });

  it("folds a `>` block scalar into one line", () => {
    const { meta } = parseFrontmatter("---\nname: >\n  Next linear\n  task\ndescription: d\n---\n");
    expect(meta.name).toBe("Next linear task");
    expect(meta.description).toBe("d");
  });

  it("keeps newlines in a `|` block scalar", () => {
    expect(parseFrontmatter("---\ndescription: |\n  line one\n  line two\n---\n").meta.description).toBe("line one\nline two");
  });
});

describe("buildFrontmatter", () => {
  const cases: [string, string][] = [
    ["multi-line with a colon", "two: lines\nhere"],
    ["CRLF line breaks", "one\r\ntwo"],
    ["leading and trailing spaces", "  padded  "],
    ["a list marker", "- item"],
    ["a block quote marker", "> quote"],
    ["a flow sequence", "[x]"],
    ["backslashes", "C:\\path\\to\\file \\n not a newline"],
    ["a leading hash", "#1"],
    ["a URL with a fragment", "See https://example.com/docs#frag and # more"],
    ["quotes", `He said "hi" and 'bye'`],
    ["an empty description", ""],
  ];

  it.each(cases)("round-trips %s", (_label, description) => {
    const { meta, body } = parseFrontmatter(buildFrontmatter("my-skill", description) + "\nBody");
    expect(meta.name).toBe("my-skill");
    expect(meta.description).toBe(description);
    expect(body).toBe("Body");
  });

  it("keeps saving the same text on repeated saves", () => {
    let description = 'two: lines\nwith "quotes"';
    for (let i = 0; i < 3; i++) {
      description = parseFrontmatter(buildFrontmatter("s", description)).meta.description ?? "";
    }
    expect(description).toBe('two: lines\nwith "quotes"');
  });
});

describe("parseFrontmatter with existing unquoted descriptions", () => {
  it("reads them as before", () => {
    expect(parseFrontmatter("---\nname: s\ndescription: Use when deploying the app\n---\n").meta.description)
      .toBe("Use when deploying the app");
    expect(parseFrontmatter('---\nname: s\ndescription: "Old: quoted"\n---\n').meta.description).toBe("Old: quoted");
  });
});
