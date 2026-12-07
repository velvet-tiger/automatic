import { describe, it, expect, beforeEach, vi } from "vitest";
import { mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import { render, screen, fireEvent } from "@testing-library/react";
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
