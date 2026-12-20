import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { sessionFixture } from "../../../test/agentMapFixtures";
import { ProjectPickerModal } from "./ProjectPickerModal";
import { groupNamesByProject, projectActivity, type PickerProject } from "./projectPickerOptions";

const PROJECTS: PickerProject[] = [
  { key: "app", name: "App", directory: "/work/automatic/app" },
  { key: "cli", name: "CLI", directory: "/work/automatic/cli" },
  { key: "site", name: "Site", directory: "/work/clients/site" },
  { key: "notes", name: "Notes", directory: "/work/notes" },
];
const GROUPS = [
  { name: "Automatic", projects: ["app", "cli"] },
  { name: "Clients", projects: ["site"] },
];

function renderModal(over: { chosen?: string; initialQuery?: string } = {}) {
  const chosen: string[] = [];
  let closed = 0;
  render(
    <ProjectPickerModal
      projects={PROJECTS}
      favourites={["site"]}
      activity={projectActivity(PROJECTS, [
        sessionFixture("1", "cli", { updatedAt: "2026-12-16T11:00:00Z" }),
        sessionFixture("2", "notes", { running: false, archived: true, updatedAt: "2026-12-16T10:00:00Z" }),
      ])}
      groups={GROUPS}
      groupNames={groupNamesByProject(GROUPS)}
      chosen={over.chosen ?? "app"}
      initialQuery={over.initialQuery ?? ""}
      onChoose={(key) => chosen.push(key)}
      onFavourite={() => {}}
      onClose={() => (closed += 1)}
    />,
  );
  return { chosen, closed: () => closed };
}

const rail = () =>
  within(screen.getByRole("navigation", { name: "Project lists" }))
    .getAllByRole("button")
    .map((b) => b.textContent);
const names = () =>
  within(screen.getByRole("listbox", { name: "Projects" }))
    .queryAllByRole("option")
    .map((o) => o.querySelector(".font-medium")?.textContent);
const search = () => screen.getByRole("textbox", { name: "Search projects" });

describe("ProjectPickerModal", () => {
  it("lists every project by latest activity, with the lists and their sizes", () => {
    renderModal();
    expect(rail()).toEqual([
      "All projects4",
      "Favourites1",
      "Open sessions1",
      "Automatic2",
      "Clients1",
      "Other projects1",
    ]);
    expect(names()).toEqual(["CLI", "Notes", "App", "Site"]);
  });

  it("narrows to a list, and a search moves back to All projects and counts matches", () => {
    renderModal();
    fireEvent.click(screen.getByRole("button", { name: /Clients/ }));
    expect(names()).toEqual(["Site"]);
    fireEvent.change(search(), { target: { value: "automatic" } });
    expect(screen.getByRole("button", { name: /All projects/ })).toHaveAttribute("aria-current", "true");
    expect(names()).toEqual(["App", "CLI"]);
    expect(rail()).toEqual([
      "All projects2",
      "Favourites0",
      "Open sessions1",
      "Automatic2",
      "Clients0",
      "Other projects0",
    ]);
    fireEvent.click(screen.getByRole("button", { name: /Open sessions/ }));
    expect(names()).toEqual(["CLI"]);
  });

  it("starts on the chosen project, and Arrow keys and Enter choose another", () => {
    const { chosen, closed } = renderModal({ chosen: "app" });
    fireEvent.keyDown(search(), { key: "ArrowDown" });
    fireEvent.keyDown(search(), { key: "Enter" });
    expect(chosen).toEqual(["site"]);
    expect(closed()).toBe(1);
  });

  it("starts with the search typed in the dropdown", () => {
    renderModal({ initialQuery: "clients" });
    expect(search()).toHaveValue("clients");
    expect(names()).toEqual(["Site"]);
  });

  it("closes without a choice on Escape", () => {
    const { chosen, closed } = renderModal();
    fireEvent.keyDown(search(), { key: "Escape" });
    expect(chosen).toEqual([]);
    expect(closed()).toBe(1);
  });
});
