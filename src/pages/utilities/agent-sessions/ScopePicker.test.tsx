/**
 * The "Works in" picker: chosen projects and groups with a remove button
 * each, and an Add button that opens Automatic's list of the rest.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/react";
import ScopePicker from "./ScopePicker";

const projects = [
  { value: "a", label: "App" },
  { value: "b", label: "Ops" },
];
const groups = ["Team", "Sales"];

describe("ScopePicker", () => {
  it("adds a group from the Groups section, and leaves out the ones already chosen", () => {
    const onChange = vi.fn();
    render(
      <ScopePicker projects={projects} groups={groups} selectedProjects={["a"]} selectedGroups={["Team"]} onChange={onChange} />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Add a project or group" }));
    const groupSection = screen.getByRole("group", { name: "Groups" });
    expect(within(groupSection).getAllByRole("option").map((o) => o.textContent)).toEqual(["Sales"]);
    expect(within(screen.getByRole("group", { name: "Projects" })).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Ops",
    ]);
    fireEvent.click(screen.getByRole("option", { name: "Sales" }));
    expect(onChange).toHaveBeenLastCalledWith(["a"], ["Team", "Sales"]);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("adds a project from the Projects section", () => {
    const onChange = vi.fn();
    render(<ScopePicker projects={projects} groups={groups} selectedProjects={[]} selectedGroups={[]} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Add a project or group" }));
    fireEvent.click(screen.getByRole("option", { name: "Ops" }));
    expect(onChange).toHaveBeenLastCalledWith(["b"], []);
  });

  it("removes a chosen project or group with its remove button", () => {
    const onChange = vi.fn();
    render(
      <ScopePicker projects={projects} groups={groups} selectedProjects={["a"]} selectedGroups={["Team"]} onChange={onChange} />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Remove App" }));
    expect(onChange).toHaveBeenLastCalledWith([], ["Team"]);
    fireEvent.click(screen.getByRole("button", { name: "Remove Team" }));
    expect(onChange).toHaveBeenLastCalledWith(["a"], []);
  });

  it("keeps a chosen project that has no option, by its key, so the user can remove it", () => {
    const onChange = vi.fn();
    render(<ScopePicker projects={projects} groups={groups} selectedProjects={["gone"]} selectedGroups={[]} onChange={onChange} />);
    expect(screen.getByRole("list", { name: "Projects and groups it works in" }).textContent).toContain("gone");
    fireEvent.click(screen.getByRole("button", { name: "Remove gone" }));
    expect(onChange).toHaveBeenLastCalledWith([], []);
  });

  it("says what to choose while nothing is chosen", () => {
    render(<ScopePicker projects={projects} groups={groups} selectedProjects={[]} selectedGroups={[]} onChange={vi.fn()} />);
    expect(screen.getByText("Choose projects or groups")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Projects and groups it works in" })).toBeNull();
  });

  it("hides a section with nothing left in it", () => {
    const { unmount } = render(<ScopePicker projects={projects} groups={[]} selectedProjects={[]} selectedGroups={[]} onChange={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Add a project or group" }));
    expect(screen.queryByRole("group", { name: "Groups" })).toBeNull();
    expect(screen.getByRole("group", { name: "Projects" })).toBeTruthy();
    unmount();

    render(<ScopePicker projects={projects} groups={groups} selectedProjects={["a", "b"]} selectedGroups={[]} onChange={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Add a project or group" }));
    expect(screen.queryByRole("group", { name: "Projects" })).toBeNull();
    expect(screen.getByRole("group", { name: "Groups" })).toBeTruthy();
  });

  it("disables Add when every project and group is chosen", () => {
    render(
      <ScopePicker projects={projects} groups={groups} selectedProjects={["a", "b"]} selectedGroups={groups} onChange={vi.fn()} />,
    );
    expect((screen.getByRole("button", { name: "Add a project or group" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("works from the keyboard: arrows move through both sections, Escape closes and returns focus to Add", () => {
    render(<ScopePicker projects={projects} groups={groups} selectedProjects={[]} selectedGroups={[]} onChange={vi.fn()} />);
    const add = screen.getByRole("button", { name: "Add a project or group" });
    add.focus();
    fireEvent.keyDown(add, { key: "ArrowDown" });
    const options = screen.getAllByRole("option");
    expect(options.map((o) => o.textContent)).toEqual(["Team", "Sales", "App", "Ops"]);
    expect(document.activeElement).toBe(options[0]);
    fireEvent.keyDown(options[0]!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(options[1]);
    fireEvent.keyDown(options[1]!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(options[2]);
    fireEvent.keyDown(options[2]!, { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(add);
  });
});
