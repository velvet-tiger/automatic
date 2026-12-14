import { describe, expect, it } from "vitest";
import {
  applyEvent,
  EMPTY_SESSION,
  formatElapsed,
  formatSubagentUsage,
  groupSubagents,
  runningSubagents,
  subagentElapsedMs,
  subagentGroupElapsedMs,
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

describe("groupSubagents", () => {
  const sub = (id: string): TranscriptEntry => ({
    kind: "subagent",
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
  });

  it("runs a group to now while any subagent works, else to the last end", () => {
    const base: SubagentEntry = {
      kind: "subagent",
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
