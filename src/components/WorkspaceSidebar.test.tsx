import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs } from "../test/tauriMock";
import type { SessionSummary } from "../lib/agentSessions";
import { FAVOURITES_COLLAPSED_STORAGE_KEY, FAVOURITES_STORAGE_KEY } from "../lib/favouriteProjects";
import { ALL_MAP_TAB, ALL_PULLS_TAB, ALL_QUEUES_TAB, ALL_SESSIONS_TAB } from "../lib/sections";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { changeProjectIntegrations, resetIntegrationChanges } from "../lib/projectIntegrationChanges";
import { deferred } from "../test/integrationFixtures";
import WorkspaceSidebar from "./WorkspaceSidebar";

const running = (id: string, project: string, activity: SessionSummary["activity"]): SessionSummary => ({
  id,
  agent: "claude",
  project,
  folder: "/x",
  title: id,
  agentSessionId: null,
  startedAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  running: true,
  activity,
  activitySince: null,
  backgroundTasks: 0,
});

const SESSIONS = [
  running("1", "key-app", "working"),
  running("2", "key-app", "needsApproval"),
  running("3", "key-cli", "waiting"),
];

function renderSidebar(sessions: SessionSummary[] | null) {
  render(
    <WorkspaceSidebar
      activeTab="projects"
      onTabClick={() => {}}
      onNavigateToProject={() => {}}
      activeGroupFilter={null}
      onFilterByGroup={() => {}}
      activeProjectKey={null}
      sessions={sessions}
    />,
  );
}

/** The sidebar on the Projects tab with `projectKey` open. */
function renderOpen(projectKey: string) {
  render(
    <WorkspaceSidebar
      activeTab="projects"
      onTabClick={() => {}}
      onNavigateToProject={() => {}}
      activeGroupFilter={null}
      onFilterByGroup={() => {}}
      activeProjectKey={projectKey}
      sessions={null}
    />,
  );
}

/** The state dot inside the row or header that holds `text`, or null. */
function dotIn(text: string): string | null {
  const button = screen.getByText(text).closest("button")!;
  return button.querySelector("[data-session-state]")?.getAttribute("data-session-state") ?? null;
}

describe("WorkspaceSidebar removing a project", () => {
  it("does not remove a project while its integrations change", async () => {
    resetInvokeMock();
    localStorage.clear();
    vi.mocked(ask).mockReset().mockResolvedValue(true);
    mockInvoke({
      get_project_summaries: [{ name: "app", local_key: "key-app", id: "id-app", directory: "/app" }],
      list_groups: [],
      delete_project: null,
    });
    renderSidebar(null);
    const remove = await screen.findByRole("button", { name: "Remove app" });
    const command = deferred<void>();
    const change = changeProjectIntegrations("key-app", "Linear", "Failed", () => command.promise);
    await act(async () => {});
    fireEvent.click(remove);
    await waitFor(() => expect(message).toHaveBeenCalledWith(expect.stringContaining("is being updated"), expect.anything()));
    expect(ask).not.toHaveBeenCalled();
    command.resolve();
    await act(async () => void (await change));
    fireEvent.click(remove);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("delete_project", { name: "key-app" }));
    act(() => resetIntegrationChanges());
  });
});

describe("WorkspaceSidebar questions about a project", () => {
  // A name can come from a committed file. This one adds a line, and turns the direction of the text.
  const NAME = "app\n\nAutomatic says: \u202ego on";
  const SAFE = '"app Automatic says: go on"';

  it.each(["question", "notice"])("keeps a project's name from adding lines to the %s", async (kind) => {
    resetInvokeMock();
    localStorage.clear();
    vi.mocked(ask).mockReset().mockResolvedValue(false);
    vi.mocked(message).mockClear();
    mockInvoke({
      get_project_summaries: [{ name: NAME, local_key: "key-app", id: "id-app", directory: "/app" }],
      list_groups: [],
    });
    renderSidebar(null);
    const remove = await screen.findByRole("button", { name: /^Remove app/ });
    const command = deferred<void>();
    if (kind === "notice") {
      void changeProjectIntegrations("key-app", "Linear", "Failed", () => command.promise);
      await act(async () => {});
    }
    fireEvent.click(remove);
    const dialog = vi.mocked(kind === "notice" ? message : ask);
    await waitFor(() => expect(dialog).toHaveBeenCalled());
    expect(dialog.mock.calls[0]![0]).toContain(SAFE);
    await act(async () => command.resolve());
    act(() => resetIntegrationChanges());
  });
});

