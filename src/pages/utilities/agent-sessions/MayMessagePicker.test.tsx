/**
 * The "May message" picker: chosen orchestrators with a remove button
 * each, and an Add button that opens Automatic's list of the rest.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import MayMessagePicker from "./MayMessagePicker";

const options = [
  { id: "a", name: "Reviewer" },
  { id: "b", name: "Merge queue" },
];

describe("MayMessagePicker", () => {
  it("adds an orchestrator from the list and leaves out the ones already chosen", () => {
    const onChange = vi.fn();
    render(<MayMessagePicker options={options} selected={["a"]} onChange={onChange} />);
    expect(screen.getByRole("list", { name: "Orchestrators it may message" }).textContent).toContain("Reviewer");
    fireEvent.click(screen.getByRole("button", { name: "Add an orchestrator" }));
    const listed = screen.getAllByRole("option").map((o) => o.textContent);
    expect(listed).toEqual(["Merge queue"]);
    fireEvent.click(screen.getByRole("option", { name: "Merge queue" }));
    expect(onChange).toHaveBeenCalledWith(["a", "b"]);
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("removes a chosen orchestrator and hides ids it does not know", () => {
    const onChange = vi.fn();
    render(<MayMessagePicker options={options} selected={["a", "gone"]} onChange={onChange} />);
    expect(screen.getAllByRole("listitem")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Stop messaging Reviewer" }));
    expect(onChange).toHaveBeenCalledWith(["gone"]);
  });

  it("works from the keyboard: focus moves into the list, arrows move, Escape closes it", () => {
    render(<MayMessagePicker options={options} selected={[]} onChange={vi.fn()} />);
    const add = screen.getByRole("button", { name: "Add an orchestrator" });
    add.focus();
    fireEvent.keyDown(add, { key: "ArrowDown" });
    const [first, second] = screen.getAllByRole("option");
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(second);
    fireEvent.keyDown(second!, { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(document.activeElement).toBe(add);
  });
});
