/** The project editor's Integrations tab, and what a save sends back about integrations. */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { resetIntegrationChanges } from "../../lib/projectIntegrationChanges";
import { account, deferred, integration } from "../../test/integrationFixtures";
import Projects from "./Projects";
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
    list_integrations: [
      integration({
        connections: [account("acc-1", "Work"), account("acc-2", "Side")],
        projects: [{ name: "alpha", local_key: "key-alpha", connection_id: "acc-1" }],
      }),
    ],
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

/**
 * Two projects in a backend that, like the real one, takes a project's
 * integrations from storage on every save.
 */
function backend() {
  const linear: Partial<Project> = {
    integrations: ["linear-id"],
    integration_contributions: { "linear-id": { mcp_servers: ["linear-work"] } },
    local_confirmed_integrations: ["linear-id"],
    local_integration_accounts: { "linear-id": "acc-1" },
  };
  const none: Partial<Project> = {
    integrations: [],
    integration_contributions: {},
    local_confirmed_integrations: [],
    local_integration_accounts: {},
  };
  const project = (name: string, extra: Partial<Project>) => ({
    ...emptyProject(name),
    directory: `/tmp/${name}`,
    local_key: `key-${name}`,
    agents: ["claude"],
    mcp_servers: ["own-one", "own-two"],
    ...extra,
  });
  const stored: Record<string, Project> = {
    "key-alpha": project("alpha", none),
    "key-beta": project("beta", { ...none, mcp_servers: ["beta-server"] }),
  };
  const command = deferred<void>();
  const change = async (args: InvokeArgs, next: Partial<Project>, servers: (list: string[]) => string[]) => {
    await command.promise;
    const key = String(args!.projectName);
    stored[key] = { ...stored[key]!, ...next, mcp_servers: servers(stored[key]!.mcp_servers) };
  };
  const read = (args: InvokeArgs) => JSON.stringify(stored[String(args!.name)]);
  mockInvoke({
    ...routes(),
    get_project_summaries: ["alpha", "beta"].map((name) => ({
      name,
      local_key: `key-${name}`,
      id: `id-${name}`,
      directory: `/tmp/${name}`,
    })),
    list_integrations: () => [
      integration({
        connections: [account("acc-1", "Work")],
        projects: Object.entries(stored)
          .filter(([, p]) => p.integrations?.includes("linear-id"))
          .map(([key, p]) => ({ name: p.name, local_key: key, connection_id: "acc-1" })),
      }),
    ],
    list_mcp_server_configs: ["own-one", "own-two", "linear-work", "beta-server"],
    read_project: read,
    autodetect_project_dependencies: read,
    attach_integration_to_project: (args: InvokeArgs) => change(args, linear, (list) => [...list, "linear-work"]),
    detach_integration_from_project: (args: InvokeArgs) =>
      change(args, none, (list) => list.filter((name) => name !== "linear-work")),
    save_project: (args: InvokeArgs) => {
      const key = String(args!.name);
      const sent = JSON.parse(String(args!.data)) as Project;
      const { integrations, integration_contributions } = stored[key]!;
      stored[key] = { ...sent, integrations, integration_contributions };
      return key;
    },
  });
  const attachBeforehand = () => {
    stored["key-alpha"] = { ...stored["key-alpha"]!, ...linear, mcp_servers: ["own-one", "own-two", "linear-work"] };
  };
  return { stored, command, attachBeforehand };
}

const saves = () => invokeMock.mock.calls.filter(([command]) => command === "save_project");
let view: ReturnType<typeof renderProjects> | null = null;
/** Opens a project as the sidebar does. The editor stays mounted between projects. */
const openProject = async (name: string) => {
  const initialProject = `key-${name}`;
  if (view) view.rerender(<Projects initialProject={initialProject} />);
  else view = renderProjects({ initialProject });
  await screen.findByRole("heading", { level: 1, name });
};
const removeServer = async (name: string) => {
  const row = (await screen.findByText(name)).closest(".group") as HTMLElement;
  fireEvent.click(within(row).getByTitle("Remove"));
};
const attach = async () => {
  await openTab("Integrations");
  fireEvent.click(await screen.findByRole("button", { name: "Add from Library" }));
  fireEvent.click(await screen.findByRole("button", { name: /^Linear/ }));
  await waitFor(() =>
    expect(invokeMock).toHaveBeenCalledWith("attach_integration_to_project", {
      projectName: "key-alpha",
      id: "linear-id",
      connectionId: "acc-1",
    }),
  );
};
/** Lets every read and save that is under way finish. */
const quiet = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 60))));

