import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { ContextSelector } from "./ContextSelector";
import type { Context } from "../pages/workspace/contexts/types";

function context(slug: string, display_name: string): Context {
  return { slug, display_name, description: "", location: "local", sources: [], created_at: "", updated_at: "" } as Context;
}

const library = [context("standards", "Coding standards"), context("product", "Product docs")];

describe("ContextSelector", () => {
  it("adds a context when its chip is clicked", () => {
    const onChange = vi.fn();
    render(<ContextSelector selected={[]} available={library} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: /Product docs/ }));

    expect(onChange).toHaveBeenCalledWith(["product"]);
  });

  it("removes a selected context when its chip is clicked again", () => {
    const onChange = vi.fn();
    render(<ContextSelector selected={["standards", "product"]} available={library} onChange={onChange} />);

    const chip = screen.getByRole("button", { name: /Coding standards/ });
    expect(chip).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(chip);

    expect(onChange).toHaveBeenCalledWith(["product"]);
  });

  it("keeps a slug the Library no longer has, so it can be removed", () => {
    const onChange = vi.fn();
    render(<ContextSelector selected={["gone"]} available={library} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: /gone/ }));

    expect(onChange).toHaveBeenCalledWith([]);
  });

  it("explains where contexts come from when the Library has none", () => {
    render(<ContextSelector selected={[]} available={[]} onChange={() => {}} />);

    expect(screen.getByText(/No contexts created yet/)).toBeInTheDocument();
  });
});
