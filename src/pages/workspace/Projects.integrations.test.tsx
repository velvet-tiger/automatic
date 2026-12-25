/** The project editor's Integrations tab, and what a save sends back about integrations. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { changeProjectIntegrations, resetIntegrationChanges } from "../../lib/projectIntegrationChanges";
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

/**
 * Two projects in a backend that behaves as the engine does. Saves and
 * integration commands share one lock. Reads do not take it, so a read during
 * a command returns the old state. A command writes the project first, once
 * `halfway` or `command` settles, and the agent files last.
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
  /** The servers in each project's agent files, which autodetection reads. */
  const files: Record<string, string[]> = {};
  const command = deferred<void>();
  const halfway = deferred<void>();
  commands.push(command);
  let lock: Promise<unknown> = Promise.resolve();
  const inLock = <T,>(work: () => T | Promise<T>): Promise<T> => {
    const run = lock.then(work);
    lock = run.catch(() => {});
    return run;
  };
  const change = (args: InvokeArgs, next: Partial<Project>, servers: (list: string[]) => string[]) =>
    inLock(async () => {
      const key = String(args!.projectName);
      files[key] ??= stored[key]!.mcp_servers;
      await Promise.race([command.promise, halfway.promise]);
      stored[key] = { ...stored[key]!, ...next, mcp_servers: servers(stored[key]!.mcp_servers) };
      await command.promise;
      files[key] = stored[key]!.mcp_servers;
    });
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
    autodetect_project_dependencies: (args: InvokeArgs) => {
      const project = stored[String(args!.name)]!;
      return JSON.stringify({ ...project, mcp_servers: [...new Set([...project.mcp_servers, ...(files[String(args!.name)] ?? [])])] });
    },
    get_project_file_info: JSON.stringify([{ filename: "CLAUDE.md", agents: ["Claude Code"], exists: true }]),
    read_project_file: "Old text",
    save_project_file: null,
    save_project_docs_raw: null,
    attach_integration_to_project: (args: InvokeArgs) => change(args, linear, (list) => [...list, "linear-work"]),
    detach_integration_from_project: (args: InvokeArgs) =>
      change(args, none, (list) => list.filter((name) => name !== "linear-work")),
    save_project: (args: InvokeArgs) =>
      inLock(() => {
        const key = String(args!.name);
        stored[key] = savedOver(stored[key]!, JSON.parse(String(args!.data)) as Project);
        files[key] = stored[key]!.mcp_servers;
        return key;
      }),
  });
  const attachBeforehand = () => {
    stored["key-alpha"] = { ...stored["key-alpha"]!, ...linear, mcp_servers: ["own-one", "own-two", "linear-work"] };
  };
  return { stored, command, halfway, attachBeforehand };
}

/** Every command a test started, so that none is left holding a project's save turn. */
const commands: ReturnType<typeof deferred<void>>[] = [];