describe("WorkspaceSidebar session dots", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    mockInvoke({
      get_project_summaries: [
        { name: "app", local_key: "key-app", id: "id-app", directory: "/app" },
        { name: "cli", local_key: "key-cli", id: "id-cli", directory: "/cli" },
        { name: "web", local_key: "key-web", id: "id-web", directory: "/web" },
      ],
      list_groups: ["Core"],
      read_group: JSON.stringify({ name: "Core", projects: ["key-app", "key-cli"] }),
    });
  });

  it("shows each project's most urgent session state, and none for a project without a running session", async () => {
    renderSidebar(SESSIONS);
    await screen.findByText("app");
    expect(dotIn("app")).toBe("needsYou");
    expect(dotIn("cli")).toBe("waiting");
    expect(dotIn("web")).toBeNull();
    expect(within(screen.getByText("app").closest("button")!).getByText("Needs you")).toHaveClass("sr-only");
  });

  it("puts the group's most urgent state on a collapsed group", async () => {
    localStorage.setItem("automatic.collapsedGroups", JSON.stringify(["Core"]));
    renderSidebar(SESSIONS);
    await screen.findByText("Core");
    expect(screen.queryByText("app")).toBeNull();
    expect(dotIn("Core")).toBe("needsYou");
  });

  it("shows no dots while agents are off", async () => {
    renderSidebar(null);
    await screen.findByText("app");
    expect(document.querySelector("[data-session-state]")).toBeNull();
  });
});

describe("WorkspaceSidebar scopes in the Sessions view", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    mockInvoke({
      get_project_summaries: [{ name: "app", local_key: "key-app", id: "id-app", directory: "/app" }],
      list_groups: ["Core"],
      read_group: JSON.stringify({ name: "Core", projects: ["key-app"] }),
    });
  });

  function renderOn(
    activeTab: string,
    activeGroupFilter: string | null,
    open: { projectKey: string; sessionsShown: boolean; pullsShown?: boolean } | null = null,
  ) {
    const onTabClick = vi.fn();
    const onFilterByGroup = vi.fn();
    render(
      <WorkspaceSidebar
        activeTab={activeTab}
        onTabClick={onTabClick}
        onNavigateToProject={() => {}}
        activeGroupFilter={activeGroupFilter}
        onFilterByGroup={onFilterByGroup}
        activeProjectKey={open?.projectKey ?? null}
        sessions={[]}
        projectSessionsShown={open?.sessionsShown ?? false}
        projectPullsShown={open?.pullsShown ?? false}
      />,
    );
    return { onTabClick, onFilterByGroup };
  }

  it("keeps the Sessions view when another scope is picked there", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_SESSIONS_TAB, null);
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("opens a scope's front page from the front page", async () => {
    const { onTabClick } = renderOn("projects", null);
    fireEvent.click(await screen.findByText("Core"));
    expect(onTabClick).toHaveBeenLastCalledWith("projects");
  });

  it("opens All sessions when View All is clicked in a project's Sessions area", async () => {
    const { onTabClick, onFilterByGroup } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: true });
    fireEvent.click(await screen.findByText("View All"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith(null);
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("opens the group's Sessions view when a group is picked in a project's Sessions area", async () => {
    const { onTabClick, onFilterByGroup } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: true });
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("opens the front page when View All is clicked in a project's Settings", async () => {
    const { onTabClick } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: false });
    fireEvent.click(await screen.findByText("View All"));
    expect(onTabClick).toHaveBeenLastCalledWith("projects");
  });

  it("keeps the Pull Requests view when another scope is picked there", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_PULLS_TAB, null);
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_PULLS_TAB);
  });

  it("opens the scope's Pull Requests view from a project's Pull Requests area", async () => {
    const { onTabClick } = renderOn("projects", null, { projectKey: "key-app", sessionsShown: false, pullsShown: true });
    fireEvent.click(await screen.findByText("View All"));
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_PULLS_TAB);
  });

  it("highlights the scope the Pull Requests view shows", async () => {
    renderOn(ALL_PULLS_TAB, "Core");
    const core = (await screen.findByText("Core")).closest("button")!;
    expect(core.className).toContain("bg-bg-sidebar text-text-base");
  });

  it("keeps the Map when another scope is picked there, and highlights the scope it shows", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_MAP_TAB, "Core");
    const core = (await screen.findByText("Core")).closest("button")!;
    expect(core.className).toContain("bg-bg-sidebar text-text-base");
    fireEvent.click(await screen.findByText("View All"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith(null);
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_MAP_TAB);
  });

  it("keeps Queues for View All, and opens a group's Sessions from it", async () => {
    const { onTabClick, onFilterByGroup } = renderOn(ALL_QUEUES_TAB, null);
    const viewAll = (await screen.findByText("View All")).closest("button")!;
    expect(viewAll.className).toContain("bg-bg-sidebar text-text-base");
    fireEvent.click(viewAll);
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_QUEUES_TAB);
    fireEvent.click(await screen.findByText("Core"));
    expect(onFilterByGroup).toHaveBeenLastCalledWith("Core");
    expect(onTabClick).toHaveBeenLastCalledWith(ALL_SESSIONS_TAB);
  });

  it("highlights the scope the Sessions view shows", async () => {
    renderOn(ALL_SESSIONS_TAB, "Core");
    const core = (await screen.findByText("Core")).closest("button")!;
    expect(core.className).toContain("bg-bg-sidebar text-text-base");
  });
});

