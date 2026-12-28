import { describe, it, expect } from "vitest";
import {
  conflictingExtraKeys,
  duplicateSubagentIdentity,
  extraFrontmatterNotes,
  parseSubagent,
  serializeSubagent,
  subagentMachineName,
  withSubagentName,
  type SubagentDocument,
} from "./subagentDocument";

const CLAUDE_AGENT = `---
name: code-reviewer
description: Reviews code for quality. Use PROACTIVELY after code changes.
tools: Read, Glob, Grep, Bash
model: sonnet
color: yellow
---

You are a code reviewer.
`;

const WITH_EXTRAS = `---
# managed by hand
name: "planner"
permissionMode: plan
description: |
  Plans work.
  Never edits files.
hooks:
  PreToolUse:
    - matcher: Bash
      command: ./check.sh
tools:
  - Read
  - Grep
maxTurns: 12
---
Plan first.
`;

function edit(doc: SubagentDocument, patch: Partial<SubagentDocument["fields"]>): SubagentDocument {
  return { ...doc, fields: { ...doc.fields, ...patch } };
}

describe("parseSubagent", () => {
  it("splits known keys into fields and keeps the body", () => {
    const doc = parseSubagent(CLAUDE_AGENT);
    expect(doc.fields).toEqual({
      name: "code-reviewer",
      description: "Reviews code for quality. Use PROACTIVELY after code changes.",
      tools: "Read, Glob, Grep, Bash",
      model: "sonnet",
      effort: "",
      color: "yellow",
    });
    expect(doc.extraFrontmatter).toBe("");
    expect(doc.body).toBe("\nYou are a code reviewer.\n");
  });

  it("decodes quoted, block, and list values and keeps other keys as extra", () => {
    const doc = parseSubagent(WITH_EXTRAS);
    expect(doc.fields.name).toBe("planner");
    expect(doc.fields.description).toBe("Plans work.\nNever edits files.");
    expect(doc.fields.tools).toBe("Read, Grep");
    expect(doc.fields.model).toBe("");
    expect(doc.extraFrontmatter).toBe(
      [
        "# managed by hand",
        "permissionMode: plan",
        "hooks:",
        "  PreToolUse:",
        "    - matcher: Bash",
        "      command: ./check.sh",
        "maxTurns: 12",
      ].join("\n"),
    );
    expect(doc.body).toBe("Plan first.\n");
  });

  it("treats content without front matter as all body", () => {
    const doc = parseSubagent("Just a prompt.\n");
    expect(doc.fields.name).toBe("");
    expect(doc.body).toBe("Just a prompt.\n");
  });

  it("keeps a field key with a nested value as extra", () => {
    const doc = parseSubagent("---\nname: a\nmodel:\n  id: x\n---\nbody");
    expect(doc.fields.model).toBe("");
    expect(doc.extraFrontmatter).toBe("model:\n  id: x");
  });
});

