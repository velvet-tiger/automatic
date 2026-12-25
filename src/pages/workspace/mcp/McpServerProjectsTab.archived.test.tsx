import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { McpServerProjectsTab } from "./McpServerProjectsTab";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn((command: string) =>
    Promise.resolve(
      command === "get_mcp_server_usage"
        ? {
            projects: [
              { name: "Old", local_key: "o", directory: "/o", enabled: true, profiles: [], read_only: false, archived: true },
            ],
            profiles: [],
          }
        : [],
    ),
  ),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn() }));

describe("McpServerProjectsTab with archived projects", () => {
  it("leaves archived checkouts out of both pickers and labels archived rows", async () => {
    render(
      <McpServerProjectsTab
        serverName="linear"
        scopes={{}}
        projectNames={{}}
        checkouts={[
          { local_key: "a", id: "1", name: "Alpha", directory: "/a" },
          { local_key: "b", id: "2", name: "Beta", directory: "/b", archived: true },
          { local_key: "o", id: "3", name: "Old", directory: "/o", archived: true },
        ]}
        acceptedIds={{}}
        scopeBusy={false}
        dirty={false}
        integrationNames={new Map()}
        onChangeScope={() => Promise.resolve()}
        onError={() => {}}
      />,
    );

    expect(await screen.findByText("Archived")).toBeInTheDocument();
    for (const name of ["Project to limit this server to", "Project to add this server to"]) {
      const picker = screen.getByLabelText(name);
      expect(within(picker).queryByText("Beta")).toBeNull();
      expect(within(picker).queryByText("Old")).toBeNull();
    }
    expect(within(screen.getByLabelText("Project to limit this server to")).getByText("Alpha")).toBeInTheDocument();
  });
});
