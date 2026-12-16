import { describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import type { SessionEvent, SessionEventPayload, SessionSummary, SubagentStatus } from "./agentSessions";
import { applySubagentEvent, NO_LIVE_SUBAGENTS, pruneLiveSubagents, runningSubagentsOf, useRunningSubagents } from "./useRunningSubagents";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));

const summary = (id: string, running: boolean, runningSubagents?: string[]): SessionSummary => ({
  id,
  agent: "claude",
  project: "p",
  folder: "/p",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-16T00:00:00Z",
  updatedAt: "2026-12-16T00:00:00Z",
  running,
  activity: running ? "working" : null,
  activitySince: null,
  backgroundTasks: 0,
  runningSubagents,
});

const subagent = (sessionId: string, subagentId: string, status: SubagentStatus): SessionEventPayload => ({
  sessionId,
  seq: 1,
  event: {
    type: "subagentUpdated",
    subagentId,
    toolCallId: null,
    title: null,
    agentType: null,
    activity: null,
    report: null,
    usage: null,
    model: null,
    status,
    atMs: 0,
  },
});

const other = (sessionId: string, event: SessionEvent): SessionEventPayload => ({ sessionId, seq: 1, event });

const after = (...payloads: SessionEventPayload[]) => payloads.reduce(applySubagentEvent, NO_LIVE_SUBAGENTS);

describe("runningSubagentsOf", () => {
  it("keeps the list's subagents of running sessions only, sorted", () => {
    const running = runningSubagentsOf([summary("a", true, ["z", "b"]), summary("b", false, ["x"]), summary("c", true)], NO_LIVE_SUBAGENTS);
    expect([...running]).toEqual([["a", ["b", "z"]]]);
  });

  it("adds a running subagent and removes one with any other status, over the list", () => {
    const sessions = [summary("s", true, ["a"])];
    expect(runningSubagentsOf(sessions, after(subagent("s", "b", "running"))).get("s")).toEqual(["a", "b"]);
    const live = after(subagent("s", "a", "completed"));
    expect(runningSubagentsOf(sessions, live).has("s")).toBe(false);
  });

  it("keeps an event's word over a list read that was in flight when it came", () => {
    const live = after(subagent("s", "b", "running"));
    // The read started before the event, so it does not list "b".
    expect(runningSubagentsOf([summary("s", true, [])], live).get("s")).toEqual(["b"]);
  });

  it("ignores the list's subagents of a session that exited, and follows events after it", () => {
    const live = after(subagent("s", "a", "running"), other("s", { type: "exited", code: 0 }));
    expect(runningSubagentsOf([summary("s", true, ["a"])], live).has("s")).toBe(false);
    const resumed = applySubagentEvent(live, subagent("s", "c", "running"));
    expect(runningSubagentsOf([summary("s", true, ["a", "c"])], resumed).get("s")).toEqual(["c"]);
  });
});

describe("applySubagentEvent", () => {
  it("returns the same state when nothing changes", () => {
    const live = after(subagent("s", "a", "running"));
    expect(applySubagentEvent(live, other("s", { type: "turnStarted" }))).toBe(live);
    expect(applySubagentEvent(live, subagent("s", "a", "running"))).toBe(live);
  });
});

describe("pruneLiveSubagents", () => {
  it("drops the events and exit marks of sessions that are no longer running", () => {
    const exitedThenGone = applySubagentEvent(NO_LIVE_SUBAGENTS, { sessionId: "b", seq: 2, event: { type: "exited", code: 0 } });
    const live = applySubagentEvent(applySubagentEvent(exitedThenGone, subagent("a", "x", "completed")), subagent("c", "y", "running"));
    const pruned = pruneLiveSubagents(live, [summary("a", false), summary("b", false), summary("c", true)]);
    expect([...pruned.status.keys()]).toEqual(["c"]);
    expect([...pruned.exited]).toEqual([]);
  });

  it("returns the same state when every recorded session still runs", () => {
    const live = applySubagentEvent(NO_LIVE_SUBAGENTS, subagent("a", "x", "running"));
    expect(pruneLiveSubagents(live, [summary("a", true)])).toBe(live);
  });
});

describe("useRunningSubagents", () => {
  it("follows live events, and drops a subagent when the last one stops", async () => {
    vi.mocked(listen).mockClear();
    const { result, rerender } = renderHook(({ sessions }) => useRunningSubagents(sessions), {
      initialProps: { sessions: [summary("s", true, ["a"])] },
    });
    expect(result.current.get("s")).toEqual(["a"]);

    const handler = vi.mocked(listen).mock.calls[0]![1] as (e: { event: string; id: number; payload: SessionEventPayload }) => void;
    await act(async () => {
      handler({ event: "agent-session-event", id: 1, payload: subagent("s", "b", "running") });
    });
    expect(result.current.get("s")).toEqual(["a", "b"]);

    rerender({ sessions: [summary("s", true, ["a", "b", "c"])] });
    expect(result.current.get("s")).toEqual(["a", "b", "c"]);

    await act(async () => {
      for (const id of ["a", "b", "c"]) handler({ event: "agent-session-event", id: 2, payload: subagent("s", id, "completed") });
    });
    expect(result.current.has("s")).toBe(false);
  });
});
