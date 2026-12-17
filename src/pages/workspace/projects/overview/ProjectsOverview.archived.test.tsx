import { describe, it, expect, beforeEach } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import type { Project, ProjectSummary } from "../types";
import { SHOW_ARCHIVED_STORAGE_KEY } from "../../../../lib/showArchivedProjects";
import { ProjectsOverview } from "./ProjectsOverview";

const SUMMARIES = [
  { local_key: "key-a", id: "id-a", name: "alpha", directory: "/a" },
  { local_key: "key-b", id: "id-b", name: "beta", directory: "/b", archived: true },
] as ProjectSummary[];

const DETAILS = new Map<string, Project>([
  ["key-a", { name: "alpha", directory: "/a", agents: ["claude"] } as Project],
  ["key-b", { name: "beta", directory: "/b", agents: ["claude"], local_archived: true } as Project],
]);

function renderOverview(summaries: ProjectSummary[] = SUMMARIES, projects = ["key-a", "key-b"]) {
  render(
    <ProjectsOverview
      projects={projects}
      summaries={summaries}
      projectsLoading={false}
      projectDetails={DETAILS}
      driftByProject={{ "key-a": { status: "checked", drifted: false } }}
      onSelect={() => {}}
      onCreate={() => {}}
    />,
  );
}

describe("ProjectsOverview archived projects", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({ list_groups: [] });
    localStorage.removeItem(SHOW_ARCHIVED_STORAGE_KEY);
  });

  it("hides archived projects by default", () => {
    renderOverview();
    expect(screen.getByText("alpha")).toBeInTheDocument();
    expect(screen.queryByText("beta")).toBeNull();
    const toggle = screen.getByRole("button", { name: "Show archived" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
  });

  it("shows archived projects with a badge once the toggle is on, and keeps the choice", () => {
    renderOverview();
    fireEvent.click(screen.getByRole("button", { name: "Show archived" }));
    expect(screen.getByText("beta")).toBeInTheDocument();
    expect(screen.getByText("Archived")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show archived" })).toHaveAttribute("aria-pressed", "true");
    expect(localStorage.getItem(SHOW_ARCHIVED_STORAGE_KEY)).toBe("true");

    fireEvent.click(screen.getByRole("button", { name: "Show archived" }));
    expect(screen.queryByText("beta")).toBeNull();
    expect(localStorage.getItem(SHOW_ARCHIVED_STORAGE_KEY)).toBe("false");
  });

  it("starts with archived projects shown when the saved choice says so", () => {
    localStorage.setItem(SHOW_ARCHIVED_STORAGE_KEY, "true");
    renderOverview();
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("leaves archived projects out of the project count", () => {
    localStorage.setItem(SHOW_ARCHIVED_STORAGE_KEY, "true");
    renderOverview();
    expect(screen.getByText("1 project")).toBeInTheDocument();
  });

  it("says archived projects are hidden instead of offering to create the first one", () => {
    renderOverview([SUMMARIES[1]!], ["key-b"]);
    expect(screen.queryByText("No projects yet")).toBeNull();
    expect(screen.getByText("1 archived project is hidden")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show archived projects" }));
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("shows no toggle when no project is archived", () => {
    renderOverview([SUMMARIES[0]!], ["key-a"]);
    expect(screen.queryByRole("button", { name: "Show archived" })).toBeNull();
  });
});
