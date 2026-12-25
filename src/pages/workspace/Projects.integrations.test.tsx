/** The project editor's Integrations tab, and what a save sends back about integrations. */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { resetIntegrationChanges } from "../../lib/projectIntegrationChanges";
import { account, deferred, integration } from "../../test/integrationFixtures";
import { IntegrationProjects } from "./integrations/IntegrationProjects";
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

const provided = (project: Project) =>
  Object.values(project.integration_contributions ?? {}).flatMap((contribution) => contribution.mcp_servers ?? []);

/**
 * What the engine stores for a save. It takes the integrations from storage,
 * drops a server that only the sent record names, and adds the stored ones back.
 */
function savedOver(stored: Project, sent: Project): Project {
  const now = provided(stored);
  const own = stored.mcp_servers.filter((name) => !now.includes(name));
  const released = provided(sent).filter((name) => !now.includes(name) && !own.includes(name));
  const kept = sent.mcp_servers.filter((name) => !released.includes(name));
  return {
    ...sent,
    integrations: stored.integrations,
    integration_contributions: stored.integration_contributions,
    mcp_servers: [...new Set([...kept, ...now])],
  };
}

/** Two projects in a backend that saves as the engine does. */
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
      stored[key] = savedOver(stored[key]!, sent);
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
const servers = (key: string, stored: Record<string, Project>) => stored[key]!.mcp_servers;
/** Holds the reply to the first call of `command` that `match` accepts. The backend still acts on it at once. */
const holdReply = (command: string, match: (args: InvokeArgs) => boolean = () => true) => {
  const held = deferred<void>();
  const answer = invokeMock.getMockImplementation()!;
  let used = false;
  invokeMock.mockImplementation(async (name: string, args: InvokeArgs) => {
    const hold = !used && name === command && match(args);
    if (hold) used = true;
    const reply = await answer(name, args);
    if (hold) await held.promise;
    return reply;
  });
  return { release: () => act(async () => held.resolve()), used: () => used };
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

  it("saves an edit while a command runs, and shows both once it ends", async () => {
    const { stored, command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two"]));

    await act(async () => command.resolve());
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    expect(screen.queryByText("own-one")).toBeNull();
    expect(stored["key-alpha"]).toMatchObject({ mcp_servers: ["own-two", "linear-work"], integrations: ["linear-id"] });
  });

  it("saves every edit of a command that never returns, the last one last", async () => {
    const { stored } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    const first = holdReply("save_project");
    await removeServer("own-one");
    await waitFor(() => expect(first.used()).toBe(true));
    await removeServer("own-two");
    await first.release();
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual([]));
    await quiet();
    expect(servers("key-alpha", stored)).toEqual([]);
    expect(screen.queryByText("own-two")).toBeNull();
  });

  it("does not bring back the server of a removed integration when an older copy is saved after it", async () => {
    const { stored, command, attachBeforehand } = backend();
    attachBeforehand();
    await openProject("alpha");
    await openTab("Integrations");
    fireEvent.click(await screen.findByRole("button", { name: "Remove Linear" }));
    await openTab("MCP");
    // The refresh after the command never gets to the editor before the edit.
    holdReply("read_project");
    await act(async () => command.resolve());
    await removeServer("own-one");
    await waitFor(() => expect(saves()).toHaveLength(1));
    // The engine releases the server because the older copy still names its integration.
    expect(JSON.parse((saves()[0]![1] as { data: string }).data)).toMatchObject({
      mcp_servers: ["own-two", "linear-work"],
      integration_contributions: { "linear-id": { mcp_servers: ["linear-work"] } },
    });
    await waitFor(() => expect(screen.queryByText("linear-work")).toBeNull());
    expect(stored["key-alpha"]).toMatchObject({ mcp_servers: ["own-two"], integrations: [] });
  });

  it("leaves an unsaved edit alone when a command ends, and reads the project again after its save", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    // The read after the save gets its answer from before the command ended.
    const reread = holdReply("read_project");
    await removeServer("own-one");
    await waitFor(() => expect(reread.used()).toBe(true));
    await act(async () => command.resolve());
    await quiet();
    expect(screen.queryByText("own-one")).toBeNull();
    expect(screen.queryByText("Integration: Linear")).toBeNull();

    await reread.release();
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    expect(screen.queryByText("own-one")).toBeNull();
  });

  it("keeps an edit made while the project is read again", async () => {
    const { stored, command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    const refresh = holdReply("read_project");
    await act(async () => command.resolve());
    await waitFor(() => expect(refresh.used()).toBe(true));
    const saving = holdReply("save_project");
    await removeServer("own-one");
    await refresh.release();
    await quiet();
    expect(screen.queryByText("own-one")).toBeNull();
    await saving.release();
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    expect(screen.queryByText("own-one")).toBeNull();
  });

  it("saves another project's edit while a command runs, and stays on that project", async () => {
    const { stored, command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    await removeServer("own-one");
    await openProject("beta");
    await openTab("MCP");
    await removeServer("beta-server");
    await waitFor(() => expect(servers("key-beta", stored)).toEqual([]));

    await act(async () => command.resolve());
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
    await quiet();
    expect(screen.getByRole("heading", { level: 1, name: "beta" })).toBeInTheDocument();
    expect(screen.queryByText("own-two")).toBeNull();
    expect(stored["key-beta"]).toMatchObject({ name: "beta", mcp_servers: [], integrations: [] });
  });

  it("shows a saved edit when the project is opened again during a command, and the next edit keeps it", async () => {
    const { stored } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    await removeServer("own-one");
    await openProject("beta");
    await openProject("alpha");
    await openTab("MCP");
    expect(await screen.findByText("own-two")).toBeInTheDocument();
    expect(screen.queryByText("own-one")).toBeNull();
    await removeServer("own-two");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual([]));
  });

  it("shows a change made from the Library in the open editor", async () => {
    const { command } = backend();
    await openProject("alpha");
    await openTab("MCP");
    await screen.findByText("own-one");
    const library = render(
      <IntegrationProjects
        item={integration({ connections: [account("acc-1", "Work")], projects: [] })}
        summaries={[{ name: "alpha", local_key: "key-alpha", id: "id-alpha", directory: "/tmp/alpha" }]}
        summariesError={null}
        onRetrySummaries={async () => {}}
        projectName={(_, name) => name}
        onChanged={async () => {}}
      />,
    );
    const page = within(library.container);
    fireEvent.click(page.getByRole("button", { name: "Project to add this integration to" }));
    fireEvent.click(await screen.findByRole("option", { name: "alpha" }));
    fireEvent.click(page.getByRole("button", { name: "Add" }));
    expect(page.getByRole("button", { name: "Add" })).toBeDisabled();
    await act(async () => command.resolve());
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
  });

  it.each(["autodetect_project_dependencies", "read_project"])(
    "keeps the project opened last when an earlier %s answers late",
    async (command) => {
      backend();
      const slow = holdReply(command, (args) => args?.name === "key-alpha");
      view = renderProjects({ initialProject: "key-alpha" });
      await waitFor(() => expect(slow.used()).toBe(true));
      await openProject("beta");
      await slow.release();
      await quiet();
      expect(screen.getByRole("heading", { level: 1, name: "beta" })).toBeInTheDocument();
    },
  );

  it("keeps the project opened last when a reload of an earlier one answers late", async () => {
    backend();
    await openProject("alpha");
    const slow = holdReply("read_project", (args) => args?.name === "key-alpha");
    act(() => void window.dispatchEvent(new CustomEvent("profiles-updated")));
    await waitFor(() => expect(slow.used()).toBe(true));
    await openProject("beta");
    await slow.release();
    await quiet();
    expect(screen.getByRole("heading", { level: 1, name: "beta" })).toBeInTheDocument();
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
    const slow = holdReply("autodetect_project_dependencies");
    view!.rerender(<Projects initialProject="key-alpha" />);
    await quiet();
    await act(async () => command.resolve());
    await quiet();
    await slow.release();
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