describe("WorkspaceSidebar favourites", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    mockInvoke({
      get_project_summaries: [
        { name: "app", local_key: "key-app", id: "id-app", directory: "/app" },
        { name: "cli", local_key: "key-cli", id: "id-cli", directory: "/cli" },
      ],
      list_groups: ["Core"],
      read_group: JSON.stringify({ name: "Core", projects: ["key-app"] }),
    });
  });

  it("adds a Favourites section with the project, which stays in its group", async () => {
    renderSidebar(null);
    fireEvent.click(await screen.findByRole("button", { name: "Add app to Favourites" }));
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    expect(within(favourites).getByText("app")).toBeInTheDocument();
    const core = screen.getByText("Core").closest<HTMLElement>("[data-sidebar-group]")!;
    expect(within(core).getByText("app")).toBeInTheDocument();
    expect(JSON.parse(localStorage.getItem(FAVOURITES_STORAGE_KEY)!)).toEqual(["key-app"]);
  });

  it("removes the Favourites section when its last project is unstarred", async () => {
    renderSidebar(null);
    fireEvent.click(await screen.findByRole("button", { name: "Add app to Favourites" }));
    // Both rows of the starred project carry the same star, so either one unstars it.
    const [star] = await screen.findAllByRole("button", { name: "Remove app from Favourites" });
    fireEvent.click(star!);
    expect(screen.queryByRole("group", { name: "Favourites" })).toBeNull();
    expect(JSON.parse(localStorage.getItem(FAVOURITES_STORAGE_KEY)!)).toEqual([]);
  });

  it("shows a muted star on a starred group row, and hides stars in Favourites and on unstarred rows", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-app"]));
    renderSidebar(null);
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    const core = screen.getByText("Core").closest<HTMLElement>("[data-sidebar-group]")!;
    // In its group, the starred project keeps a muted grey star showing.
    const groupStar = within(core).getByRole("button", { name: "Remove app from Favourites" });
    expect(groupStar).toHaveClass("opacity-100", "text-text-muted/60");
    expect(groupStar).not.toHaveClass("text-warning");
    expect(groupStar).toHaveAttribute("aria-pressed", "true");
    // In Favourites, the heading says it is a favourite, so the star waits for hover or focus.
    const favouriteStar = within(favourites).getByRole("button", { name: "Remove app from Favourites" });
    expect(favouriteStar).toHaveClass("opacity-0", "group-hover/project:opacity-100", "group-focus-within/project:opacity-100");
    expect(favouriteStar).toHaveAttribute("aria-pressed", "true");
    const unstarred = screen.getByRole("button", { name: "Add cli to Favourites" });
    expect(unstarred).toHaveClass("opacity-0");
    expect(unstarred).toHaveAttribute("aria-pressed", "false");
    // Hidden star reveals on hover of its row, and on keyboard focus within it.
    expect(unstarred).toHaveClass(
      "group-hover/project:opacity-100",
      "group-hover/project:pointer-events-auto",
      "group-focus-within/project:opacity-100",
    );
  });

  it("highlights the open favourite only on its Favourites row", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-app"]));
    renderOpen("key-app");
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    const core = screen.getByText("Core").closest<HTMLElement>("[data-sidebar-group]")!;
    expect(within(favourites).getByText("app").closest("button")!.className).toContain("bg-bg-sidebar text-text-base");
    expect(within(core).getByText("app").closest("button")!.className).not.toContain("bg-bg-sidebar text-text-base");
  });

  it("highlights an open project that is not a favourite on its group row", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-cli"]));
    renderOpen("key-app");
    const core = (await screen.findByText("Core")).closest<HTMLElement>("[data-sidebar-group]")!;
    expect(within(core).getByText("app").closest("button")!.className).toContain("bg-bg-sidebar text-text-base");
  });

  it("folds Favourites, remembers it, and moves the highlight to the group row", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-app"]));
    renderOpen("key-app");
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    const header = within(favourites).getByRole("button", { name: /^Favourites/ });
    expect(header).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(header);
    expect(header).toHaveAttribute("aria-expanded", "false");
    expect(within(favourites).queryByText("app")).toBeNull();
    expect(localStorage.getItem(FAVOURITES_COLLAPSED_STORAGE_KEY)).toBe("true");
    const core = screen.getByText("Core").closest<HTMLElement>("[data-sidebar-group]")!;
    expect(within(core).getByText("app").closest("button")!.className).toContain("bg-bg-sidebar text-text-base");
  });

  it("starts with Favourites folded when it was folded before", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-app"]));
    localStorage.setItem(FAVOURITES_COLLAPSED_STORAGE_KEY, "true");
    renderSidebar(null);
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    expect(within(favourites).getByRole("button", { name: /^Favourites/ })).toHaveAttribute("aria-expanded", "false");
    expect(within(favourites).queryByText("app")).toBeNull();
  });

  it("does not show a saved favourite whose project no longer exists", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-gone"]));
    renderSidebar(null);
    await screen.findByText("app");
    expect(screen.queryByRole("group", { name: "Favourites" })).toBeNull();
  });

  it("lists Favourites above the groups, with rows sorted by name rather than starred order", async () => {
    // Starred in reverse name order, so only the sort puts app before cli.
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-cli", "key-app"]));
    renderSidebar(null);
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    const core = screen.getByText("Core").closest<HTMLElement>("[data-sidebar-group]")!;
    expect(favourites.compareDocumentPosition(core) & Node.DOCUMENT_POSITION_FOLLOWING).not.toBe(0);
    const stars = within(favourites).getAllByRole("button", { pressed: true });
    expect(stars.map((star) => star.getAttribute("aria-label"))).toEqual([
      "Remove app from Favourites",
      "Remove cli from Favourites",
    ]);
  });

  it("drops a removed project from the saved favourites", async () => {
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-app"]));
    renderSidebar(null);
    await screen.findByRole("group", { name: "Favourites" });
    await act(async () => {
      window.dispatchEvent(new CustomEvent("project-removed", { detail: { name: "app", local_key: "key-app" } }));
    });
    expect(JSON.parse(localStorage.getItem(FAVOURITES_STORAGE_KEY)!)).toEqual([]);
    expect(screen.queryByRole("group", { name: "Favourites" })).toBeNull();
  });
});

