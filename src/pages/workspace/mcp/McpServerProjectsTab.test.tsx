import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { McpServerProjectsTab } from "./McpServerProjectsTab";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn((command: string) =>
    Promise.resolve(command === "get_mcp_server_usage" ? { projects: [], profiles: [] } : []),
  ),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn() }));

describe("McpServerProjectsTab", () => {
  // VEL-476 / VEL-455: the dropdowns used the monospace input class, so they
  // rendered in a different font from the rest of the app.
  it("renders its dropdowns in the app font, not monospace", async () => {
    render(
      <McpServerProjectsTab
        serverName="linear"
        scopes={{}}
        projectNames={{}}
        checkouts={[{ local_key: "a", id: "1", name: "Alpha", directory: "/tmp/alpha" }]}
        acceptedIds={{}}
        scopeBusy={false}
        dirty={false}
        integrationNames={new Map()}
        onChangeScope={() => Promise.resolve()}
        onError={() => {}}
      />,
    );

    const limit = screen.getByLabelText("Project to limit this server to");
    await screen.findByText("No project uses this server yet.");
    const selects = document.querySelectorAll("select");
    expect(selects.length).toBe(3);
    expect(limit.tagName).toBe("SELECT");
    for (const select of selects) {
      expect(select.className).not.toContain("font-mono");
    }
  });
});
