import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import { RulesFolderDefaultToggle, RulesFolderProjectSetting } from "./RulesFolderSetting";

describe("RulesFolderDefaultToggle", () => {
  it("shows the experimental badge and the current state", () => {
    render(<RulesFolderDefaultToggle enabled={false} onChange={vi.fn()} />);
    expect(screen.getByText("Experimental")).toBeTruthy();
    const toggle = screen.getByRole("switch", { name: "Write rules to a rules folder by default" });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    expect(screen.getByText(/Off\. Rules are written into the instruction files/)).toBeTruthy();
  });

  it("turns the default on and off", () => {
    const onChange = vi.fn();
    const { rerender } = render(<RulesFolderDefaultToggle enabled={false} onChange={onChange} />);
    fireEvent.click(screen.getByRole("switch"));
    expect(onChange).toHaveBeenLastCalledWith(true);

    rerender(<RulesFolderDefaultToggle enabled={true} onChange={onChange} />);
    fireEvent.click(screen.getByRole("switch"));
    expect(onChange).toHaveBeenLastCalledWith(false);
  });
});

describe("RulesFolderProjectSetting", () => {
  it("names the default while it is loading", () => {
    render(<RulesFolderProjectSetting value={undefined} globalDefault={null} onChange={vi.fn()} />);
    expect(screen.getByRole("radio", { name: "Use default" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByText("Experimental")).toBeTruthy();
  });

  it("offers on, off and the default", () => {
    const onChange = vi.fn();
    render(<RulesFolderProjectSetting value={false} globalDefault={false} onChange={onChange} />);
    expect(screen.getByRole("radio", { name: "Off" }).getAttribute("aria-checked")).toBe("true");

    fireEvent.click(screen.getByRole("radio", { name: "On" }));
    expect(onChange).toHaveBeenLastCalledWith(true);
    fireEvent.click(screen.getByRole("radio", { name: "Use default (Off)" }));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });

  it("does not report a choice that is already selected", () => {
    const onChange = vi.fn();
    render(<RulesFolderProjectSetting value={true} globalDefault={false} onChange={onChange} />);
    fireEvent.click(screen.getByRole("radio", { name: "On" }));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("disables every choice", () => {
    render(<RulesFolderProjectSetting value={undefined} globalDefault={true} disabled onChange={vi.fn()} />);
    for (const name of ["Use default (On)", "On", "Off"]) {
      expect((screen.getByRole("radio", { name }) as HTMLButtonElement).disabled).toBe(true);
    }
  });
});