describe("Project editor while an integration changes", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });
  afterEach(() => {
    cleanup();
    view = null;
    resetIntegrationChanges();
  });

  it("saves edits made during an attach on top of it", async () => {
    const { stored, command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    await removeServer("own-one");
    await removeServer("own-two");
    await quiet();
    expect(saves()).toEqual([]);

    await act(async () => command.resolve());
    await waitFor(() => expect(stored["key-alpha"]!.mcp_servers).toEqual(["linear-work"]));
    await quiet();
    expect(stored["key-alpha"]).toMatchObject({ mcp_servers: ["linear-work"], integrations: ["linear-id"] });
    // The tab shows both the edit and what the integration brought.
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    expect(screen.queryByText("own-one")).toBeNull();
    for (const [, args] of saves()) {
      expect(JSON.parse((args as { data: string }).data)).toMatchObject({ integrations: ["linear-id"] });
    }
  });

  it("does not bring back the server of an integration that is being removed", async () => {
    const { stored, command, attachBeforehand } = backend();
    attachBeforehand();
    await openProject("alpha");
    await openTab("Integrations");
    fireEvent.click(await screen.findByRole("button", { name: "Remove Linear" }));
    await openTab("MCP");
    await removeServer("own-one");
    await act(async () => command.resolve());
    await waitFor(() => expect(saves().length).toBeGreaterThan(0));
    await quiet();
    expect(stored["key-alpha"]).toMatchObject({ mcp_servers: ["own-two"], integrations: [] });
    expect(screen.queryByText("linear-work")).toBeNull();
  });

  it("stays on the project the user has opened meanwhile, and saves both projects' edits", async () => {
    const { stored, command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    await removeServer("own-one");
    await openProject("beta");
    // A change to another project does not hold this one's saves.
    await openTab("MCP");
    await removeServer("beta-server");
    await waitFor(() => expect(stored["key-beta"]!.mcp_servers).toEqual([]));
    expect(saves().map(([, args]) => (args as { name: string }).name)).not.toContain("key-alpha");

    await act(async () => command.resolve());
    await waitFor(() => expect(stored["key-alpha"]!.mcp_servers).toEqual(["own-two", "linear-work"]));
    await quiet();
    expect(screen.getByRole("heading", { level: 1, name: "beta" })).toBeInTheDocument();
    expect(screen.queryByText("own-two")).toBeNull();
    expect(stored["key-beta"]).toMatchObject({ name: "beta", mcp_servers: [], integrations: [] });
  });

  it("keeps every autosaved edit when the user leaves before the change ends", async () => {
    const { stored, command } = backend();
    stored["key-alpha"] = { ...stored["key-alpha"]!, hooks: ["first-hook", "second-hook"] };
    await openProject("alpha");
    await attach();
    await openTab("Hooks");
    for (const name of ["first-hook", "second-hook"]) {
      const row = (await screen.findByText(name)).closest(".group") as HTMLElement;
      const buttons = within(row).getAllByRole("button");
      fireEvent.click(buttons[buttons.length - 1]!);
      await waitFor(() => expect(screen.queryByText(name)).toBeNull());
    }
    await openProject("beta");
    await act(async () => command.resolve());
    await waitFor(() => expect(stored["key-alpha"]!.hooks ?? []).toEqual([]));
    expect(stored["key-alpha"]).toMatchObject({ integrations: ["linear-id"] });
    expect(stored["key-alpha"]!.mcp_servers).toContain("linear-work");
  });

  it("shows the new state when the project is opened again while the change ends", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    await openProject("beta");
    // The second look at alpha reads it from before the change, and gets the reply after it.
    const slow = deferred<void>();
    const answer = invokeMock.getMockImplementation()!;
    let delayed = false;
    invokeMock.mockImplementation(async (command: string, args: InvokeArgs) => {
      const reply = await answer(command, args);
      if (command === "autodetect_project_dependencies" && !delayed) {
        delayed = true;
        await slow.promise;
      }
      return reply;
    });
    view!.rerender(<Projects initialProject="key-alpha" />);
    await quiet();
    await act(async () => command.resolve());
    await quiet();
    await act(async () => slow.resolve());
    await screen.findByRole("heading", { level: 1, name: "alpha" });
    await openTab("MCP");
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
  });

  it("keeps a running change and its failure with their own project", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    await openProject("beta");
    await openTab("Integrations");
    expect(await screen.findByRole("button", { name: "Add from Library" })).toBeEnabled();
    await openProject("alpha");
    await openTab("Integrations");
    expect(await screen.findByRole("button", { name: "Add from Library" })).toBeDisabled();
    await openProject("beta");
    await act(async () => command.reject("The folder is missing."));
    await openTab("Integrations");
    expect(screen.queryByRole("alert")).toBeNull();
    await openProject("alpha");
    await openTab("Integrations");
    expect(await screen.findByRole("alert")).toHaveTextContent("Linear could not be added: The folder is missing.");
  });

  it("saves an ordinary edit at once, exactly as it was made", async () => {
    const { stored } = backend();
    await openProject("alpha");
    await openTab("MCP");
    const before = structuredClone(stored["key-alpha"]!);
    await removeServer("own-one");
    await waitFor(() => expect(saves()).toHaveLength(1));
    await quiet();
    expect(saves()).toHaveLength(1);
    const { updated_at: _, ...saved } = stored["key-alpha"]!;
    const { updated_at: __, ...expected } = before;
    expect(saved).toMatchObject({ ...expected, mcp_servers: ["own-two"] });
  });
});
