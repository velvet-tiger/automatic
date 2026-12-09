import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { DrawerSidePanes } from "./DrawerSidePanes";

describe("DrawerSidePanes", () => {
  it("renders the main content and the panes", () => {
    render(
      <DrawerSidePanes panes={<p>Used in 2 projects</p>}>
        <p>Main body</p>
      </DrawerSidePanes>,
    );

    expect(screen.getByText("Main body")).toBeInTheDocument();
    expect(screen.getByText("Used in 2 projects")).toBeInTheDocument();
  });

  it("puts the panes in an aside after the main content", () => {
    const { container } = render(
      <DrawerSidePanes panes={<p>Used in 2 projects</p>}>
        <p>Main body</p>
      </DrawerSidePanes>,
    );

    const aside = container.querySelector("aside");
    expect(aside).not.toBeNull();
    expect(aside).toContainElement(screen.getByText("Used in 2 projects"));
    expect(aside?.previousElementSibling).toContainElement(screen.getByText("Main body"));
  });

  it("renders no column when there are no panes", () => {
    const { container } = render(
      <DrawerSidePanes panes={null}>
        <p>Main body</p>
      </DrawerSidePanes>,
    );

    expect(container.querySelector("aside")).toBeNull();
    expect(screen.getByText("Main body")).toBeInTheDocument();
  });
});
