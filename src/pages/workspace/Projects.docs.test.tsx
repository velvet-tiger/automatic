/** The project editor's Documentation tabs while docs load, fail and are saved. */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../../test/tauriMock";
import { renderProjects } from "../../test/renderProjects";
import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { deferred } from "../../test/integrationFixtures";
import { EDITOR_ROUTES } from "../../test/projectEditorRoutes";
import Projects from "./Projects";
import { emptyProject } from "./projects/helpers";

type Docs = Record<string, { path: string; summary: string }>;
const link = (name: string) => ({ path: `https://${name}.example`, summary: name });

/** Two projects, each with one saved link. */
function backend() {
  const docs: Record<string, Docs> = { "key-alpha": { a: link("alpha-link") }, "key-beta": { b: link("beta-link") } };
  const read = (args: InvokeArgs) => {
    const name = String(args!.name).replace("key-", "");
    return JSON.stringify({ ...emptyProject(name), directory: `/tmp/${name}`, local_key: `key-${name}`, agents: ["claude"] });
  };
  mockInvoke({
    ...EDITOR_ROUTES,
    get_project_summaries: ["alpha", "beta"].map((name) => ({ name, local_key: `key-${name}`, id: name, directory: `/tmp/${name}` })),
    list_integrations: [],
    read_project: read,
    autodetect_project_dependencies: read,
    get_project_docs: (args: InvokeArgs) => JSON.stringify(docs[String(args!.name)]),
    save_project_docs_raw: (args: InvokeArgs) => {
      docs[String(args!.name)] = JSON.parse(String(args!.content)) as Docs;
      return null;
    },
  });
  const names = (project: string) => Object.values(docs[`key-${project}`]!).map((entry) => entry.summary);
  return { docs, names };
}

/** Holds the reply to the first call of `command` for a project. The backend still acts on it at once. */
const hold = (command: string, project: string) => {
  const held = deferred<void>();
  const answer = invokeMock.getMockImplementation()!;
  let used = false;
  invokeMock.mockImplementation(async (name: string, args: InvokeArgs) => {
    const match = !used && name === command && (args?.name ?? args?.project) === `key-${project}`;
    if (match) used = true;
    const reply = await answer(name, args);
    if (match) await held.promise;
    return reply;
  });
  return { release: () => act(async () => held.resolve()), used: () => waitFor(() => expect(used).toBe(true)) };
};
/** Makes the next call of `command` fail. */
const failOnce = (command: string) => {
  const answer = invokeMock.getMockImplementation()!;
  let failed = false;
  invokeMock.mockImplementation((name: string, args: InvokeArgs) => {
    if (failed || name !== command) return answer(name, args);
    failed = true;
    return Promise.reject("disk error");
  });
};

let view: ReturnType<typeof renderProjects> | null = null;
const open = async (name: string) => {
  const initialProject = `key-${name}`;
  if (view) view.rerender(<Projects initialProject={initialProject} />);
  else view = renderProjects({ initialProject });
  await screen.findByRole("heading", { level: 1, name });
};
const openLinks = async () => {
  fireEvent.click(await screen.findByRole("button", { name: "Documentation" }));
  fireEvent.click(await screen.findByRole("button", { name: "Links" }));
};
const typeLink = async (name: string) => {
  fireEvent.click(await screen.findByRole("button", { name: "Add" }));
  fireEvent.change(await screen.findByPlaceholderText("https://docs.example.com/reference"), { target: { value: link(name).path } });
  fireEvent.change(screen.getByPlaceholderText("What is this link useful for?"), { target: { value: name } });
  fireEvent.click(screen.getByRole("button", { name: "Add link" }));
};
const reload = () => act(() => void window.dispatchEvent(new CustomEvent("profiles-updated")));
const quiet = () => act(async () => void (await new Promise((resolve) => setTimeout(resolve, 40))));

