import { describe, expect, it } from "vitest";
import { planSummaryFor, type SubagentEntry, type TranscriptEntry } from "./agentSessions";

const user = (text: string): TranscriptEntry => ({ kind: "user", text, attachments: [] });
const reply = (text: string): TranscriptEntry => ({ kind: "assistant", text });

const PLAN = [
  "**Problem:** Sign-ups log nothing.",
  "**Solution:** Add one class that logs each outcome.",
  "It also adds `client_network`.",
  "**What I found:**",
  "- The controller logs nothing.",
  "**Plan:**",
  "1. Add the class.",
].join("\n\n");

function subagent(id: string, entries: TranscriptEntry[]): SubagentEntry {
  return {
    kind: "subagent",
    subagentId: id,
    toolCallId: null,
    title: "Plan it",
    agentType: null,
    activity: null,
    report: "",
    usage: null,
    model: null,
    status: "running",
    startedAtMs: 0,
    runStartedAtMs: 0,
    finishedRunsMs: 0,
    endedAtMs: null,
    entries,
  };
}

describe("planSummaryFor", () => {
  it("quotes Problem and Solution, stopping at the next label", () => {
    expect(planSummaryFor([user("fix it"), reply(PLAN)], {})).toBe(
      "**Problem:** Sign-ups log nothing.\n\n**Solution:** Add one class that logs each outcome.\n\nIt also adds `client_network`.",
    );
  });

  it("reads plain labels, labels with the colon outside the bold, and headings", () => {
    const plain = "Problem: It breaks.\n\nSolution: Mend it.\n\nPlan: steps";
    expect(planSummaryFor([reply(plain)], {})).toBe("**Problem:** It breaks.\n\n**Solution:** Mend it.");

    const outside = "**Solution**: Mend it.\n\n**Plan**: steps";
    expect(planSummaryFor([reply(outside)], {})).toBe("**Solution:** Mend it.");

    const headings = "## Problem\n\nIt breaks.\n\n## Solution\n\nMend it.\n\n## Plan\n\n1. Step";
    expect(planSummaryFor([reply(headings)], {})).toBe("**Problem:**\n\nIt breaks.\n\n**Solution:**\n\nMend it.");
  });

  it("keeps a code block with blank lines inside the Solution whole", () => {
    const text = "**Solution:** Run this:\n\n```bash\necho a\n\necho b\n```\n\n**Plan:** go";
    expect(planSummaryFor([reply(text)], {})).toBe("**Solution:** Run this:\n\n```bash\necho a\n\necho b\n```");
  });

  it("returns null when the reply has no Solution", () => {
    expect(planSummaryFor([reply("**Problem:** It breaks.\n\nShall I go on?")], {})).toBeNull();
    expect(planSummaryFor([reply("**Solution:**\n\n**Plan:** steps")], {})).toBeNull();
    expect(planSummaryFor([], {})).toBeNull();
  });

  it("uses the latest plan in the turn, even with later text after it", () => {
    const entries = [user("go"), reply("**Solution:** Old idea."), reply("**Solution:** New idea."), reply("One question.")];
    expect(planSummaryFor(entries, {})).toBe("**Solution:** New idea.");
  });

  it("does not quote a plan from before the user's last message or answer", () => {
    expect(planSummaryFor([reply(PLAN), user("something else"), reply("Which file?")], {})).toBeNull();
    const answered: TranscriptEntry = { kind: "answers", questions: [], skipped: false };
    expect(planSummaryFor([reply(PLAN), answered, reply("One more thing.")], {})).toBeNull();
  });

  it("uses only the asking subagent's own reply", () => {
    const entries = [
      user("go"),
      reply("**Solution:** Main agent idea."),
      subagent("a1", [{ kind: "brief", text: "plan it" }, reply("**Solution:** Subagent idea.")]),
    ];
    expect(planSummaryFor(entries, { subagentId: "a1" })).toBe("**Solution:** Subagent idea.");
    expect(planSummaryFor(entries, {})).toBe("**Solution:** Main agent idea.");
    expect(planSummaryFor(entries, { subagentId: "missing" })).toBeNull();
  });
});
