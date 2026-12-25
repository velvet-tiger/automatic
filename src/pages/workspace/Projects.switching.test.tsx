/** The project editor while another project opens, and when that project cannot be read. */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { ask } from "@tauri-apps/plugin-dialog";
import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { deferred } from "../../test/integrationFixtures";
import { EDITOR_ROUTES } from "../../test/projectEditorRoutes";
import Projects from "./Projects";
import { emptyProject } from "./projects/helpers";
import type { Project } from "./projects/types";

const DAMAGED = "'/tmp/alpha/.automatic.json' is not valid JSON";

/** Alpha and beta, stored. `damaged` holds the keys of projects whose file cannot be read. */
function backend() {
  const project = (name: string): Project => ({
    ...emptyProject(name),
    directory: `/tmp/${name}`,
    local_key: `key-${name}`,
    agents: ["claude"],
    skills: [`${name}-skill`],
  });
  const stored: Record<string, Project> = { "key-alpha": project("alpha"), "key-beta": project("beta") };
  const damaged = new Set<string>();
  const read = (args: InvokeArgs) => {
    const key = String(args!.name);
    return damaged.has(key) || !stored[key] ? Promise.reject(DAMAGED) : JSON.stringify(stored[key]);
  };
  mockInvoke({
    ...EDITOR_ROUTES,
    get_project_summaries: () =>
      Object.values(stored).map((p) => ({ name: p.name, local_key: p.local_key, id: p.name, directory: p.directory })),
    list_integrations: [],
    get_skills: ["alpha-skill", "beta-skill"].map((name) => ({ name, sources: [] })),
    read_skill: "# A skill",
    read_project: read,
    autodetect_project_dependencies: read,
    delete_project: (args: InvokeArgs) => {
      delete stored[String(args!.name)];
      return null;
    },
    save_project: (args: InvokeArgs) => {
      stored[String(args!.name)] = JSON.parse(String(args!.data)) as Project;
      return String(args!.name);
    },
  });
  return { stored, damaged };
}

/** Holds the reply to the first call of `command` for a project. The backend still acts on it at once. */
const hold = (command: string, project: string) => {
  const held = deferred<void>();
  const answer = invokeMock.getMockImplementation()!;
  let used = false;
  invokeMock.mockImplementation(async (name: string, args: InvokeArgs) => {
    const match = !used && name === command && args?.name === `key-${project}`;
    if (match) used = true;
    const reply = await answer(name, args);
    if (match) await held.promise;
    return reply;
  });
  return { release: () => act(async () => held.resolve()), used: () => waitFor(() => expect(used).toBe(true)) };
};

const saves = (project: string) =>
  invokeMock.mock.calls
    .filter(([command, args]) => command === "save_project" && (args as InvokeArgs)?.name === `key-${project}`)
    .map(([, args]) => JSON.parse(String((args as InvokeArgs)!.data)) as Project);
const title = (name: string) => screen.findByRole("heading", { level: 1, name });
const alert = () => screen.findByRole("alert");
const tab = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));
const quiet = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 60))));

let view: ReturnType<typeof renderProjects> | null = null;
/** Asks for a project as a click in the sidebar does: the request is there for one render. */
const select = (name: string) => {
  if (!view) {
    view = renderProjects({ initialProject: `key-${name}` });
    return;
  }
  view.rerender(<Projects initialProject={null} />);
  view.rerender(<Projects initialProject={`key-${name}`} />);
};
/** Nothing on the page shows beta's data, or acts on a project's data. */
const expectNothingOfBeta = () => {
  expect(screen.queryByRole("heading", { level: 1, name: "beta" })).toBeNull();
  expect(screen.queryByText("/tmp/beta")).toBeNull();
  expect(screen.queryByText("beta-skill")).toBeNull();
  for (const name of ["Skills", "Rules", "MCP", "Configuration", "Rebuild", "Save", "Open in editor", "In Sync", "Sync Configs"]) {
    expect(screen.queryByRole("button", { name }), name).toBeNull();
  }
};
const openSettings = async () => {
  await tab("Configuration");
  await tab("Settings");
};
const ignoreSwitch = () => screen.findByRole("switch", { name: "Manage .gitignore for this project" });
const readOnlySwitch = () => screen.findByRole("switch", { name: "Read only for new checkouts" });

