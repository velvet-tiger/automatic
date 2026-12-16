import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import MapToolbar from "./MapToolbar";

function renderToolbar(zoom = 1) {
  const handlers = { onZoomIn: vi.fn(), onZoomOut: vi.fn(), onReset: vi.fn(), onFit: vi.fn() };
  render(<MapToolbar zoom={zoom} {...handlers} />);
  return handlers;
}

describe("MapToolbar", () => {
  it("zooms, resets from the percentage and fits", () => {
    const h = renderToolbar(0.75);
    fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
    fireEvent.click(screen.getByRole("button", { name: "Zoom out" }));
    fireEvent.click(screen.getByRole("button", { name: "Zoom 75%. Reset to 100%" }));
    fireEvent.click(screen.getByRole("button", { name: "Fit" }));
    expect([h.onZoomIn, h.onZoomOut, h.onReset, h.onFit].map((f) => f.mock.calls.length)).toEqual([1, 1, 1, 1]);
  });

  it("keeps the legend closed until asked, and closes it on Escape or a press outside", () => {
    renderToolbar();
    expect(screen.queryByRole("complementary", { name: "Map key" })).toBeNull();
    const legend = screen.getByRole("button", { name: "Legend" });
    fireEvent.click(legend);
    expect(screen.getByRole("complementary", { name: "Map key" })).toHaveTextContent("Orchestrator");
    expect(legend).toHaveAttribute("aria-expanded", "true");
    expect(legend).not.toHaveAttribute("aria-haspopup");
    expect(document.getElementById(legend.getAttribute("aria-controls")!)).toHaveAccessibleName("Map key");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("complementary", { name: "Map key" })).toBeNull();
    fireEvent.click(legend);
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("complementary", { name: "Map key" })).toBeNull();
  });
});