describe("serializeSubagent round trip", () => {
  const samples: Record<string, string> = {
    claude: CLAUDE_AGENT,
    extras: WITH_EXTRAS,
    crlf: "---\r\nname: a\r\ndescription: b\r\nfoo: bar\r\n---\r\nbody\r\n",
    noFrontmatter: "No front matter here.\n",
    emptyBody: "---\nname: a\n---",
    duplicateKey: "---\nname: a\nname: b\n---\nbody\n",
    blankLines: "---\nname: a\n\ndescription: b\n\n---\n\nbody",
  };

  for (const [label, content] of Object.entries(samples)) {
    it(`returns ${label} unchanged when nothing is edited`, () => {
      expect(serializeSubagent(parseSubagent(content))).toBe(content);
    });
  }

  it("rewrites only the edited field and keeps everything else verbatim", () => {
    const doc = edit(parseSubagent(WITH_EXTRAS), { name: "Planner v2" });
    expect(serializeSubagent(doc)).toBe(WITH_EXTRAS.replace('name: "planner"', "name: Planner v2"));
  });

  it("adds a newly filled field after the existing keys", () => {
    const doc = edit(parseSubagent(WITH_EXTRAS), { model: "opus" });
    expect(serializeSubagent(doc)).toBe(WITH_EXTRAS.replace("maxTurns: 12\n", "maxTurns: 12\nmodel: opus\n"));
  });

  it("removes a field that is cleared", () => {
    const doc = edit(parseSubagent(CLAUDE_AGENT), { color: "" });
    expect(serializeSubagent(doc)).toBe(CLAUDE_AGENT.replace("color: yellow\n", ""));
  });

  it("quotes values YAML would misread", () => {
    const doc = edit(parseSubagent(CLAUDE_AGENT), {
      description: 'Use when: "reviewing"\nsecond line',
      model: "true",
    });
    const out = serializeSubagent(doc);
    expect(out).toContain('description: "Use when: \\"reviewing\\"\\nsecond line"\n');
    expect(out).toContain('model: "true"\n');
    expect(parseSubagent(out).fields.description).toBe('Use when: "reviewing"\nsecond line');
  });

  it("appends edited extra front matter after the fields", () => {
    const doc = { ...parseSubagent(CLAUDE_AGENT), extraFrontmatter: "permissionMode: plan\n" };
    expect(serializeSubagent(doc)).toBe(CLAUDE_AGENT.replace("color: yellow\n", "color: yellow\npermissionMode: plan\n"));
  });

  it("builds front matter for a file that had none", () => {
    const doc = edit(parseSubagent("Prompt.\n"), { name: "helper", description: "Helps." });
    expect(serializeSubagent(doc)).toBe("---\nname: helper\ndescription: Helps.\n---\nPrompt.\n");
  });

  it("adds a line break before a new body when the file ended at the closing line", () => {
    const doc = { ...parseSubagent("---\nname: a\n---"), body: "Hello" };
    expect(serializeSubagent(doc)).toBe("---\nname: a\n---\nHello");
  });
});

describe("effort", () => {
  const WITH_EFFORT = CLAUDE_AGENT.replace("model: sonnet\n", "model: sonnet\neffort: 'high' # thorough\n");

  it("is a field, not an extra setting", () => {
    const doc = parseSubagent(CLAUDE_AGENT.replace("model: sonnet\n", "model: sonnet\neffort: xhigh\n"));
    expect(doc.fields.effort).toBe("xhigh");
    expect(doc.extraFrontmatter).toBe("");
  });

  it("is kept byte for byte when another field changes", () => {
    expect(serializeSubagent(parseSubagent(WITH_EFFORT))).toBe(WITH_EFFORT);
    expect(serializeSubagent(edit(parseSubagent(WITH_EFFORT), { color: "red" })))
      .toBe(WITH_EFFORT.replace("color: yellow", "color: red"));
  });

  it("is added, changed and removed", () => {
    const added = serializeSubagent(edit(parseSubagent(CLAUDE_AGENT), { effort: "max" }));
    expect(added).toBe(CLAUDE_AGENT.replace("color: yellow\n", "color: yellow\neffort: max\n"));
    expect(serializeSubagent(edit(parseSubagent(added), { effort: "low" }))).toBe(added.replace("max", "low"));
    expect(serializeSubagent(edit(parseSubagent(added), { effort: "" }))).toBe(CLAUDE_AGENT);
  });
});

