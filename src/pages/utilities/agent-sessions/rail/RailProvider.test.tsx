/**
 * When the rail reads the backend: dev servers every 5 s while mounted, the
 * project again when a turn ends, and nothing for an unknown project. Also
 * the title's worktree label, shown only while the Git chip is not.
 */
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { clearGitActivityCache } from "../../../workspace/projects/editor/useProjectGitActivity";
import { PinnedPanels } from "./RailPanel";
import { RailProvider, useRail } from "./RailContext";
import { mockRail, project, PROJECT_KEY, railRoutes, SESSION_ID } from "./railFixtures";
import { SERVER_POLL_MS, useDevServerStatuses } from "./useRailSources";
import { useRailProject } from "./useRailProject";

const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command);

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  clearGitActivityCache();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("useDevServerStatuses", () => {
  it("reads every 5 s while mounted and stops on unmount", async () => {
    vi.useFakeTimers();
    mockInvoke(railRoutes());
    const { unmount } = renderHook(() => useDevServerStatuses(PROJECT_KEY, true));
    await act(async () => {});
    expect(calls("list_dev_server_statuses")).toHaveLength(1);
    await act(async () => {
      vi.advanceTimersByTime(SERVER_POLL_MS - 1);
    });
    expect(calls("list_dev_server_statuses")).toHaveLength(1);
    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    expect(calls("list_dev_server_statuses")).toHaveLength(2);
    unmount();
    await act(async () => {
      vi.advanceTimersByTime(SERVER_POLL_MS * 3);
    });
    expect(calls("list_dev_server_statuses")).toHaveLength(2);
  });

  it("keeps the last reading when a later read fails", async () => {
    vi.useFakeTimers();
    let fail = false;
    mockInvoke(
      railRoutes({
        list_dev_server_statuses: () => (fail ? Promise.reject("gone") : [{ id: "a", running: true }]),
      }),
    );
    const { result } = renderHook(() => useDevServerStatuses(PROJECT_KEY, true));
    await act(async () => {});
    fail = true;
    await act(async () => {
      vi.advanceTimersByTime(SERVER_POLL_MS);
    });
    expect(result.current[0]).toMatchObject({ status: "loaded", value: [{ id: "a" }], error: "gone" });
  });

  it("reads nothing while off", async () => {
    mockInvoke(railRoutes());
    renderHook(() => useDevServerStatuses(PROJECT_KEY, false));
    await act(async () => {});
    expect(calls("list_dev_server_statuses")).toHaveLength(0);
  });
});

function provider(turnActive: boolean, directory: string | null, running = true, children = <p>panel</p>) {
  const noop = () => {};
  return (
    <RailProvider
      sessionId={SESSION_ID}
      projectKey={PROJECT_KEY}
      directory={directory}
      worktree={null}
      turnActive={turnActive}
      running={running}
      usage={null}
      selectedModel={null}
      insert={noop}
      attach={noop}
      openProject={noop}
      openSkills={noop}
      onPinned={noop}
    >
      {children}
    </RailProvider>
  );
}

describe("RailProvider", () => {
  it("reads the project's memories again when a turn ends", async () => {
    await mockRail();
    const { rerender } = render(provider(true, "/work/app"));
    await waitFor(() => expect(calls("get_project_memories")).toHaveLength(1));
    rerender(provider(false, "/work/app"));
    await waitFor(() => expect(calls("get_project_memories")).toHaveLength(2));
  });

  it("reads a pinned Changes panel again when a turn ends", async () => {
    localStorage.setItem("automatic.agentSessions.rail.pinnedPanels", JSON.stringify(["changes"]));
    await mockRail({
      agent_session_changes: {
        available: true,
        folder: "/work/app",
        inWorktree: false,
        baseKind: "head",
        base: "abc1234",
        mainBranch: "main",
        files: [],
        truncated: false,
        insertions: 0,
        deletions: 0,
      },
    });
    const { rerender } = render(provider(true, "/work/app", true, <PinnedPanels />));
    await waitFor(() => expect(calls("agent_session_changes")).toHaveLength(1));
    rerender(provider(false, "/work/app", true, <PinnedPanels />));
    await waitFor(() => expect(calls("agent_session_changes")).toHaveLength(2));
  });

  it("holds a sync made while the session runs until the session starts again", async () => {
    await mockRail();
    function Probe() {
      const rail = useRail();
      return (
        <button type="button" onClick={rail.markSynced}>
          {rail.syncPending ? "pending" : "clear"}
        </button>
      );
    }
    const { rerender } = render(provider(false, "/work/app", true, <Probe />));
    fireEvent.click(screen.getByRole("button", { name: "clear" }));
    expect(screen.getByRole("button", { name: "pending" })).toBeInTheDocument();
    rerender(provider(false, "/work/app", false, <Probe />));
    expect(screen.getByRole("button", { name: "pending" })).toBeInTheDocument();
    rerender(provider(false, "/work/app", true, <Probe />));
    expect(screen.getByRole("button", { name: "clear" })).toBeInTheDocument();
  });

  it("does not hold a sync made while the session is stopped", async () => {
    await mockRail();
    function Probe() {
      const rail = useRail();
      return (
        <button type="button" onClick={rail.markSynced}>
          {rail.syncPending ? "pending" : "clear"}
        </button>
      );
    }
    render(provider(false, "/work/app", false, <Probe />));
    fireEvent.click(screen.getByRole("button", { name: "clear" }));
    expect(screen.getByRole("button", { name: "clear" })).toBeInTheDocument();
  });

  it("reads nothing for a project that is not known, and keeps its children mounted when it loads", async () => {
    await mockRail();
    const { rerender } = render(provider(false, null));
    const panel = screen.getByText("panel");
    await act(async () => {});
    expect(calls("read_project")).toHaveLength(0);
    rerender(provider(false, "/work/app"));
    await waitFor(() => expect(calls("read_project")).toHaveLength(1));
    expect(screen.getByText("panel")).toBe(panel);
  });
});

describe("useRailProject", () => {
  it("keeps the newest check when an older one finishes last", async () => {
    const drifted = JSON.stringify({
      drifted: true,
      agents: [{ agent_id: "claude", agent_label: "Claude Code", files: [{ path: "CLAUDE.md", reason: "modified" }] }],
    });
    let finishFirst: (value: string) => void = () => {};
    let n = 0;
    mockInvoke(
      railRoutes({
        check_project_drift: () => {
          n += 1;
          if (n === 1) return new Promise<string>((resolve) => (finishFirst = resolve));
          return JSON.stringify({ drifted: false, agents: [] });
        },
      }),
    );
    const { result } = renderHook(() => useRailProject(PROJECT_KEY, true));
    await waitFor(() => expect(n).toBe(1));
    await act(async () => {
      await result.current.recheck();
    });
    await act(async () => {
      finishFirst(drifted);
    });
    expect(result.current.notices.filter((notice) => notice.source.kind === "drift")).toEqual([]);
  });

  it("reports a missing skill for a project without agents", async () => {
    const problem = { kind: "missing_skills", title: "A skill is not in your library", description: "", agents: [], resources: ["lost"] };
    mockInvoke(
      railRoutes({
        read_project: JSON.stringify(project({ agents: [] })),
        check_project_problems: JSON.stringify({ has_problems: true, problems: [problem] }),
      }),
    );
    const { result } = renderHook(() => useRailProject(PROJECT_KEY, true));
    await waitFor(() => expect(result.current.notices.map((notice) => notice.id)).toEqual(["problem:missing_skills#0"]));
  });
});
