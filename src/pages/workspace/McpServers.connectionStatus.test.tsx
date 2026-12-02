/**
 * Each row of the MCP server list shows the server's connection status: the
 * local answer at once, then the live check's result over it.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock, invokeMock } from "../../test/tauriMock";
import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import McpServers from "./McpServers";
import type { McpConnectionStatus, McpConnectionStatusEvent } from "../../components/McpConnectionBadge";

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
    vi.mocked(listen).mockClear();
  });

  it("shows the local status, then the live result over it", async () => {
    mockInvoke(routes(() => ({ statuses: {}, checking: ["linear"] })));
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
    statusListener!({ payload: { name: "linear", result: status("token_rejected", 100) } });

    expect(await screen.findByText("Token rejected")).toBeTruthy();
    expect(screen.queryByText("Signed in")).toBeNull();
  });

  it("checks every server again on Check now", async () => {
    mockInvoke(routes(() => ({ statuses: { linear: status("signed_in", 50) }, checking: [] })));
    render(<McpServers />);

    expect(await screen.findByText("Signed in")).toBeTruthy();
    await waitFor(() => expect(checkCalls()).toHaveLength(1));

    fireEvent.click(screen.getByText("Check now"));
    await waitFor(() => expect(checkCalls()).toHaveLength(2));
    expect(checkCalls()[1]![1]).toEqual({ force: true });
  });
});
