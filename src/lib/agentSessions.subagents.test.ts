import { describe, expect, it } from "vitest";
import {
  applyEvent,
  EMPTY_SESSION,
  findSubagent,
  formatElapsed,
  formatSubagentUsage,
  formatTokenCount,
  groupSubagents,
  requestAskerLabel,
  runningSubagents,
  sidebarSubagents,
  subagentCountLabel,
  subagentElapsedMs,
  subagentGroupElapsedMs,
  subagentTotalTokens,
  type SessionEvent,
  type SessionView,
  type SubagentEntry,
  type TranscriptEntry,
} from "./agentSessions";

function update(fields: Partial<Extract<SessionEvent, { type: "subagentUpdated" }>>): SessionEvent {
  return {
    type: "subagentUpdated",
    subagentId: "a1",
    toolCallId: null,
    title: null,
    agentType: null,
    activity: null,
    report: null,
    usage: null,
    model: null,
    status: "running",
    atMs: 1_000,
    ...fields,
  };
}

function apply(...events: SessionEvent[]): SessionView {
  return events.reduce(applyEvent, EMPTY_SESSION);
}

function subagents(view: SessionView): SubagentEntry[] {
  return view.entries.filter((e): e is SubagentEntry => e.kind === "subagent");
}

describe("subagents", () => {
  it("take the place of the tool call that started them", () => {
    const view = apply(
      { type: "toolCall", toolCallId: "t1", name: "Agent", title: "Explore the repo" },
      update({ toolCallId: "t1", title: "Count files", agentType: "general-purpose" }),
    );
    expect(view.entries).toHaveLength(1);
    expect(view.entries[0]).toMatchObject({
      kind: "subagent",
      title: "Count files",
      agentType: "general-purpose",
      status: "running",
      startedAtMs: 1_000,
      endedAtMs: null,
    });
  });

  it("keep the tool call's title when the start names none", () => {
    const view = apply({ type: "toolCall", toolCallId: "t1", name: "Agent", title: "Explore" }, update({ toolCallId: "t1" }));
    expect(subagents(view)[0].title).toBe("Explore");
  });

  it("go at the end when no tool call started them", () => {
    const view = apply({ type: "messageChunk", text: "Starting" }, update({ title: "List count" }));
    expect(view.entries.map((e) => e.kind)).toEqual(["assistant", "subagent"]);
  });

  it("show the latest activity and keep fields an update leaves out", () => {
    const view = apply(
      update({ title: "List count" }),
      update({ activity: "ls", atMs: 2_000 }),
      update({ activity: "wc -l", atMs: 3_000 }),
    );
    expect(subagents(view)).toHaveLength(1);
    expect(subagents(view)[0]).toMatchObject({ title: "List count", activity: "wc -l", status: "running" });
  });

  it("replace the usage with each newer total instead of adding to it", () => {
    const view = apply(
      update({ title: "A" }),
      update({ usage: { totalTokens: 27_732, toolUses: 1 }, atMs: 2_000 }),
      update({ usage: { totalTokens: 34_312, toolUses: 2 }, atMs: 3_000 }),
    );
    expect(subagents(view)[0].usage).toEqual({ totalTokens: 34_312, toolUses: 2 });
  });

  it("keep the usage and model that an update leaves null, and start with none", () => {
    const fresh = apply(update({ title: "A" }));
    expect(subagents(fresh)[0]).toMatchObject({ usage: null, model: null });

    const view = apply(
      update({ title: "A", usage: { totalTokens: 900, toolUses: 3 }, model: "claude-haiku-5-5" }),
      update({ activity: "ls", atMs: 2_000 }),
    );
    expect(subagents(view)[0]).toMatchObject({
      activity: "ls",
      usage: { totalTokens: 900, toolUses: 3 },
      model: "claude-haiku-5-5",
    });
  });

  it("record the first end and keep it", () => {
    const view = apply(
      update({ title: "A" }),
      update({ status: "completed", report: "3 files", atMs: 5_000 }),
      update({ status: "completed", atMs: 9_000 }),
    );
    expect(subagents(view)[0]).toMatchObject({ status: "completed", report: "3 files", endedAtMs: 5_000 });
  });

  it("ignore the starting call's result while running, and keep the status", () => {
    const view = apply(
      { type: "toolCall", toolCallId: "t1", name: "Agent", title: "x" },
      update({ toolCallId: "t1" }),
      { type: "toolCallUpdate", toolCallId: "t1", status: "completed", output: "Async agent launched successfully." },
    );
    expect(subagents(view)[0]).toMatchObject({ report: "", status: "running" });
  });

  it("take the starting call's result as the report once stopped", () => {
    const view = apply(
      { type: "toolCall", toolCallId: "t1", name: "Agent", title: "x" },
      update({ toolCallId: "t1" }),
      update({ status: "completed", atMs: 2_000 }),
      { type: "toolCallUpdate", toolCallId: "t1", status: "completed", output: "3 files" },
    );
    expect(subagents(view)[0]).toMatchObject({ report: "3 files", status: "completed" });
  });

  it("count only the time each run took when a stopped subagent resumes", () => {
    const first = update({ title: "A", atMs: 1_000 });
    const firstStop = update({ status: "completed", atMs: 61_000 });
    const resumed = update({ status: "running", atMs: 601_000 });
    const secondStop = update({ status: "completed", atMs: 611_000 });

    const paused = apply(first, firstStop, resumed);
    expect(subagentElapsedMs(subagents(paused)[0], 606_000)).toBe(65_000);

    const done = apply(first, firstStop, resumed, secondStop);
    expect(subagents(done)[0]).toMatchObject({ startedAtMs: 1_000, endedAtMs: 611_000 });
    expect(subagentElapsedMs(subagents(done)[0], 700_000)).toBe(70_000);
  });

  it("add a repeated stop to no run's time", () => {
    const view = apply(
      update({ atMs: 1_000 }),
      update({ status: "completed", atMs: 5_000 }),
      update({ status: "completed", atMs: 9_000 }),
    );
    expect(subagentElapsedMs(subagents(view)[0], 20_000)).toBe(4_000);
  });

  it("stop when the session ends", () => {
    const view = apply(update({ title: "A" }), { type: "exited", code: 0, requested: true });
    expect(subagents(view)[0]).toMatchObject({ status: "stopped", endedAtMs: null });
  });

  it("stop when Automatic restarts the session", () => {
    const view = apply(update({ title: "A" }), { type: "resumedAfterRestart" });
    expect(subagents(view)[0].status).toBe("stopped");
  });
});