describe("Project documentation", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
  });
  afterEach(async () => {
    await quiet();
    cleanup();
    view = null;
  });

  it("keeps each project's docs apart when a reload of the first ends after the second has opened", async () => {
    const { names } = backend();
    await open("alpha");
    await openLinks();
    await screen.findByText("alpha-link");
    // The reload of alpha is still busy with its activity when beta opens.
    const activity = hold("get_project_activity", "alpha");
    reload();
    await activity.used();
    const betaDocs = hold("get_project_docs", "beta");
    await open("beta");
    await betaDocs.used();
    await activity.release();
    await quiet();
    expect(screen.getByText("Loading documentation…")).toBeInTheDocument();
    expect(screen.queryByText("alpha-link")).toBeNull();
    await betaDocs.release();
    expect(await screen.findByText("beta-link")).toBeInTheDocument();
    expect(screen.queryByText("alpha-link")).toBeNull();
    await typeLink("new-link");
    await waitFor(() => expect(names("beta")).toEqual(["beta-link", "new-link"]));
    expect(names("alpha")).toEqual(["alpha-link"]);
  });

  it("keeps the open project's docs when a read for the project before it ends last", async () => {
    const { names } = backend();
    await open("alpha");
    await openLinks();
    await screen.findByText("alpha-link");
    const alphaDocs = hold("get_project_docs", "alpha");
    reload();
    await alphaDocs.used();
    await open("beta");
    await screen.findByText("beta-link");
    await alphaDocs.release();
    await quiet();
    expect(screen.getByText("beta-link")).toBeInTheDocument();
    await typeLink("new-link");
    await waitFor(() => expect(names("beta")).toEqual(["beta-link", "new-link"]));
  });

  it("does not show docs saved for one project on the project opened meanwhile", async () => {
    const { names } = backend();
    await open("alpha");
    await openLinks();
    const saving = hold("save_project_docs_raw", "alpha");
    await typeLink("new-link");
    await saving.used();
    await open("beta");
    await screen.findByText("beta-link");
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    fireEvent.click(await screen.findByRole("button", { name: "Add" }));
    const url = () => screen.getByPlaceholderText<HTMLInputElement>("https://docs.example.com/reference");
    fireEvent.change(url(), { target: { value: "https://typed.example" } });
    await saving.release();
    await quiet();
    expect(screen.getByText("beta-link")).toBeInTheDocument();
    expect(screen.queryByText("alpha-link")).toBeNull();
    // What was typed for beta stays.
    expect(url().value).toBe("https://typed.example");
    fireEvent.click(screen.getByRole("button", { name: "Add link" }));
    await waitFor(() => expect(names("beta")).toEqual(["beta-link", ""]));
    expect(names("alpha")).toEqual(["alpha-link", "new-link"]);
  });

  it("offers no change until the open project's docs have loaded", async () => {
    const { names } = backend();
    await open("alpha");
    await openLinks();
    await screen.findByText("alpha-link");
    const slow = hold("get_project_docs", "beta");
    await open("beta");
    await slow.used();
    for (const tab of ["Files & Dirs", "Notes", "Links"]) {
      fireEvent.click(screen.getByRole("button", { name: tab }));
      expect(screen.getByText("Loading documentation…"), tab).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Add" }), tab).toBeNull();
      expect(screen.queryByTitle("New note"), tab).toBeNull();
      expect(screen.queryByTitle("Remove link"), tab).toBeNull();
    }
    await slow.release();
    await typeLink("new-link");
    await waitFor(() => expect(names("beta")).toEqual(["beta-link", "new-link"]));
  });

  it("does not count a failed load as loaded, and loads again on Try again", async () => {
    const { names } = backend();
    failOnce("get_project_docs");
    await open("alpha");
    await openLinks();
    expect(await screen.findByRole("alert")).toHaveTextContent("The documentation could not be loaded: disk error");
    expect(screen.queryByRole("button", { name: "Add" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("alpha-link")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    await typeLink("new-link");
    await waitFor(() => expect(names("alpha")).toEqual(["alpha-link", "new-link"]));
  });

  it("shows a read that was under way when a save failed, and keeps what was typed", async () => {
    const { docs, names } = backend();
    await open("alpha");
    await openLinks();
    await screen.findByText("alpha-link");
    docs["key-alpha"] = { a: link("alpha-link"), c: link("from-an-agent") };
    const reading = hold("get_project_docs", "alpha");
    reload();
    await reading.used();
    failOnce("save_project_docs_raw");
    await typeLink("new-link");
    expect(await screen.findByRole("alert")).toHaveTextContent("The documentation could not be saved: disk error");
    await reading.release();
    expect(await screen.findByText("from-an-agent")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Add link" }));
    await waitFor(() => expect(names("alpha")).toEqual(["alpha-link", "from-an-agent", "new-link"]));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("takes one change at a time, so a second one starts from the first", async () => {
    const { names } = backend();
    await open("alpha");
    await openLinks();
    const saving = hold("save_project_docs_raw", "alpha");
    await typeLink("new-link");
    await saving.used();
    const remove = screen.getByTitle("Remove link");
    expect(remove).toBeDisabled();
    fireEvent.click(remove);
    await saving.release();
    await quiet();
    expect(names("alpha")).toEqual(["alpha-link", "new-link"]);
  });

  it("still asks for a folder when a project has none, although no docs can load", async () => {
    backend();
    const project = JSON.stringify({ ...emptyProject("alpha"), local_key: "key-alpha", agents: ["claude"] });
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((name: string, args: InvokeArgs) => {
      if (name === "read_project" || name === "autodetect_project_dependencies") return Promise.resolve(project);
      return name === "get_project_docs" ? Promise.reject("no folder") : answer(name, args);
    });
    await open("alpha");
    await openLinks();
    expect(await screen.findByText("Set a project directory to use documentation.")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
