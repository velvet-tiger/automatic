import { afterEach, describe, expect, it } from "vitest";
import {
  appendToMessage,
  attentionNotices,
  classifyDocs,
  attachedContexts,
  fitChipCount,
  fitChipCountWithMore,
  forgetFeatureChoice,
  noteFileName,
  loadoutCounts,
  logLinesBlock,
  memorySource,
  moreLabel,
  noticeSummary,
  splitDrift,
  afterSync,
  pickFeature,
  quoteText,
  resolveProjectDocPath,
  savedFeatureChoice,
  saveFeatureChoice,
  savedHiddenChips,
  saveHiddenChips,
  savedPinnedPanels,
  savedShowLabels,
  saveShowLabels,
  serverFailed,
  serversDot,
  suggestMemoryKey,
  toggleId,
} from "./contextRail";
import type { Project, ProjectNotice } from "../pages/workspace/projects/types";

afterEach(() => localStorage.clear());

describe("fitChipCount", () => {
  it("keeps chips in order until the next one would not fit beside the more button", () => {
    expect(fitChipCount([100, 100, 100], 260, 40, 4)).toBe(2);
    expect(fitChipCount([100, 100, 100], 400, 40, 4)).toBe(3);
    expect(fitChipCount([100], 120, 40, 4)).toBe(0);
  });

  it("keeps every chip while the row has no width yet", () => {
    expect(fitChipCount([100, 100], 0, 40, 4)).toBe(2);
  });

  it("labels the more button with the count it holds", () => {
    expect(moreLabel(0)).toBe("⋯");
    expect(moreLabel(3)).toBe("⋯ 3 more");
  });
});

describe("saved preferences", () => {
  it("round-trips hidden chips and never hides Sync health", () => {
    saveHiddenChips(["memory", "git"]);
    expect(savedHiddenChips()).toEqual(["memory", "git"]);
    localStorage.setItem("automatic.agentSessions.rail.hiddenChips", JSON.stringify(["sync", "notes", "bogus"]));
    expect(savedHiddenChips()).toEqual(["notes"]);
  });

  it("hides chip labels until the user turns them on", () => {
    expect(savedShowLabels()).toBe(false);
    saveShowLabels(true);
    expect(savedShowLabels()).toBe(true);
    saveShowLabels(false);
    expect(savedShowLabels()).toBe(false);
    localStorage.setItem("automatic.agentSessions.rail.showLabels", "yes");
    expect(savedShowLabels()).toBe(false);
  });

  it("reads broken storage as nothing pinned", () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", "{not json");
    expect(savedPinnedPanels()).toEqual([]);
  });

  it("remembers the feature per session, until the session is deleted", () => {
    saveFeatureChoice("s1", "f-1");
    expect(savedFeatureChoice("s1")).toBe("f-1");
    expect(savedFeatureChoice("s2")).toBeNull();
    forgetFeatureChoice("s1");
    expect(savedFeatureChoice("s1")).toBeNull();
  });

  it("fits every chip beside the bare more button, else counts against the wide one", () => {
    expect(fitChipCountWithMore([100, 100], 240, 20, 40, 4)).toBe(2);
    expect(fitChipCountWithMore([100, 100, 100], 260, 20, 40, 4)).toBe(2);
    expect(fitChipCountWithMore([100, 100, 100], 250, 20, 60, 4)).toBe(1);
  });

  it("names only a note directly in the notes folder", () => {
    expect(noteFileName("/work/app", ".automatic/docs/release.md")).toBe("release.md");
    expect(noteFileName("/work/app", ".automatic/docs/sub/x.md")).toBeNull();
    expect(noteFileName("/work/app", ".automatic/docs/../../x.md")).toBeNull();
    expect(noteFileName("/work/app", "docs/x.md")).toBeNull();
  });

  it("counts attached contexts without the pending ones", () => {
    const p = { contexts: ["a", "b"], pending_contexts: ["b"] } as Partial<Project> as Project;
    expect(attachedContexts(p)).toEqual(["a"]);
  });

  it("adds and removes ids", () => {
    expect(toggleId(["git"], "memory", true)).toEqual(["git", "memory"]);
    expect(toggleId(["git", "memory"], "git", false)).toEqual(["memory"]);
  });
});

