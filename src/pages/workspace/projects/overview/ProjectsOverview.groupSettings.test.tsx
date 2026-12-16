import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import { render, screen, fireEvent, within } from "@testing-library/react";
import { ProjectsOverview } from "./ProjectsOverview";

// VEL-507: a group selected in the Workspace links to that group's settings.
function renderOverview(filterGroup: string | null, onOpenGroupSettings = vi.fn()) {
  render(
    <ProjectsOverview
      projects={[]}
      summaries={[]}
      projectsLoading={false}
      projectDetails={new Map()}
      driftByProject={{}}
      onSelect={() => {}}
      onCreate={() => {}}
      filterGroup={filterGroup}
      onOpenGroupSettings={onOpenGroupSettings}
    />,
  );
  return onOpenGroupSettings;
}

describe("ProjectsOverview group settings link", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      list_groups: ["Velvet Tiger"],
      read_group: JSON.stringify({ name: "Velvet Tiger", projects: [] }),
    });
  });

  it("opens the selected group's settings", () => {
    const onOpen = renderOverview("Velvet Tiger");
    fireEvent.click(screen.getByRole("button", { name: /group settings/i }));
    expect(onOpen).toHaveBeenCalledWith("Velvet Tiger");
  });

  it("shows no link without a selected group", () => {
    renderOverview(null);
    expect(screen.queryByRole("button", { name: /group settings/i })).toBeNull();
  });

  it("shows no link on the Other Projects view", () => {
    renderOverview("__ungrouped__");
    expect(screen.queryByRole("button", { name: /group settings/i })).toBeNull();
  });
});

describe("ProjectsOverview Sessions | Settings switcher", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      list_groups: ["Velvet Tiger"],
      read_group: JSON.stringify({ name: "Velvet Tiger", projects: [] }),
    });
  });

  function renderWithSwitcher(filterGroup: string | null) {
    const onOpenGroupSettings = vi.fn();
    const onShowScopeSessions = vi.fn();
    const onShowScopeMap = vi.fn();
    render(
      <ProjectsOverview
        projects={[]}
        summaries={[]}
        projectsLoading={false}
        projectDetails={new Map()}
        driftByProject={{}}
        onSelect={() => {}}
        onCreate={() => {}}
        filterGroup={filterGroup}
        onOpenGroupSettings={onOpenGroupSettings}
        onShowScopeSessions={onShowScopeSessions}
        onShowScopeMap={onShowScopeMap}
      />,
    );
    return { onOpenGroupSettings, onShowScopeSessions, onShowScopeMap };
  }

  it("shows Settings pressed on the Workspace page, and Sessions opens the sessions", () => {
    const { onShowScopeSessions } = renderWithSwitcher(null);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getByRole("button", { name: "Settings" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(within(switcher).getByRole("button", { name: "Sessions" }));
    expect(onShowScopeSessions).toHaveBeenCalled();
  });

  it("shows no Workspace title beside the switcher on the Workspace page", () => {
    renderWithSwitcher(null);
    expect(screen.queryByText("Workspace", { exact: true })).toBeNull();
  });

  it("opens a group's settings page from Settings, in place of the Group Settings button", () => {
    const { onOpenGroupSettings } = renderWithSwitcher("Velvet Tiger");
    expect(screen.queryByRole("button", { name: /group settings/i })).toBeNull();
    const switcher = screen.getByRole("group", { name: "Group area" });
    const settings = within(switcher).getByRole("button", { name: "Settings" });
    expect(settings).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(settings);
    expect(onOpenGroupSettings).toHaveBeenCalledWith("Velvet Tiger");
  });

  it("opens the scope's Agent Map from Map, after Sessions", () => {
    const { onShowScopeMap } = renderWithSwitcher(null);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Settings"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Map" }));
    expect(onShowScopeMap).toHaveBeenCalledTimes(1);
  });

  it("shows a group's overview as its Projects, pressed, between Map and Settings", () => {
    const { onOpenGroupSettings, onShowScopeSessions } = renderWithSwitcher("Velvet Tiger");
    const switcher = screen.getByRole("group", { name: "Group area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Projects", "Settings"]);
    const projects = within(switcher).getByRole("button", { name: "Projects" });
    expect(projects).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(projects);
    expect(onOpenGroupSettings).not.toHaveBeenCalled();
    expect(onShowScopeSessions).not.toHaveBeenCalled();
  });

  it("shows no Projects on the Workspace page", () => {
    renderWithSwitcher(null);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).queryByRole("button", { name: "Projects" })).toBeNull();
  });

  it("treats Other Projects like the Workspace page", () => {
    const { onOpenGroupSettings } = renderWithSwitcher("__ungrouped__");
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    fireEvent.click(within(switcher).getByRole("button", { name: "Settings" }));
    expect(onOpenGroupSettings).not.toHaveBeenCalled();
  });

  it("shows no switcher with agents off", () => {
    renderOverview(null);
    expect(screen.queryByRole("group", { name: "Workspace area" })).toBeNull();
  });
});

describe("ProjectsOverview Pull Requests in the switcher", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      list_groups: ["Velvet Tiger"],
      read_group: JSON.stringify({ name: "Velvet Tiger", projects: [] }),
    });
  });

  function renderWithPulls(filterGroup: string | null, withSessions: boolean) {
    const onOpenGroupSettings = vi.fn();
    const onShowScopeSessions = vi.fn();
    const onShowScopePulls = vi.fn();
    render(
      <ProjectsOverview
        projects={[]}
        summaries={[]}
        projectsLoading={false}
        projectDetails={new Map()}
        driftByProject={{}}
        onSelect={() => {}}
        onCreate={() => {}}
        filterGroup={filterGroup}
        onOpenGroupSettings={onOpenGroupSettings}
        onShowScopeSessions={withSessions ? onShowScopeSessions : undefined}
        onShowScopeMap={withSessions ? () => {} : undefined}
        onShowScopePulls={onShowScopePulls}
      />,
    );
    return { onOpenGroupSettings, onShowScopeSessions, onShowScopePulls };
  }

  it("shows Sessions, Map, Settings and Pull Requests, and Pull Requests opens the scope's pull requests", () => {
    const { onShowScopePulls } = renderWithPulls(null, true);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Sessions", "Map", "Settings", "Pull Requests"]);
    fireEvent.click(within(switcher).getByRole("button", { name: "Pull Requests" }));
    expect(onShowScopePulls).toHaveBeenCalled();
  });

  it("shows Settings | Pull Requests with agents off", () => {
    renderWithPulls(null, false);
    const switcher = screen.getByRole("group", { name: "Workspace area" });
    expect(within(switcher).getAllByRole("button").map((b) => b.textContent)).toEqual(["Settings", "Pull Requests"]);
  });

  it("keeps a group's Settings on its own page with agents off", () => {
    const { onOpenGroupSettings } = renderWithPulls("Velvet Tiger", false);
    expect(screen.queryByRole("button", { name: /group settings/i })).toBeNull();
    const switcher = screen.getByRole("group", { name: "Group area" });
    const settings = within(switcher).getByRole("button", { name: "Settings" });
    expect(settings).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(settings);
    expect(onOpenGroupSettings).toHaveBeenCalledWith("Velvet Tiger");
  });
});