describe("a subagent's own transcript", () => {
  const started = update({ subagentId: "a1", toolCallId: "t1", title: "Count files", agentType: "Explore" });
  const own = (view: SessionView, id = "a1"): TranscriptEntry[] => findSubagent(view.entries, id)?.entries ?? [];

  it("is built from the events tagged with its id, the same way as the main one", () => {
    const view = apply(
      { type: "toolCall", toolCallId: "t1", name: "Agent", title: "Count files" },
      started,
      { type: "subagentPrompt", subagentId: "a1", text: "Count the files" },
      { type: "thoughtChunk", text: "Let me ", subagentId: "a1" },
      { type: "thoughtChunk", text: "look.", subagentId: "a1" },
      { type: "toolCall", toolCallId: "s1", name: "Glob", title: "*", subagentId: "a1" },
      { type: "toolCallUpdate", toolCallId: "s1", status: "completed", output: "a\nb", subagentId: "a1" },
      { type: "messageChunk", text: "Two ", subagentId: "a1" },
      { type: "messageChunk", text: "files.", subagentId: "a1" },
    );
    expect(own(view)).toEqual([
      { kind: "brief", text: "Count the files" },
      { kind: "thought", text: "Let me look." },
      { kind: "tool", toolCallId: "s1", name: "Glob", title: "*", status: "completed", output: "a\nb" },
      { kind: "assistant", text: "Two files." },
    ]);
    expect(view.entries.map((e) => e.kind)).toEqual(["subagent"]);
  });

  it("never joins the main conversation's text", () => {
    const view = apply(
      started,
      { type: "messageChunk", text: "Main " },
      { type: "messageChunk", text: "sub", subagentId: "a1" },
      { type: "messageChunk", text: "reply." },
    );
    expect(view.entries.filter((e) => e.kind === "assistant")).toEqual([{ kind: "assistant", text: "Main reply." }]);
    expect(own(view)).toEqual([{ kind: "assistant", text: "sub" }]);
  });

  it("keeps entries that arrive before the subagent and gives them to it", () => {
    const view = apply(
      { type: "messageChunk", text: "early", subagentId: "a1" },
      update({ subagentId: "b1", title: "Other" }),
      started,
      { type: "messageChunk", text: " and late", subagentId: "a1" },
    );
    expect(own(view)).toEqual([{ kind: "assistant", text: "early and late" }]);
    expect(own(view, "b1")).toEqual([]);
    expect(view.unplacedSubagentEntries).toEqual({});
  });

  it("names the subagent on its requests and keeps its answers in its own transcript", () => {
    const question = { id: "0", header: "", question: "Which?", options: [], multiSelect: false, allowOther: true, secret: false };
    const asked = apply(
      started,
      {
        type: "permissionRequested",
        requestId: "p1",
        title: "Allow Bash?",
        detail: "ls",
        reason: null,
        options: [],
        complete: true,
        subagentId: "a1",
      },
      { type: "questionAsked", requestId: "q1", questions: [question], answerAsMessage: false, subagentId: "a1" },
      { type: "questionAsked", requestId: "q2", questions: [question], answerAsMessage: false },
    );
    expect(asked.permissions[0].subagentId).toBe("a1");
    expect(asked.questions.map((q) => q.subagentId)).toEqual(["a1", undefined]);
    expect(requestAskerLabel(asked.entries, asked.permissions[0])).toBe("Subagent: Count files (Explore)");
    expect(requestAskerLabel(asked.entries, asked.questions[1])).toBeNull();
    expect(requestAskerLabel([], { subagentId: "gone" })).toBe("A subagent");

    const answered = [
      { type: "questionAnswered", requestId: "q1", questions: [{ header: "", question: "Which?", answers: ["A"], secret: false }], skipped: false },
      { type: "permissionResolved", requestId: "q1" },
      { type: "questionAnswered", requestId: "q2", questions: [{ header: "", question: "Which?", answers: ["B"], secret: false }], skipped: false },
      { type: "permissionResolved", requestId: "q2" },
    ] satisfies SessionEvent[];
    const view = answered.reduce(applyEvent, asked);
    expect(own(view).map((e) => e.kind)).toEqual(["answers"]);
    expect(view.entries.map((e) => e.kind)).toEqual(["subagent", "answers"]);
    expect(view.questions).toEqual([]);
  });

  it("leaves an old transcript without tags to replay as before", () => {
    // Saved before subagents had transcripts: no event names a subagent.
    const old: SessionEvent[] = [
      { type: "userPrompt", text: "Count the files" },
      { type: "turnStarted" },
      { type: "messageChunk", text: "Starting " },
      { type: "toolCall", toolCallId: "t1", name: "Agent", title: "Count files" },
      update({ toolCallId: "t1", title: "Count files", agentType: "Explore", atMs: 1_000 }),
      { type: "permissionRequested", requestId: "p1", title: "Allow Bash?", detail: "ls", reason: null, options: [], complete: true },
      { type: "permissionResolved", requestId: "p1" },
      update({ status: "completed", report: "Two files.", atMs: 3_000 }),
      { type: "toolCallUpdate", toolCallId: "t1", status: "completed", output: "Two files." },
      { type: "questionAsked", requestId: "q1", questions: [], answerAsMessage: true },
      { type: "messageChunk", text: "Done." },
      { type: "turnEnded", stop: "completed", message: null },
    ];
    const view = apply(...old);
    expect(view.entries).toEqual([
      { kind: "user", text: "Count the files", attachments: [] },
      { kind: "assistant", text: "Starting " },
      {
        kind: "subagent",
        subagentId: "a1",
        toolCallId: "t1",
        title: "Count files",
        agentType: "Explore",
        activity: null,
        report: "Two files.",
        usage: null,
        model: null,
        status: "completed",
        startedAtMs: 1_000,
        runStartedAtMs: 1_000,
        finishedRunsMs: 2_000,
        endedAtMs: 3_000,
        entries: [],
      },
      { kind: "assistant", text: "Done.", closed: true },
    ]);
    expect(view.permissions).toEqual([]);
    expect(view.questions).toEqual([{ requestId: "q1", questions: [], answerAsMessage: true }]);
    expect(view.unplacedSubagentEntries).toEqual({});
  });
});