describe("message text", () => {
  it("adds a paragraph to the message", () => {
    expect(appendToMessage("", "Hello")).toBe("Hello");
    expect(appendToMessage("First \n", "Second")).toBe("First\n\nSecond");
  });

  it("quotes selected text line by line", () => {
    expect(quoteText(" one\n\ntwo ")).toBe("> one\n>\n> two");
  });

  it("fences the last 50 log lines with a fence no line can close", () => {
    const lines = Array.from({ length: 60 }, (_, i) => `line ${i}`);
    const block = logLinesBlock("web", lines);
    expect(block).toContain("line 10\n");
    expect(block).not.toContain("line 9\n");
    expect(logLinesBlock("web", ["a ``` b"])).toBe('The dev server "web" logged this:\n\n````\na ``` b\n````');
  });
});

describe("memory", () => {
  it("suggests a hierarchical key from the first meaningful words", () => {
    expect(suggestMemoryKey("Drift must use discover_global_mcp_entry_names, not the other one.")).toBe(
      "learnings/drift-must-use-discover-global-mcp",
    );
    expect(suggestMemoryKey("!!!")).toBe("learnings/note");
  });

  it("names the session as the source", () => {
    expect(memorySource("abc")).toBe("agent-session:abc");
  });
});

describe("sync health", () => {
  const drift: ProjectNotice = {
    id: "drift",
    severity: "warning",
    count: 1,
    source: {
      kind: "drift",
      report: {
        drifted: true,
        agents: [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: "CLAUDE.md", reason: "modified" }] }],
        gitignore: { path: ".gitignore", reason: "modified" },
      },
    },
  };
  const silent: ProjectNotice = { id: "silent_mode", severity: "notice", count: 1, source: { kind: "silent_mode", directory: "/x" } };

  it("counts only notices that need the user", () => {
    expect(attentionNotices([drift, silent])).toEqual([drift]);
  });

  it("splits drift into files a sync rewrites and files that need a choice", () => {
    expect(
      splitDrift({
        drifted: true,
        agents: [
          {
            agent_id: "claude",
            agent_label: "Claude Code",
            files: [
              { path: ".mcp.json", reason: "modified" },
              { path: "CLAUDE.md", reason: "modified" },
              { path: "secret.md", reason: "unreadable" },
            ],
          },
        ],
        instruction_conflicts: [{ filename: "CLAUDE.md", agent_labels: [], disk_content: "", automatic_content: "" }],
        custom_conflicts: [{ kind: "rule", name: "r", path: ".claude/rules/r.md", disk_content: "", automatic_content: "" }],
      }),
    ).toEqual({ syncable: [".mcp.json"], needsChoice: ["secret.md", "CLAUDE.md", ".claude/rules/r.md"] });
  });

  it("says what a sync left behind", () => {
    const agents = (path: string) => [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path, reason: "modified" as const }] }];
    expect(afterSync({ report: { drifted: false, agents: [] }, error: null })).toBeNull();
    expect(afterSync({ report: { drifted: true, agents: agents(".mcp.json") }, error: null })).toEqual({
      tone: "warn",
      text: "The sync did not change .mcp.json. Open the project to see why.",
    });
    expect(
      afterSync({
        report: {
          drifted: true,
          agents: [],
          instruction_conflicts: [{ filename: "AGENTS.md", agent_labels: [], disk_content: "", automatic_content: "" }],
        },
        error: null,
      }),
    ).toEqual({ tone: "warn", text: "Synced. AGENTS.md still needs your choice." });
    expect(afterSync({ report: null, error: "boom" })).toEqual({
      tone: "error",
      text: "Synced, but the check afterwards failed: boom",
    });
  });

  it("names the drifted files", () => {
    expect(noticeSummary(drift)).toEqual({ title: "Agent files differ from the project", detail: "CLAUDE.md, .gitignore" });
  });
});