const saves = () => invokeMock.mock.calls.filter(([command]) => command === "save_project");
let view: ReturnType<typeof renderProjects> | null = null;
/** Opens a project as the sidebar does. The editor stays mounted between projects. */
const openProject = async (name: string) => {
  const initialProject = `key-${name}`;
  if (view) view.rerender(<Projects initialProject={initialProject} />);
  else view = renderProjects({ initialProject });
  await screen.findByRole("heading", { level: 1, name });
};
const isLocked = (element: Element) => element.closest("[inert]") !== null;
/** Clicks as a user can. jsdom delivers events inside an `inert` area, and a browser does not. */
const click = (element: HTMLElement) => {
  if (!isLocked(element)) fireEvent.click(element);
};
const removeServer = async (name: string) => {
  const row = (await screen.findByText(name)).closest(".group") as HTMLElement;
  click(within(row).getByTitle("Remove"));
};
const LOCKED = /^Updating Linear…/;
const unlocked = () => waitFor(() => expect(screen.queryByText(LOCKED)).toBeNull());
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
  afterEach(async () => {
    await act(async () => commands.splice(0).forEach((command) => command.resolve()));
    await quiet();
    cleanup();
    view = null;
    resetIntegrationChanges();
    vi.useRealTimers();
  });

  it("takes no edits on any tab until the project has been read again", async () => {
    const { command, stored } = backend();
    // Each of these puts a notice with actions above the tabs.
    stored["key-alpha"] = {
      ...stored["key-alpha"]!,
      directory_missing: true,
      local_awaiting_confirmation: true,
      pending_profiles: ["team"],
      pending_contexts: ["handbook"],
    };
    await openProject("alpha");
    const notices = await screen.findByRole("region", { name: "Needs attention" });
    const actions = () => within(notices).getAllByRole("button");
    expect(actions().length).toBeGreaterThan(4);
    await attach();
    expect(await screen.findByText(LOCKED)).toBeInTheDocument();
    expect(screen.getByText(LOCKED).closest("[role=status]")).not.toBeNull();
    const sent = invokeMock.mock.calls.length;
    for (const action of actions()) {
      expect(isLocked(action), action.textContent ?? "").toBe(true);
      click(action);
    }
    await quiet();
    const reading = /^(get|list|read|check|evaluate|groups_for)_/;
    expect(invokeMock.mock.calls.slice(sent).filter(([name]) => !reading.test(name))).toEqual([]);
    for (const name of ["Remove project", "In Sync", "Rebuild", "Attach Profile"]) {
      await openTab("Summary");
      expect(isLocked(await screen.findByRole("button", { name }))).toBe(true);
    }
    expect(isLocked(screen.getByRole("heading", { level: 1 }))).toBe(true);
    const tabs = ["Summary", "Instructions", "Rules", "Skills", "Integrations", "MCP", "Agents", "Commands", "Hooks", "Contexts", "Documentation", "Configuration", "Tools", "Groups", "Profiles", "Settings", "Memory", "Activity", "Insights"];
    for (const name of tabs) {
      const tab = screen.getAllByRole("button", { name: new RegExp(`^${name}`) }).find((button) => !isLocked(button));
      expect(tab, name).toBeDefined();
      fireEvent.click(tab!);
      const body = document.querySelector("[tabindex='-1'][inert]");
      expect(body?.childElementCount, name).toBeGreaterThan(0);
      // Tabs can still be changed, and nothing else in the project can be used.
      const usable = [...document.querySelectorAll<HTMLElement>("input, textarea, select, [title=Remove]")];
      expect(usable.filter((element) => !isLocked(element)), name).toEqual([]);
    }
    fireEvent.click(screen.getByRole("button", { name: "Close and return to previous view" }));
    await openTab("MCP");
    await removeServer("own-one");
    await act(async () => command.resolve());
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    await unlocked();
    expect(saves()).toEqual([]);
    expect(document.querySelector("[inert]")).toBeNull();
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
  });

  it("starts only once a save that runs has ended, and keeps what it saved", async () => {
    const { command, stored } = backend();
    stored["key-alpha"] = { ...stored["key-alpha"]!, custom_skills: [{ name: "old-skill", content: "x" }] };
    await openProject("alpha");
    await openTab("Skills");
    const saving = holdReply("save_project");
    // Deleting a project skill saves on its own, and never marks the project as edited.
    fireEvent.click(await screen.findByTitle("Delete"));
    await waitFor(() => expect(saving.used()).toBe(true));
    await openTab("Integrations");
    fireEvent.click(await screen.findByRole("button", { name: "Add from Library" }));
    fireEvent.click(await screen.findByRole("button", { name: /^Linear/ }));
    await quiet();
    expect(invokeMock).not.toHaveBeenCalledWith("attach_integration_to_project", expect.anything());
    expect(screen.getByText(/^Waiting for this project's changes/)).toBeInTheDocument();
    await saving.release();
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("attach_integration_to_project", expect.anything()));
    await act(async () => command.resolve());
    await unlocked();
    await openTab("MCP");
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
    expect(stored["key-alpha"]!.custom_skills ?? []).toEqual([]);
  });

  it("does not start while instruction text typed meanwhile is not saved", async () => {
    const { command, stored } = backend();
    stored["key-alpha"] = { ...stored["key-alpha"]!, custom_skills: [{ name: "old-skill", content: "x" }] };
    await openProject("alpha");
    await openTab("Skills");
    const saving = holdReply("save_project");
    fireEvent.click(await screen.findByTitle("Delete"));
    await openTab("Integrations");
    fireEvent.click(await screen.findByRole("button", { name: "Add from Library" }));
    fireEvent.click(await screen.findByRole("button", { name: /^Linear/ }));
    await openTab("Instructions");
    click(await screen.findByRole("button", { name: /Edit/ }));
    fireEvent.change(await screen.findByDisplayValue("Old text"), { target: { value: "New text" } });
    await saving.release();
    await quiet();
    await quiet();
    expect(invokeMock).not.toHaveBeenCalledWith("attach_integration_to_project", expect.anything());
    expect(screen.getByDisplayValue("New text")).toBeInTheDocument();

    const saveButtons = screen.getAllByRole("button", { name: "Save" });
    click(saveButtons[saveButtons.length - 1]!);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("attach_integration_to_project", expect.anything()));
    expect(invokeMock).toHaveBeenCalledWith("save_project_file", expect.objectContaining({ content: "New text" }));
    await act(async () => command.resolve());
    await unlocked();
  });

  it("keeps a skill saved after an attach, which the project's next save must not drop", async () => {
    const { command, stored } = backend();
    stored["key-alpha"] = { ...stored["key-alpha"]!, custom_skills: [{ name: "old-skill", content: "x" }] };
    await openProject("alpha");
    await attach();
    await openTab("Skills");
    const reread = holdReply("read_project");
    await act(async () => command.resolve());
    await waitFor(() => expect(reread.used()).toBe(true));
    // The project is being read again. An edit made now would not be in that read.
    click(await screen.findByTitle("Delete"));
    await quiet();
    expect(saves()).toEqual([]);
    await reread.release();
    await unlocked();
    click(await screen.findByTitle("Delete"));
    await waitFor(() => expect(saves()).toHaveLength(1));
    await openTab("MCP");
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
    expect(stored["key-alpha"]!.custom_skills ?? []).toEqual([]);
  });

  it("does not add a removed server back when the project is opened while it is removed", async () => {
    const { command, halfway, stored, attachBeforehand } = backend();
    attachBeforehand();
    await openProject("alpha");
    await openTab("Integrations");
    fireEvent.click(await screen.findByRole("button", { name: "Remove Linear" }));
    await screen.findByText(LOCKED);
    await openProject("beta");
    expect(screen.queryByText(LOCKED)).toBeNull();
    // The project no longer names the server, and its agent files still do.
    await act(async () => halfway.resolve());
    const detections = () => invokeMock.mock.calls.filter(([name, args]) => name === "autodetect_project_dependencies" && args?.name === "key-alpha").length;
    const before = detections();
    view!.rerender(<Projects initialProject="key-alpha" />);
    expect(await screen.findByText(LOCKED)).toBeInTheDocument();
    await quiet();
    expect(detections()).toBe(before);
    expect(screen.queryByRole("heading", { level: 1 })).toBeNull();

    await act(async () => command.resolve());
    await screen.findByRole("heading", { level: 1, name: "alpha" });
    await openTab("MCP");
    expect(await screen.findByText("own-one")).toBeInTheDocument();
    expect(screen.queryByText("linear-work")).toBeNull();
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    expect(servers("key-alpha", stored)).toEqual(["own-one", "own-two"]);
  });

  it("takes no instruction text until the files have been read again, and then keeps it", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("Instructions");
    const files = holdReply("read_project_file");
    await act(async () => command.resolve());
    await waitFor(() => expect(files.used()).toBe(true));
    expect(isLocked(await screen.findByText("Old text"))).toBe(true);
    await files.release();
    await unlocked();
    click(await screen.findByRole("button", { name: /Edit/ }));
    fireEvent.change(await screen.findByDisplayValue("Old text"), { target: { value: "New text" } });
    await quiet();
    expect(screen.getByDisplayValue("New text")).toBeInTheDocument();
  });

  it("leaves other projects usable, and stays on the one that is open", async () => {
    const { command, stored } = backend();
    await openProject("alpha");
    await attach();
    await openProject("beta");
    expect(document.querySelector("[inert]")).toBeNull();
    await openTab("Integrations");
    expect(await screen.findByRole("button", { name: "Add from Library" })).toBeEnabled();
    await openTab("MCP");
    await removeServer("beta-server");
    await waitFor(() => expect(saves()).toHaveLength(1));

    await act(async () => command.resolve());
    await waitFor(() => expect(servers("key-beta", stored)).toEqual([]));
    await quiet();
    expect(screen.getByRole("heading", { level: 1, name: "beta" })).toBeInTheDocument();
    await openProject("alpha");
    await unlocked();
    await openTab("MCP");
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
  });

  it("opens again after a command that fails, and says why on its own project", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    await openProject("beta");
    await act(async () => command.reject("The folder is missing."));
    await openTab("Integrations");
    expect(screen.queryByRole("alert")).toBeNull();
    await openProject("alpha");
    await openTab("Integrations");
    expect(await screen.findByRole("alert")).toHaveTextContent("Linear could not be added: The folder is missing.");
    await unlocked();
    expect(document.querySelector("[inert]")).toBeNull();
  });

  it("stays locked when the project cannot be read again, until a new try succeeds", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    await openTab("MCP");
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) =>
      name === "read_project" ? Promise.reject("disk error") : answer(name, args),
    );
    await act(async () => command.resolve());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The project could not be read again after the change to Linear: disk error.",
    );
    expect(isLocked(screen.getByText("own-one"))).toBe(true);
    invokeMock.mockImplementation(answer);
    click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    await waitFor(() => expect(isLocked(screen.getByText("own-one"))).toBe(false));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("locks a project that is changed from the Library, open or not", async () => {
    const { command } = backend();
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
    fireEvent.click(screen.getByRole("button", { name: "Project to add this integration to" }));
    fireEvent.click(await screen.findByRole("option", { name: "alpha" }));
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Add" })).toBeDisabled());
    library.unmount();

    view = renderProjects({ initialProject: "key-alpha" });
    expect(await screen.findByText(LOCKED)).toBeInTheDocument();
    await quiet();
    expect(screen.queryByRole("heading", { level: 1 })).toBeNull();
    await act(async () => command.resolve());
    await screen.findByRole("heading", { level: 1, name: "alpha" });
    await unlocked();
    await openTab("MCP");
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
  });

  it("keeps a save that lands while the project is read again", async () => {
    const { command, stored } = backend();
    // The folder picker was open before the change, and answers during the read after it.
    const picker = deferred<string>();
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) =>
      name === "open_directory_dialog" ? picker.promise : answer(name, args),
    );
    await openProject("alpha");
    fireEvent.click(screen.getByTitle("Click to change directory"));
    await attach();
    const reread = holdReply("read_project", (args) => args?.name === "key-alpha");
    await act(async () => command.resolve());
    await waitFor(() => expect(reread.used()).toBe(true));
    await act(async () => picker.resolve("/tmp/moved"));
    await quiet();
    await reread.release();
    await unlocked();
    expect(screen.getByTitle("Click to change directory")).toHaveTextContent("/tmp/moved");
    await openTab("MCP");
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
    expect(stored["key-alpha"]!.directory).toBe("/tmp/moved");
  });

  it("keeps a skill import that finishes while the project is read again", async () => {
    const { command, stored } = backend();
    stored["key-alpha"] = { ...stored["key-alpha"]!, custom_skills: [{ name: "old-skill", content: "x" }] };
    const download = deferred<void>();
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) => (name === "save_skill" ? download.promise : answer(name, args)));
    await openProject("alpha");
    await openTab("Skills");
    fireEvent.click(await screen.findByTitle("Import to global skill registry"));
    await attach();
    const reread = holdReply("read_project", (args) => args?.name === "key-alpha");
    await act(async () => command.resolve());
    await waitFor(() => expect(reread.used()).toBe(true));
    await act(async () => download.resolve());
    await quiet();
    await reread.release();
    await unlocked();
    await openTab("MCP");
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
    expect(stored["key-alpha"]).toMatchObject({ skills: ["old-skill"] });
    expect(stored["key-alpha"]!.custom_skills ?? []).toEqual([]);
  });

  it("gives the save turn back when the user leaves during a read that never returns", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    const hung = holdReply("read_project", (args) => args?.name === "key-alpha");
    await act(async () => command.resolve());
    await waitFor(() => expect(hung.used()).toBe(true));
    cleanup();
    const next = vi.fn(async () => {});
    await act(async () => void (await changeProjectIntegrations("key-alpha", "Linear", "Failed", next)));
    expect(next).toHaveBeenCalled();
  });

  it("keeps a link added before a slow read of the docs answers", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    const docs = holdReply("get_project_docs");
    await act(async () => command.resolve());
    await unlocked();
    await openTab("Documentation");
    fireEvent.click(await screen.findByRole("button", { name: "Links" }));
    fireEvent.click(await screen.findByRole("button", { name: "Add" }));
    fireEvent.change(await screen.findByPlaceholderText("https://docs.example.com/reference"), { target: { value: "https://example.com/guide" } });
    fireEvent.change(screen.getByPlaceholderText("What is this link useful for?"), { target: { value: "Guide" } });
    fireEvent.click(screen.getByRole("button", { name: "Add link" }));
    expect(await screen.findByText("https://example.com/guide")).toBeInTheDocument();
    await docs.release();
    await quiet();
    expect(screen.getByText("https://example.com/guide")).toBeInTheDocument();
  });

  it.each([
    "get_project_memories",
    "groups_for_project",
    "get_project_activity",
    "evaluate_project_recommendations",
    "get_project_docs",
  ])("unlocks although %s never answers", async (slow) => {
    const { command, stored } = backend();
    await openProject("alpha");
    await attach();
    const hung = holdReply(slow);
    await act(async () => command.resolve());
    await waitFor(() => expect(hung.used()).toBe(true));
    await unlocked();
    await openTab("MCP");
    expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    await removeServer("own-one");
    await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
  });

  it("does not show a project's late side data on the project opened after it", async () => {
    const { command } = backend();
    await openProject("alpha");
    await attach();
    const answer = invokeMock.getMockImplementation()!;
    const late: Record<string, unknown> = {
      groups_for_project: ["Alpha team"],
      get_project_docs: JSON.stringify({ "alpha-guide": { path: "alpha-guide.md", summary: "" } }),
      evaluate_project_recommendations: Array.from({ length: 7 }, (_, id) => ({ id, project: "key-alpha", title: `Alpha tip ${id}`, body: "", kind: "x", priority: "low", status: "pending", source: "x" })),
    };
    invokeMock.mockImplementation((name: string, args: InvokeArgs) =>
      name in late && (args?.project ?? args?.projectName ?? args?.name) === "key-alpha" ? Promise.resolve(late[name]) : answer(name, args),
    );
    const held = Object.keys(late).map((name) => holdReply(name, (args) => (args?.project ?? args?.projectName ?? args?.name) === "key-alpha"));
    await act(async () => command.resolve());
    await unlocked();
    await waitFor(() => expect(held.every((reply) => reply.used())).toBe(true));
    await openProject("beta");
    await quiet();
    for (const reply of held) await reply.release();
    await quiet();
    expect(screen.queryByText("Alpha team")).toBeNull();
    expect(screen.getByRole("button", { name: /^Insights/ })).toHaveTextContent(/^Insights$/);
    await openTab("Documentation");
    expect(screen.queryByText(/alpha-guide/)).toBeNull();
  });

  it.each(["read_project", "autodetect_project_dependencies", "get_project_file_info", "read_project_file"])(
    "reads the project again on Try again when %s never answers, and ignores its late reply",
    async (slow) => {
      const { command, stored } = backend();
      await openProject("alpha");
      await attach();
      await openTab("Instructions");
      vi.useFakeTimers({ shouldAdvanceTime: true });
      const hung = holdReply(slow, (args) => args?.name === "key-alpha");
      await act(async () => command.resolve());
      await waitFor(() => expect(hung.used()).toBe(true));
      expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
      await act(() => vi.advanceTimersByTimeAsync(30_000));
      expect(screen.getByText(/longer than usual/)).toBeInTheDocument();
      click(screen.getByRole("button", { name: "Try again" }));
      await unlocked();
      // The save turn is free again, so an edit saves.
      await openTab("MCP");
      await removeServer("own-one");
      await waitFor(() => expect(servers("key-alpha", stored)).toEqual(["own-two", "linear-work"]));
      await openTab("Instructions");
      click(await screen.findByRole("button", { name: /Edit/ }));
      fireEvent.change(await screen.findByDisplayValue("Old text"), { target: { value: "New text" } });
      await hung.release();
      await quiet();
      expect(screen.getByDisplayValue("New text")).toBeInTheDocument();
      await openTab("MCP");
      expect(screen.queryByText("own-one")).toBeNull();
      expect(await screen.findByText("Integration: Linear")).toBeInTheDocument();
    },
  );

  it("puts focus back in the project once it unlocks", async () => {
    const { command, attachBeforehand } = backend();
    attachBeforehand();
    await openProject("alpha");
    await openTab("Integrations");
    const remove = await screen.findByRole("button", { name: "Remove Linear" });
    remove.focus();
    fireEvent.click(remove);
    await screen.findByText(LOCKED);
    // A browser takes focus out of an `inert` area. jsdom does not.
    (document.activeElement as HTMLElement).blur();
    await act(async () => command.resolve());
    await unlocked();
    await waitFor(() => expect(document.activeElement).not.toBe(document.body));
    expect(document.activeElement).toHaveAttribute("tabindex", "-1");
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