describe("groupSubagents", () => {
  const sub = (id: string): TranscriptEntry => ({
    kind: "subagent",
    entries: [],
    subagentId: id,
    toolCallId: null,
    title: id,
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
  });
  const text: TranscriptEntry = { kind: "assistant", text: "hi" };

  it("puts subagents that follow each other in one item, keyed by the first", () => {
    const entries = [text, sub("a"), sub("b"), text, sub("c")].map((entry, index) => ({ entry, index }));
    const items = groupSubagents(entries);
    expect(items.map((i) => (i.kind === "subagents" ? i.subagents.map((s) => s.subagentId) : i.kind))).toEqual([
      "entry",
      ["a", "b"],
      "entry",
      ["c"],
    ]);
    expect(items.map((i) => i.key)).toEqual([0, 1, 3, 4]);
  });
});

describe("runningSubagents", () => {
  it("keeps only the subagents still working, in start order", () => {
    const sub = (id: string, status: SubagentEntry["status"]): TranscriptEntry => ({
      kind: "subagent",
      entries: [],
      subagentId: id,
      toolCallId: null,
      title: id,
      agentType: null,
      activity: null,
      report: "",
      usage: null,
      model: null,
      status,
      startedAtMs: 0,
      runStartedAtMs: 0,
      finishedRunsMs: 0,
      endedAtMs: null,
    });
    const entries: TranscriptEntry[] = [
      sub("a", "running"),
      { kind: "assistant", text: "hi" },
      sub("b", "completed"),
      sub("c", "failed"),
      sub("d", "stopped"),
      sub("e", "running"),
    ];
    expect(runningSubagents(entries).map((s) => s.subagentId)).toEqual(["a", "e"]);
    expect(sidebarSubagents(entries).map((s) => s.subagentId)).toEqual(["a", "e", "d", "c", "b"]);
    expect(subagentCountLabel(sidebarSubagents(entries))).toBe("2 working · 3 done");
    expect(subagentCountLabel(runningSubagents(entries))).toBe("2 working");
    expect(subagentCountLabel(sidebarSubagents(entries).slice(2))).toBe("3 done");
  });
});

