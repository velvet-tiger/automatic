import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { setUi2 } from "../lib/ui2";
import { ChoiceSelect } from "./ChoiceSelect";
import { typedOptionIndex } from "./FooterSelect";

const OPTIONS = [
  { value: "", label: "Default" },
  { value: "sonnet", label: "Sonnet" },
  { value: "opus", label: "Opus", disabled: true },
  { value: "haiku", label: "Haiku" },
];

function renderSelect(props: Partial<Parameters<typeof ChoiceSelect>[0]> = {}) {
  const onChange = vi.fn();
  render(
    <>
      <label htmlFor="model">Model</label>
      <ChoiceSelect id="model" label="Model" value="" options={OPTIONS} onChange={onChange} selectClassName="old" {...props} />
    </>,
  );
  return onChange;
}

describe("ChoiceSelect", () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => act(() => setUi2(false)));

  it("is a native select in the old look", () => {
    const onChange = renderSelect();
    const select = screen.getByLabelText("Model");
    expect(select.tagName).toBe("SELECT");
    expect(select).toHaveClass("old");
    fireEvent.change(select, { target: { value: "sonnet" } });
    expect(onChange).toHaveBeenCalledWith("sonnet");
  });

  it("is Automatic's list in UI 2.0 and reports the same value", () => {
    setUi2(true);
    const onChange = renderSelect();
    const trigger = screen.getByLabelText("Model");
    expect(trigger.tagName).toBe("BUTTON");
    expect(trigger).toHaveTextContent("Default");
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("option", { name: "Sonnet" }));
    expect(onChange).toHaveBeenCalledWith("sonnet");
  });

  it("skips a disabled choice with the arrow keys and by click", () => {
    setUi2(true);
    const onChange = renderSelect({ value: "sonnet" });
    fireEvent.click(screen.getByLabelText("Model"));
    const sonnet = screen.getByRole("option", { name: "Sonnet" });
    expect(sonnet).toHaveFocus();
    fireEvent.keyDown(sonnet, { key: "ArrowDown" });
    expect(screen.getByRole("option", { name: "Haiku" })).toHaveFocus();
    fireEvent.click(screen.getByRole("option", { name: "Opus" }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("moves to a choice by its first letter", () => {
    setUi2(true);
    renderSelect();
    fireEvent.click(screen.getByLabelText("Model"));
    fireEvent.keyDown(screen.getByRole("option", { name: "Default" }), { key: "h" });
    expect(screen.getByRole("option", { name: "Haiku" })).toHaveFocus();
  });

  it("does not open while disabled in either look", () => {
    renderSelect({ disabled: true });
    expect(screen.getByLabelText("Model")).toBeDisabled();
    act(() => setUi2(true));
    expect(screen.getByLabelText("Model")).toBeDisabled();
    fireEvent.click(screen.getByLabelText("Model"));
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });

  it("closes on Escape without passing the key to the drawer around it", () => {
    setUi2(true);
    const onKey = vi.fn();
    window.addEventListener("keydown", onKey);
    renderSelect();
    fireEvent.click(screen.getByLabelText("Model"));
    fireEvent.keyDown(screen.getByRole("option", { name: "Default" }), { key: "Escape" });
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(onKey).not.toHaveBeenCalled();
    window.removeEventListener("keydown", onKey);
  });
});

describe("typedOptionIndex", () => {
  const labels = ["Alpha", "Beta", "Apple"];
  it("steps through matches for one repeated letter", () => {
    expect(typedOptionIndex("a", 0, labels)).toBe(2);
    expect(typedOptionIndex("a", 2, labels)).toBe(0);
  });
  it("keeps the current choice while longer text still matches", () => {
    expect(typedOptionIndex("ap", 2, labels)).toBe(2);
    expect(typedOptionIndex("z", 0, labels)).toBeNull();
  });
});
