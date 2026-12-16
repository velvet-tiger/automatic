import { describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import type { SessionEvent, SessionEventPayload, SessionSummary, SubagentStatus } from "./agentSessions";
import { applySubagentEvent, seedRunningSubagents, useRunningSubagents } from "./useRunningSubagents";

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

describe("seedRunningSubagents", () => {
  it("keeps the subagents of running sessions only, sorted", () => {
    const seeded = seedRunningSubagents([summary("a", true, ["z", "b"]), summary("b", false, ["x"]), summary("c", true)]);
    expect([...seeded]).toEqual([["a", ["b", "z"]]]);
  });
});

describe("applySubagentEvent", () => {
  it("adds a running subagent and removes one with any other status", () => {
    let state = applySubagentEvent(new Map(), subagent("s", "b", "running"));
    state = applySubagentEvent(state, subagent("s", "a", "running"));
    expect(state.get("s")).toEqual(["a", "b"]);
    state = applySubagentEvent(state, subagent("s", "b", "completed"));
    state = applySubagentEvent(state, subagent("s", "a", "stopped"));
    expect(state.has("s")).toBe(false);
  });

  it("clears a session's subagents when it exits", () => {
    const state = applySubagentEvent(new Map([["s", ["a"]]]), other("s", { type: "exited", code: 0 }));
    expect(state.has("s")).toBe(false);
  });

  it("returns the same map when nothing changes", () => {
    const state = new Map([["s", ["a"]]]);
    expect(applySubagentEvent(state, other("s", { type: "turnStarted" }))).toBe(state);
    expect(applySubagentEvent(state, subagent("s", "a", "running"))).toBe(state);
    expect(applySubagentEvent(state, other("t", { type: "exited", code: 0 }))).toBe(state);
  });
});

describe("useRunningSubagents", () => {
  it("follows live events and starts again from the list when it is read again", async () => {
    vi.mocked(listen).mockClear();
    const first = [summary("s", true, ["a"])];
    const { result, rerender } = renderHook(({ sessions }) => useRunningSubagents(sessions), { initialProps: { sessions: first } });
    expect(result.current.get("s")).toEqual(["a"]);

    const subscription = vi.mocked(listen).mock.calls[0]!;
    const handler = subscription[1] as (e: { event: string; id: number; payload: SessionEventPayload }) => void;
    await act(async () => {
      handler({ event: "agent-session-event", id: 1, payload: subagent("s", "b", "running") });
    });
    expect(result.current.get("s")).toEqual(["a", "b"]);

    rerender({ sessions: [summary("s", true, ["c"])] });
    expect(result.current.get("s")).toEqual(["c"]);
  });
});
