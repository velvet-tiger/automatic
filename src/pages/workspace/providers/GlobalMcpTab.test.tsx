/**
 * The Global MCP tab: the status line, and the plans of an agent whose own
 * folders are out of sync.
 */
import { describe, it, expect, beforeEach } from "vitest";
import { render, screen } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { GlobalMcpTab } from "./GlobalMcpTab";
import type { AgentWithProjects } from "../Providers";

const claude = {
  id: "claude",
  label: "Claude Code",
  description: "",
  project_file: "CLAUDE.md",
  capabilities: { global_mcp_servers: true },
  mcp_note: null,
  projects: [],
} as unknown as AgentWithProjects;

function status(plans: { plan: string; label: string; problems: string[] }[]) {
  return {
    supported: true,
    note: null,
    target_path: "/Users/you/.claude.json",
    target_exists: true,
    reload_note: null,
    in_sync: plans.length === 0,
    missing: [],
    skipped: [],
    plans,
  };
}

function mock(plans: { plan: string; label: string; problems: string[] }[]) {
  mockInvoke({
    get_global_mcp_status: status(plans),
    get_global_mcp_state: JSON.stringify({ agents: {} }),
    list_global_eligible_mcp_servers: JSON.stringify([]),
  });
}

describe("GlobalMcpTab", () => {
  beforeEach(() => resetInvokeMock());

  it("names each plan that is out of sync, with what differs", async () => {
    mock([{ plan: "0123456789abcdef0123456789abcdef", label: "Work", problems: ["MCP servers missing: alpha"] }]);
    render(<GlobalMcpTab agent={claude} />);
    expect(await screen.findByText("Some plans are out of sync.")).toBeTruthy();
    expect(screen.getByText(/Work: MCP servers missing: alpha/)).toBeTruthy();
    expect(screen.getByText(/Out of sync/)).toBeTruthy();
  });

  it("shows no plan notice when every plan is in sync", async () => {
    mock([]);
    render(<GlobalMcpTab agent={claude} />);
    expect(await screen.findByText(/In sync/)).toBeTruthy();
    expect(screen.queryByText("Some plans are out of sync.")).toBeNull();
  });
});