describe("docs", () => {
  it("splits notes, links and files the way the project editor does", () => {
    const { notes, links, files } = classifyDocs({
      a: { path: ".automatic/docs/a.md" },
      b: { path: "https://example.com" },
      c: { path: "docs/c.md" },
    });
    expect([notes.map((e) => e.key), links.map((e) => e.key), files.map((e) => e.key)]).toEqual([["a"], ["b"], ["c"]]);
  });

  it("resolves relative paths inside the project folder", () => {
    expect(resolveProjectDocPath("/work/app/", "./docs/a.md")).toEqual({
      ok: true,
      relative: "docs/a.md",
      absolute: "/work/app/docs/a.md",
    });
    expect(resolveProjectDocPath("/work/app", "docs/./notes/b.md")).toMatchObject({ ok: true, relative: "docs/notes/b.md" });
    expect(resolveProjectDocPath("/work/app", "docs\\win\\c.md")).toMatchObject({ ok: true, relative: "docs/win/c.md" });
  });

  it.each([
    ["absolute", "/Users/me/.ssh/id_rsa"],
    ["home", "~/.ssh/id_rsa"],
    ["parent", "../secrets.txt"],
    ["nested escape", "docs/../../etc/passwd"],
    ["parent inside the folder", "docs/../notes/b.md"],
    ["Windows escape", "docs\\..\\..\\x.txt"],
    ["Windows drive", "C:\\Users\\me\\x.txt"],
    ["drive-relative", "C:x.txt"],
    ["UNC", "\\\\server\\share\\x"],
    ["project folder", "./"],
    ["empty", " "],
  ])("refuses a %s path", (_label, path) => {
    expect(resolveProjectDocPath("/work/app", path).ok).toBe(false);
  });
});

describe("dev servers", () => {
  it("colours the dot red for a failure, green for a running server, grey otherwise", () => {
    expect(serverFailed({ running: false, exit_code: 1 })).toBe(true);
    expect(serverFailed({ running: false, exit_code: 0 })).toBe(false);
    expect(serverFailed({ running: true, last_error: "crash" })).toBe(true);
    expect(serversDot([{ running: true }, { running: false, exit_code: 1 }])).toBe("failed");
    expect(serversDot([{ running: true }, { running: false }])).toBe("running");
    expect(serversDot([{ running: false }])).toBe("stopped");
  });
});

describe("pickFeature", () => {
  const f = (id: string, state: string, updated_at: string, archived = false) => ({ id, state, updated_at, archived });
  const list = [f("a", "in_progress", "2026-12-01T00:00:00Z"), f("b", "in_progress", "2026-12-08T00:00:00Z"), f("c", "todo", "2026-12-09T00:00:00Z")];

  it("prefers the saved feature, else the newest in progress", () => {
    expect(pickFeature(list, "c")?.id).toBe("c");
    expect(pickFeature(list, null)?.id).toBe("b");
    expect(pickFeature(list, "gone")?.id).toBe("b");
    expect(pickFeature([f("x", "todo", "2026-12-01T00:00:00Z")], null)).toBeNull();
  });
});

describe("loadoutCounts", () => {
  it("counts each rule once across files", () => {
    const project: Project = {
      name: "app",
      description: "",
      directory: "/app",
      mcp_servers: [],
      providers: [],
      agents: [],
      created_at: "",
      updated_at: "",
      skills: ["a"],
      custom_skills: [{ name: "b", content: "" }],
      file_rules: { "CLAUDE.md": ["r1", "r2"], "AGENTS.md": ["r1"] },
      custom_rules: [{ name: "r3", content: "" }],
      user_agents: ["x"],
      hooks: ["h"],
    };
    expect(loadoutCounts(project)).toEqual({ skills: 2, rules: 3, subAgents: 1, hooks: 1 });
  });
});
