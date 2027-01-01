import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";
// The Tauri mocks load with this import, so it must come before any module that calls Tauri.
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT, type SessionSummary } from "../../../lib/agentSessions";
import { ORCHESTRATOR_CHANGED_EVENT } from "../../../lib/orchestrators";
import { QUEUES_CHANGED_EVENT } from "../../../lib/queues";
import { useSessionList } from "./useSessionList";

const session = (id: string): SessionSummary => ({
  id,
  agent: "claude",
  project: "key-app",
  folder: "/x",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: false,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
});

describe("useSessionList when many list changes arrive at once", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
  });

  it("keeps one read running, with one follow-up, and shows the last read", async () => {
    let holding = false;
    const held: Array<() => void> = [];
    const reads = { count: 0 };
    mockInvoke({
      agent_session_list: () => {
        reads.count += 1;
        const answer = [session(`s-${reads.count}`)];
        return holding ? new Promise<SessionSummary[]>((resolve) => held.push(() => resolve(answer))) : Promise.resolve(answer);
      },
    });
    const { result } = renderHook(() => useSessionList(true));
    await waitFor(() => expect(result.current.sessions).toHaveLength(1));

    const subscriptions = vi.mocked(listen).mock.calls.filter(([name]) => name === AGENT_SESSION_EVENT);
    const handler = subscriptions[subscriptions.length - 1][1] as (event: { event: string; id: number; payload: unknown }) => void;
    const before = reads.count;
    holding = true;
    await act(async () => {
      for (let seq = 1; seq <= 100; seq += 1) {
        handler({ event: AGENT_SESSION_EVENT, id: seq, payload: { sessionId: "s-other", seq, event: { type: "started", agentSessionId: null, model: null } } });
      }
    });
    expect(reads.count - before).toBe(1);

    holding = false;
    await act(async () => {
      for (const release of held.splice(0)) release();
    });
    await waitFor(() => expect(reads.count - before).toBe(2));
    await waitFor(() => expect(result.current.sessions?.map((s) => s.id)).toEqual([`s-${reads.count}`]));
  });

  it.each([
    ["an orchestrator changes, since it may no longer reply", ORCHESTRATOR_CHANGED_EVENT],
    ["a queue changes, since the places in it move", QUEUES_CHANGED_EVENT],
  ])("reads the list again when %s", async (_why, event) => {
    const reads = { count: 0 };
    mockInvoke({ agent_session_list: () => [session(`s-${(reads.count += 1)}`)] });
    const { result } = renderHook(() => useSessionList(true));
    await waitFor(() => expect(result.current.sessions).toHaveLength(1));
    const before = reads.count;
    const subscription = vi.mocked(listen).mock.calls.filter(([name]) => name === event).pop()!;
    const handler = subscription[1] as (event: { event: string; id: number; payload: unknown }) => void;
    await act(async () => handler({ event, id: 1, payload: null }));
    await waitFor(() => expect(reads.count).toBe(before + 1));
  });
});