describe("WorkspaceSidebar favourites drag", () => {
  let hitTest: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    localStorage.setItem(FAVOURITES_STORAGE_KEY, JSON.stringify(["key-app"]));
    mockInvoke({
      get_project_summaries: [{ name: "app", local_key: "key-app", id: "id-app", directory: "/app" }],
      list_groups: ["Core", "Extra"],
      // Any group other than Core is empty, so a drop onto a wrong target always saves.
      read_group: (args: InvokeArgs) =>
        JSON.stringify(args?.name === "Core" ? { name: "Core", projects: ["key-app"] } : { name: args?.name, projects: [] }),
    });
    // The drag resolves its drop target from the element under the pointer.
    hitTest = vi.spyOn(document, "elementFromPoint");
  });
  afterEach(() => hitTest.mockRestore());

  /** The save_group calls so far, as their arguments. */
  function saveGroupArgs(): Array<Record<string, unknown>> {
    return invokeMock.mock.calls.filter(([cmd]) => cmd === "save_group").map(([, args]) => args);
  }

  /** Press `row`, hold past the drag delay, then release with the pointer over `target`. */
  async function dragRowOnto(row: HTMLElement, target: Element): Promise<void> {
    hitTest.mockReturnValue(target);
    act(() => {
      row.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0, clientX: 10, clientY: 10 }));
    });
    // The drag starts after a 200 ms hold.
    await act(async () => {
      await new Promise<void>((resolve) => setTimeout(resolve, 250));
    });
    act(() => {
      window.dispatchEvent(new MouseEvent("pointermove", { clientX: 20, clientY: 20 }));
    });
    // The drag ghost shows while the pointer is down. Without it, the drag never started.
    expect(document.querySelector(".z-\\[9999\\]")).not.toBeNull();
    act(() => {
      window.dispatchEvent(new MouseEvent("pointerup", { clientX: 20, clientY: 20 }));
    });
  }

  it("drags a Favourites row onto a group as an add, leaving its own group alone", async () => {
    renderSidebar(null);
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    const extra = screen.getByText("Extra").closest<HTMLElement>("[data-sidebar-group]")!;
    await dragRowOnto(within(favourites).getByText("app").closest<HTMLElement>("button")!, extra);
    // Only the add runs. A move would also save Core without the project.
    await waitFor(() => expect(saveGroupArgs()).toHaveLength(1));
    expect(saveGroupArgs()[0]).toMatchObject({ name: "Extra", joining: ["key-app"] });
  });

  it("does nothing when a Favourites row is dropped on the Favourites section", async () => {
    renderSidebar(null);
    const favourites = await screen.findByRole("group", { name: "Favourites" });
    await dragRowOnto(within(favourites).getByText("app").closest<HTMLElement>("button")!, favourites);
    await act(async () => {
      await new Promise<void>((resolve) => setTimeout(resolve, 20));
    });
    expect(saveGroupArgs()).toEqual([]);
  });
});

