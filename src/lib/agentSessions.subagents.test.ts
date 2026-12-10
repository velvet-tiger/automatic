import { describe, expect, it } from "vitest";
import {
  applyEvent,
  EMPTY_SESSION,
  formatElapsed,
  groupSubagents,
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

  it("record the first end and keep it", () => {
    const view = apply(
      update({ title: "A" }),
      update({ status: "completed", report: "3 files", atMs: 5_000 }),
      update({ status: "completed", atMs: 9_000 }),
    );
    expect(subagents(view)[0]).toMatchObject({ status: "completed", report: "3 files", endedAtMs: 5_000 });
  });

  it("take the starting call's result as the report, but not its status", () => {
    const view = apply(
      { type: "toolCall", toolCallId: "t1", name: "Agent", title: "x" },
      update({ toolCallId: "t1" }),
      { type: "toolCallUpdate", toolCallId: "t1", status: "completed", output: "Launched in the background" },
    );
    expect(subagents(view)[0]).toMatchObject({ report: "Launched in the background", status: "running" });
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
    status: "running",
    startedAtMs: 0,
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

describe("subagent time", () => {
  it("formats durations", () => {
    expect(formatElapsed(46_900)).toBe("46s");
    expect(formatElapsed(185_000)).toBe("3m 05s");
    expect(formatElapsed(3_720_000)).toBe("1h 02m");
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
      status: "completed",
      startedAtMs: 1_000,
      endedAtMs: 4_000,
    };
    const later: SubagentEntry = { ...base, subagentId: "b", startedAtMs: 2_000, endedAtMs: 9_000 };
    expect(subagentGroupElapsedMs([base, later], 20_000)).toBe(8_000);
    expect(subagentGroupElapsedMs([base, { ...later, status: "running", endedAtMs: null }], 20_000)).toBe(19_000);
    expect(subagentGroupElapsedMs([{ ...base, status: "stopped", endedAtMs: null }], 20_000)).toBeNull();
  });
});
