/** The project editor's Integrations tab, and what a save sends back about integrations. */
import { beforeEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { account, integration } from "../../test/integrationFixtures";
import { emptyProject } from "./projects/helpers";
import type { Project } from "./projects/types";

const STORED: Partial<Project> = {
  mcp_servers: ["own-server", "linear-work"],
  integrations: ["linear-id"],
  integration_contributions: { "linear-id": { mcp_servers: ["linear-work"] } },
  local_confirmed_integrations: ["linear-id"],
  local_ignored_integrations: ["notion-id"],
  local_integration_accounts: { "linear-id": "acc-1" },
  pending_integrations: [],
};

function routes() {
  const stored = { ...emptyProject("alpha"), directory: "/tmp/alpha", local_key: "key-alpha", agents: ["claude"], ...STORED };
  return {
    get_project_summaries: [{ name: "alpha", local_key: "key-alpha", id: "id-alpha", directory: "/tmp/alpha" }],
    read_project: () => JSON.stringify(stored),
    autodetect_project_dependencies: () => JSON.stringify(stored),
    list_integrations: [integration({ connections: [account("acc-1", "Work"), account("acc-2", "Side")] })],
    check_project_drift: JSON.stringify({ drifted: false, files: [] }),
    check_project_problems: JSON.stringify({ problems: [] }),
    read_settings: { default_agents: [], default_agent_options: {} },
    list_agents: [],
    get_skills: [],
    list_mcp_server_configs: ["own-server", "linear-work"],
    list_mcp_server_scopes: {},
    get_subagents: [],
    get_user_commands: [],
    get_hooks: [],
    get_instructions: [],
    get_rules: [],
    get_templates: [],
    list_groups: [],
    groups_for_project: [],
    list_tools_with_detection: [],
    check_installed_editors: [],
    get_plugin_locked_resources: { skills: [], rules: [] },
    get_project_profiles: [],
    get_project_memories: {},
    get_project_docs: "",
    get_project_activity: "[]",
    get_project_activity_paged: "[]",
    get_project_activity_count: 0,
    get_project_file_info: "[]",
    evaluate_project_recommendations: [],
    list_recommendations_by_source: [],
    get_ai_recommendations_timestamp: null,
  };
}

async function openEditor() {
  mockInvoke(routes());
  renderProjects();
  fireEvent.click(await screen.findByRole("button", { name: /alpha/i }));
  await screen.findByRole("heading", { level: 1, name: "alpha" });
}

const openTab = async (name: string) => fireEvent.click(await screen.findByRole("button", { name: new RegExp(`^${name}`) }));

describe("Project editor integrations", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });

  it("changes the project's account from its Integrations tab, and reads the project again", async () => {
    await openEditor();
    await openTab("Integrations");
    fireEvent.click(await screen.findByRole("button", { expanded: false, name: /Work ·/ }));
    const reads = () => invokeMock.mock.calls.filter(([command]) => command === "read_project").length;
    const before = reads();
    fireEvent.click(screen.getByRole("button", { name: "Linear account" }));
    fireEvent.click(screen.getByRole("option", { name: "Side" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("set_project_integration_account", {
        projectName: "key-alpha",
        id: "linear-id",
        connectionId: "acc-2",
      }),
    );
    await waitFor(() => expect(reads()).toBeGreaterThan(before));
  });

  it("locks the integration's server on the MCP tab, and a save keeps the integration", async () => {
    await openEditor();
    await openTab("MCP");
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    const row = screen.getByText("own-server").closest(".group") as HTMLElement;
    fireEvent.click(within(row).getByTitle("Remove"));
    const saved = await waitFor(
      () => {
        const call = invokeMock.mock.calls.find(([command]) => command === "save_project");
        expect(call).toBeDefined();
        return JSON.parse((call![1] as NonNullable<InvokeArgs>).data as string) as Project;
      },
      { timeout: 4000 },
    );
    expect(saved.mcp_servers).toEqual(["linear-work"]);
    const { mcp_servers: _, pending_integrations: __, ...kept } = STORED;
    expect(saved).toMatchObject(kept);
  });
});