describe("extraFrontmatterNotes", () => {
  it("says context and agent belong in skills", () => {
    expect(extraFrontmatterNotes("context: fork")).toEqual([
      "context works in skills, not in sub-agents. A sub-agent already runs in its own context.",
    ]);
    expect(extraFrontmatterNotes("context: fork\nagent: Explore")).toEqual([
      "context and agent work in skills, not in sub-agents. A sub-agent already runs in its own context.",
    ]);
  });

  it("groups the keys Claude Code ignores into one sentence", () => {
    expect(extraFrontmatterNotes("priority: high")).toEqual(["Claude Code ignores priority."]);
    expect(extraFrontmatterNotes("priority: 1\ntriggers:\n  - a\nversion: 2\nversion: 3")).toEqual([
      "Claude Code ignores priority, triggers and version.",
    ]);
  });

  it("is silent on keys that Claude Code, Automatic or another tool reads", () => {
    expect(extraFrontmatterNotes(parseSubagent(WITH_EXTRAS).extraFrontmatter)).toEqual([]);
    expect(extraFrontmatterNotes(
      "author: OpenAI\nsource: codex\nmodelReasoningEffort: high\nextensions: true\nmax_turns: 5\nreadonly: true",
    )).toEqual([]);
  });

  it("does not read nested keys, comments or odd names", () => {
    expect(extraFrontmatterNotes("")).toEqual([]);
    expect(extraFrontmatterNotes("# context: fork\nhooks:\n  context: fork\n")).toEqual([]);
    expect(extraFrontmatterNotes("constructor: x")).toEqual(["Claude Code ignores constructor."]);
  });

  it("warns that another spelling of a tool limit limits nothing in Claude Code", () => {
    expect(extraFrontmatterNotes("allowed-tools: Read")).toEqual([
      "Claude Code ignores allowed-tools, so it does not limit this agent's tools. Use tools instead.",
    ]);
    for (const key of ["allowed_tools", "allowedTools", "Tools"]) {
      expect(extraFrontmatterNotes(`${key}: Read`)).toEqual([
        `Claude Code ignores ${key}, so it does not limit this agent's tools. Use tools instead.`,
      ]);
    }
    for (const key of ["disallowed_tools", "deniedTools", "denyTools", "excludeTools", "excluded-tools"]) {
      expect(extraFrontmatterNotes(`${key}: Bash`)).toEqual([
        `Claude Code ignores ${key}, so it does not limit this agent's tools. Use disallowedTools instead.`,
      ]);
    }
    expect(extraFrontmatterNotes("disallowedTools: Bash")).toEqual([]);
    expect(extraFrontmatterNotes("disallowed-tools: Bash\npriority: high")).toEqual([
      "Claude Code ignores disallowed-tools, so it does not limit this agent's tools. Use disallowedTools instead.",
      "Claude Code ignores priority.",
    ]);
  });
});

describe("conflictingExtraKeys", () => {
  it("reports field keys that also appear in the extra front matter", () => {
    const doc = { ...parseSubagent(CLAUDE_AGENT), extraFrontmatter: "model: opus\nhooks: {}" };
    expect(conflictingExtraKeys(doc)).toEqual(["model"]);
  });

  it("ignores a field key in extra when the field itself is empty", () => {
    const doc = parseSubagent("---\nname: a\nmodel:\n  id: x\n---\n");
    expect(conflictingExtraKeys(doc)).toEqual([]);
  });
});

describe("subagentMachineName", () => {
  it("slugifies a display name", () => {
    expect(subagentMachineName("Code Reviewer!")).toBe("code-reviewer");
  });

  it("starts with a letter", () => {
    expect(subagentMachineName("42 things")).toBe("agent-42-things");
    expect(subagentMachineName("   ")).toBe("agent");
  });

  it("keeps an automatic- prefix, which does not mark an agent as bundled", () => {
    expect(subagentMachineName("Automatic Reviewer")).toBe("automatic-reviewer");
  });

  it("never claims the Codex read-only pattern", () => {
    expect(subagentMachineName("Codex Helper OpenAI")).toBe("codex-helper-openai-agent");
  });
});

describe("duplicateSubagentIdentity", () => {
  const existing = [
    { id: "automatic-code-reviewer", name: "code-reviewer" },
    { id: "planner", name: "planner" },
  ];

  it("adds -copy to the name and the machine name", () => {
    expect(duplicateSubagentIdentity({ id: "planner", name: "planner" }, existing))
      .toEqual({ id: "planner-copy", name: "planner-copy" });
  });

  it("copies a bundled agent under a new, unused machine name", () => {
    expect(duplicateSubagentIdentity(existing[0]!, existing))
      .toEqual({ id: "automatic-code-reviewer-copy", name: "code-reviewer-copy" });
  });

  it("counts up when a copy already exists", () => {
    const withCopies = [
      ...existing,
      { id: "planner-copy", name: "planner-copy" },
      { id: "planner-copy-2", name: "planner-copy-2" },
    ];
    expect(duplicateSubagentIdentity({ id: "planner", name: "planner" }, withCopies))
      .toEqual({ id: "planner-copy-3", name: "planner-copy-3" });
  });
});

describe("withSubagentName", () => {
  it("replaces only the name in the front matter", () => {
    expect(withSubagentName(CLAUDE_AGENT, "code-reviewer-copy"))
      .toBe(CLAUDE_AGENT.replace("name: code-reviewer\n", "name: code-reviewer-copy\n"));
  });
});
