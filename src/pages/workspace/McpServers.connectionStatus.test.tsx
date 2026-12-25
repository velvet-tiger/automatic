/**
 * Each row of the MCP server list shows the server's connection status: the
 * local answer at once, then the live check's result over it.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../test/tauriMock";
import { render, screen, waitFor, fireEvent, act } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import McpServers from "./McpServers";
import {
  mergeLiveStatus,
  type McpConnectionStatus,
  type McpConnectionStatusEvent,
  type McpConnectionStatusDoneEvent,
} from "../../components/McpConnectionBadge";

function status(state: McpConnectionStatus["state"], checkedAt: number | null = null): McpConnectionStatus {
  return { state, message: null, checked_at: checkedAt };
}

function routes(check: (args: Record<string, unknown> | undefined) => unknown) {
  return {
    list_mcp_server_configs: ["linear", "local-tool"],
    validate_stored_mcp_server_configs: {},
    get_projects: [],
    get_project_summaries: [],
    list_mcp_server_scopes: {},
    list_accepted_mcp_scope_ids: {},
    list_mcp_server_connections: {},
    list_mcp_server_local_status: {
      linear: status("signed_in"),
      "local-tool": status("command_missing"),
    },
    check_mcp_server_connections: check,
    get_recently_added_items: [],
  };
}

function checkCalls() {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === "check_mcp_server_connections");
}

describe("McpServers connection status", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockReset();
    vi.mocked(listen).mockResolvedValue(() => {});
  });

  it("shows the local status, then the live result over it", async () => {
    mockInvoke(routes(() => ({ statuses: {}, checking: ["linear"], run_id: 1 })));
    render(<McpServers />);

    expect(await screen.findByText("Command not found")).toBeTruthy();
    await waitFor(() => expect(checkCalls()).toHaveLength(1));
    expect(checkCalls()[0]![1]).toEqual({ force: false });

    // The live result arrives as an event.
    const statusListener = vi
      .mocked(listen)
      .mock.calls.find(([event]) => event === "mcp-connection-status")?.[1] as
      | ((event: { payload: McpConnectionStatusEvent }) => void)
      | undefined;
    expect(statusListener).toBeDefined();
    act(() => statusListener!({ payload: { name: "linear", result: status("token_rejected", 100) } }));

    expect(await screen.findByText("Token rejected")).toBeTruthy();
    expect(screen.queryByText("Signed in")).toBeNull();
  });

  it("checks every server again on Check now", async () => {
    mockInvoke(routes(() => ({ statuses: { linear: status("signed_in", 50) }, checking: [], run_id: null })));
    render(<McpServers />);

    expect(await screen.findByText("Signed in")).toBeTruthy();
    await waitFor(() => expect(checkCalls()).toHaveLength(1));

    fireEvent.click(screen.getByText("Check now"));
    await waitFor(() => expect(checkCalls()).toHaveLength(2));
    expect(checkCalls()[1]![1]).toEqual({ force: true });
  });

  it("clears a run's servers when its done event arrives", async () => {
    mockInvoke(routes(() => ({ statuses: {}, checking: ["linear"], run_id: 7 })));
    render(<McpServers />);

    const checkNow = (await screen.findByText("Check now")).closest("button")!;
    await waitFor(() => expect(checkNow.disabled).toBe(true));

    const doneListener = vi
      .mocked(listen)
      .mock.calls.find(([event]) => event === "mcp-connection-status-done")?.[1] as
      | ((event: { payload: McpConnectionStatusDoneEvent }) => void)
      | undefined;
    // Another run's end leaves this run's servers checking.
    act(() => doneListener!({ payload: { run_id: 6 } }));
    expect(checkNow.disabled).toBe(true);

    act(() => doneListener!({ payload: { run_id: 7 } }));
    await waitFor(() => expect(checkNow.disabled).toBe(false));
  });

  it("does not wait for a run that ended before its request returned", async () => {
    let doneFirst: ((event: { payload: McpConnectionStatusDoneEvent }) => void) | undefined;
    mockInvoke(
      routes(() => {
        // The run ends while the request is still out.
        doneFirst?.({ payload: { run_id: 3 } });
        return { statuses: {}, checking: ["linear"], run_id: 3 };
      }),
    );
    vi.mocked(listen).mockImplementation(async (event, handler) => {
      if (event === "mcp-connection-status-done") {
        doneFirst = handler as (event: { payload: McpConnectionStatusDoneEvent }) => void;
      }
      return () => {};
    });
    render(<McpServers />);

    await waitFor(() => expect(checkCalls()).toHaveLength(1));
    const checkNow = (await screen.findByText("Check now")).closest("button")!;
    await waitFor(() => expect(checkNow.disabled).toBe(false));
  });

  it("stops listening when the page unmounts", async () => {
    const unlisteners: ReturnType<typeof vi.fn>[] = [];
    vi.mocked(listen).mockImplementation(async () => {
      const unlisten = vi.fn();
      unlisteners.push(unlisten);
      return unlisten;
    });
    mockInvoke(routes(() => ({ statuses: {}, checking: [], run_id: null })));
    const { unmount } = render(<McpServers />);

    await waitFor(() => expect(checkCalls()).toHaveLength(1));
    // Two for the connection checks, one for project updates that change the integrations.
    expect(unlisteners).toHaveLength(4);
    unmount();
    await waitFor(() => {
      for (const unlisten of unlisteners) expect(unlisten).toHaveBeenCalled();
    });
  });
});

describe("mergeLiveStatus", () => {
  it("keeps the newer result and drops what the backend forgot", () => {
    const shown = {
      newer: status("signed_in", 200),
      older: status("open", 50),
      arrivedDuringRequest: status("open", 150),
      forgotten: status("signed_in", 90),
    };
    const snapshot = {
      newer: status("token_rejected", 100),
      older: status("unreachable", 120),
    };
    const merged = mergeLiveStatus(shown, snapshot, 140);
    expect(merged.newer!.state).toBe("signed_in");
    expect(merged.older!.state).toBe("unreachable");
    expect(merged.arrivedDuringRequest!.state).toBe("open");
    expect(merged.forgotten).toBeUndefined();
  });
});