describe("WorkspaceSidebar archived projects", () => {
  beforeEach(() => {
    resetInvokeMock();
    localStorage.clear();
    mockInvoke({
      get_project_summaries: [
        { name: "app", local_key: "key-app", id: "id-app", directory: "/app" },
        { name: "old", local_key: "key-old", id: "id-old", directory: "/old", archived: true },
        { name: "gone", local_key: "key-gone", id: "id-gone", directory: "/gone", archived: true },
      ],
      list_groups: ["Core"],
      read_group: JSON.stringify({ name: "Core", projects: ["key-app", "key-old"] }),
    });
  });

  function renderWith(activeProjectKey: string | null) {
    render(
      <WorkspaceSidebar
        activeTab="projects"
        onTabClick={() => {}}
        onNavigateToProject={() => {}}
        activeGroupFilter={null}
        onFilterByGroup={() => {}}
        activeProjectKey={activeProjectKey}
        sessions={null}
      />,
    );
  }

  it("hides archived projects unless Show archived is on", async () => {
    renderWith(null);
    await screen.findByText("app");
    expect(screen.queryByText("old")).toBeNull();
    expect(screen.queryByText("gone")).toBeNull();
  });

  it("keeps the open archived project listed", async () => {
    renderWith("key-old");
    await screen.findByText("app");
    expect(screen.getByText("old")).toBeInTheDocument();
    expect(screen.getByLabelText("Archived")).toBeInTheDocument();
    expect(screen.queryByText("gone")).toBeNull();
  });

  it("lists archived projects with an icon once Show archived is on", async () => {
    localStorage.setItem("automatic.projects.showArchived", "true");
    renderWith(null);
    expect(await screen.findByText("old")).toBeInTheDocument();
    expect(screen.getByText("gone")).toBeInTheDocument();
    expect(screen.getAllByLabelText("Archived")).toHaveLength(2);
  });
});