describe("Project editor when another project opens", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    vi.mocked(ask).mockReset().mockResolvedValue(true);
  });
  afterEach(async () => {
    await quiet();
    cleanup();
    view = null;
  });

  it("shows only the error of a project that cannot be read, and then its own data", async () => {
    const { stored, damaged } = backend();
    damaged.add("key-alpha");
    const before = structuredClone(stored);
    select("beta");
    await title("beta");
    await tab("Skills");
    await screen.findByText("beta-skill");

    select("alpha");
    expect(await alert()).toHaveTextContent(DAMAGED);
    await title("alpha");
    expectNothingOfBeta();

    // The file is repaired, and alpha is not selected again.
    damaged.clear();
    expectNothingOfBeta();
    act(() => void window.dispatchEvent(new CustomEvent("profiles-updated")));
    await quiet();
    expect(saves("alpha")).toEqual([]);
    expect(stored).toEqual(before);
  });

  it("opens the project with its own data on Try again", async () => {
    const { stored, damaged } = backend();
    damaged.add("key-alpha");
    select("beta");
    await title("beta");
    await tab("Skills");
    select("alpha");
    await alert();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await alert()).toHaveTextContent(DAMAGED);

    damaged.clear();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("alpha-skill")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText("beta-skill")).toBeNull();
    await openSettings();
    fireEvent.click(await ignoreSwitch());
    await waitFor(() => expect(stored["key-alpha"]).toMatchObject({ manage_gitignore: true, directory: "/tmp/alpha", skills: ["alpha-skill"] }));
    expect(stored["key-beta"]!.directory).toBe("/tmp/beta");
  });

  it("reads the project again when it is selected again", async () => {
    const { damaged } = backend();
    damaged.add("key-alpha");
    select("beta");
    await title("beta");
    await tab("Skills");
    select("alpha");
    await alert();
    damaged.clear();
    select("alpha");
    expect(await screen.findByText("alpha-skill")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("can remove a project that cannot be read", async () => {
    const { damaged } = backend();
    damaged.add("key-alpha");
    select("beta");
    await title("beta");
    select("alpha");
    await alert();
    fireEvent.click(screen.getByRole("button", { name: "Remove project" }));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("delete_project", { name: "key-alpha" }));
    expect(vi.mocked(ask).mock.calls[0]![0]).toContain('Remove project "alpha" from');
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("shows nothing of the old project while the new one is read slowly", async () => {
    backend();
    select("beta");
    await title("beta");
    await tab("Skills");
    await screen.findByText("beta-skill");
    const slow = hold("autodetect_project_dependencies", "alpha");
    select("alpha");
    await slow.used();
    expectNothingOfBeta();
    expect(screen.getByText("Loading alpha…")).toBeInTheDocument();
    await slow.release();
    expect(await screen.findByText("alpha-skill")).toBeInTheDocument();
    expect(saves("alpha")).toEqual([]);
  });

  it("saves an edit made directly before the switch to its own project", async () => {
    const { stored } = backend();
    select("beta");
    await title("beta");
    await openSettings();
    const toggle = await ignoreSwitch();
    act(() => {
      fireEvent.click(toggle);
      select("alpha");
    });
    await title("alpha");
    await waitFor(() => expect(stored["key-beta"]!.manage_gitignore).toBe(true));
    await quiet();
    expect(saves("beta")).toHaveLength(1);
    expect(saves("alpha")).toEqual([]);
  });

  it.each(["alpha", null])("saves an edit that waits for the save before it, after a move to %s", async (next) => {
    const { stored } = backend();
    select("beta");
    await title("beta");
    await openSettings();
    const saving = hold("save_project", "beta");
    fireEvent.click(await ignoreSwitch());
    await saving.used();
    fireEvent.click(await readOnlySwitch());
    if (next !== null) select(next);
    else view!.rerender(<Projects resetKey={1} />);
    await quiet();
    await saving.release();
    await waitFor(() => expect(stored["key-beta"]).toMatchObject({ manage_gitignore: true, read_only: true, directory: "/tmp/beta" }));
    await quiet();
    expect(saves("beta")).toHaveLength(2);
    expect(saves("alpha")).toEqual([]);
  });

  it("shows the edit on the way back, although its save is slow", async () => {
    const { stored } = backend();
    select("beta");
    await title("beta");
    await openSettings();
    const saving = hold("save_project", "beta");
    fireEvent.click(await ignoreSwitch());
    await saving.used();
    fireEvent.click(await readOnlySwitch());
    select("alpha");
    await title("alpha");
    select("beta");
    await quiet();
    await saving.release();
    await title("beta");
    expect(await readOnlySwitch()).toBeChecked();
    expect(stored["key-beta"]!.read_only).toBe(true);
  });

  it("does not bring back a project that is removed with an edit waiting", async () => {
    const { stored } = backend();
    select("beta");
    await title("beta");
    await openSettings();
    const saving = hold("save_project", "beta");
    fireEvent.click(await ignoreSwitch());
    await saving.used();
    fireEvent.click(await readOnlySwitch());
    delete stored["key-beta"];
    act(() => void window.dispatchEvent(new CustomEvent("project-removed", { detail: { name: "beta", local_key: "key-beta" } })));
    await saving.release();
    await quiet();
    expect(saves("beta")).toHaveLength(1);
    expect(stored["key-beta"]).toBeUndefined();
  });

  it("closes a question about the old project", async () => {
    backend();
    const reply = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) =>
      name === "preview_rebuild_project"
        ? Promise.resolve(JSON.stringify({ categories: [], instruction_files: [], notes: [] }))
        : reply(name, args),
    );
    select("beta");
    await title("beta");
    fireEvent.click(await screen.findByRole("button", { name: "Rebuild" }));
    const question = await screen.findByText(/^Rebuild will replace/);
    select("alpha");
    await title("alpha");
    await quiet();
    expect(question).not.toBeInTheDocument();
  });

  it("drops the copy from the list when the project cannot be read any more", async () => {
    const { damaged } = backend();
    view = renderProjects();
    const card = await screen.findByRole("button", { name: /alpha/ });
    damaged.add("key-alpha");
    fireEvent.click(card);
    expect(await alert()).toHaveTextContent(DAMAGED);
    await title("alpha");
    expect(screen.queryByRole("button", { name: "Skills" })).toBeNull();
    expect(screen.queryByText("/tmp/alpha")).toBeNull();
  });

  it("does not save an unfinished draft on leaving", async () => {
    const { stored } = backend();
    stored["key-alpha"]!.custom_skills = [{ name: "alpha-own", content: "x" }];
    select("beta");
    await title("beta");
    await tab("Skills");
    fireEvent.click(await screen.findByRole("button", { name: "Add Skill" }));
    await screen.findByDisplayValue("new-skill");
    select("alpha");
    await title("alpha");
    await quiet();
    expect(saves("beta")).toEqual([]);
    expect(stored["key-beta"]!.custom_skills ?? []).toEqual([]);
    // Its editor does not stay open over alpha's own skill.
    expect(await screen.findByText("alpha-own")).toBeInTheDocument();
    expect(screen.queryByDisplayValue("new-skill")).toBeNull();
    await openSettings();
    fireEvent.click(await ignoreSwitch());
    await waitFor(() => expect(saves("alpha")).toHaveLength(1));
  });

  it("moves to a project's key when it was opened by name before it had one", async () => {
    const { stored } = backend();
    // The backfill at startup gives the project its key after the list is read.
    let lists = 0;
    const summaries = () => [{ name: "alpha", local_key: lists++ < 2 ? "" : "key-alpha", id: "alpha", directory: "/tmp/alpha" }];
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) => {
      if (name === "get_project_summaries") return Promise.resolve(summaries());
      return answer(name, args?.name === "alpha" ? { ...args, name: "key-alpha" } : args);
    });
    view = renderProjects({ initialProject: "alpha" });
    await title("alpha");
    await openSettings();
    fireEvent.click(await ignoreSwitch());
    await waitFor(() => expect(saves("alpha")).toHaveLength(1));
    expect(stored["key-alpha"]!.manage_gitignore).toBe(true);
  });

  it("saves a new project under its own key after a step back in the wizard", async () => {
    const { stored } = backend();
    const answer = invokeMock.getMockImplementation()!;
    let drafts = 0;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) => {
      if (name === "open_directory_dialog") return Promise.resolve("/tmp/fresh");
      if (name === "inspect_project_directory") return Promise.resolve({ kind: "Available" });
      if (name === "save_project" && args?.creating) {
        drafts += 1;
        const key = `key-draft-${drafts}`;
        stored[key] = { ...(JSON.parse(String(args.data)) as Project), local_key: key };
        return Promise.resolve(key);
      }
      return answer(name, args);
    });
    // Continue is there from the start, but disabled until the folder is known.
    const clickContinue = async () => {
      await waitFor(() => expect(screen.getByRole("button", { name: "Continue" })).toBeEnabled());
      fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    };
    view = renderProjects();
    await screen.findByRole("button", { name: /alpha/ });
    act(() => void window.dispatchEvent(new CustomEvent("create-project")));
    fireEvent.click(await screen.findByRole("button", { name: "Browse" }));
    await clickContinue();
    fireEvent.click(await screen.findByRole("button", { name: "Back" }));
    await screen.findByRole("button", { name: "Browse" });
    await clickContinue();
    await screen.findByRole("button", { name: "Back" });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await title("fresh");
    await tab("Skills");
    expect(saves("draft-2")).toHaveLength(1);
    expect(saves("draft-2")[0]).toMatchObject({ name: "fresh", directory: "/tmp/fresh", local_key: "key-draft-2" });
    expect(stored["key-draft-1"]).toBeUndefined();
    expect(screen.queryByText(/Failed to save/)).toBeNull();
  });
});