describe("subagent time", () => {
  it("formats durations", () => {
    expect(formatElapsed(46_900)).toBe("46s");
    expect(formatElapsed(185_000)).toBe("3m 05s");
    expect(formatElapsed(3_720_000)).toBe("1h 02m");
  });

  it("formats usage in tokens and tools", () => {
    const usage = (totalTokens: number, toolUses: number) => formatSubagentUsage({ totalTokens, toolUses });
    expect(usage(0, 0)).toBe("0 tok · 0 tools");
    expect(usage(999, 1)).toBe("999 tok · 1 tool");
    expect(usage(1_000, 2)).toBe("1.0k tok · 2 tools");
    expect(usage(9_949, 2)).toBe("9.9k tok · 2 tools");
    expect(usage(9_950, 2)).toBe("10k tok · 2 tools");
    expect(usage(34_312, 2)).toBe("34k tok · 2 tools");
    expect(usage(999_499, 2)).toBe("999k tok · 2 tools");
    expect(usage(999_500, 2)).toBe("1.0M tok · 2 tools");
    expect(usage(1_234_567, 2)).toBe("1.2M tok · 2 tools");
  });

  it("totals tokens across subagents, or null when none has reported", () => {
    const sub = (id: string, totalTokens: number | null): SubagentEntry => ({
      kind: "subagent",
      entries: [],
      subagentId: id,
      toolCallId: null,
      title: id,
      agentType: null,
      activity: null,
      report: "",
      usage: totalTokens === null ? null : { totalTokens, toolUses: 1 },
      model: null,
      status: "completed",
      startedAtMs: 0,
      runStartedAtMs: 0,
      finishedRunsMs: 0,
      endedAtMs: null,
    });
    expect(subagentTotalTokens([])).toBeNull();
    expect(subagentTotalTokens([sub("a", null)])).toBeNull();
    expect(subagentTotalTokens([sub("a", 1_000), sub("b", null), sub("c", 2_500)])).toBe(3_500);
    expect(formatTokenCount(3_500)).toBe("3.5k tok");
  });

  it("runs a group to now while any subagent works, else to the last end", () => {
    const base: SubagentEntry = {
      kind: "subagent",
      entries: [],
      subagentId: "a",
      toolCallId: null,
      title: "a",
      agentType: null,
      activity: null,
      report: "",
      usage: null,
      model: null,
      status: "completed",
      startedAtMs: 1_000,
      runStartedAtMs: 1_000,
      finishedRunsMs: 3_000,
      endedAtMs: 4_000,
    };
    const later: SubagentEntry = {
      ...base,
      subagentId: "b",
      startedAtMs: 2_000,
      runStartedAtMs: 2_000,
      finishedRunsMs: 7_000,
      endedAtMs: 9_000,
    };
    expect(subagentGroupElapsedMs([base, later], 20_000)).toBe(8_000);
    expect(subagentGroupElapsedMs([base, { ...later, status: "running", endedAtMs: null }], 20_000)).toBe(19_000);
    expect(subagentGroupElapsedMs([{ ...base, status: "stopped", endedAtMs: null }], 20_000)).toBeNull();
  });
});
