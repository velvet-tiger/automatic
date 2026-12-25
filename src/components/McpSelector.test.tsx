import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { McpSelector } from "./McpSelector";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

interface Rect {
  top: number;
  bottom: number;
}

// happy-dom has no layout engine, so each element reports the rect the test gives it.
function stubLayout(scroller: Rect, anchor: Rect, menuHeight: number) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const rect = this.dataset.testid === "scroller" ? scroller : anchor;
    return { ...rect, left: 0, right: 0, width: 0, height: rect.bottom - rect.top, x: 0, y: rect.top, toJSON: () => ({}) };
  });
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(menuHeight);
}

describe("McpSelector", () => {
  afterEach(() => vi.restoreAllMocks());

  // VEL-456: the picker sits last in the profile editor, so its menu must flip
  // above the button. A hard-coded top-full collapsed the flipped menu.
  it("opens the add menu above the button near the bottom of a scroll area", () => {
    stubLayout({ top: 80, bottom: 600 }, { top: 560, bottom: 580 }, 288);
    render(
      <div data-testid="scroller" style={{ overflowY: "auto" }}>
        <McpSelector servers={[]} availableServers={["github", "linear"]} onAdd={() => {}} onRemove={() => {}} />
      </div>,
    );

    fireEvent.click(screen.getByText("Add from Library"));

    const menu = screen.getByPlaceholderText("Search MCP servers...").closest("div")!.parentElement!;
    expect(menu.className).toContain("bottom-full mb-1");
    expect(menu.className).not.toContain("top-full");
    expect(screen.getByText("github")).toBeInTheDocument();
  });

  it("shows and finds a titled server by its title, and adds it by its name", () => {
    const onAdd = vi.fn();
    const titles = new Map([["linear-work-91aaa57e", "Linear: Work"]]);
    render(
      <McpSelector servers={[]} availableServers={["github", "linear-work-91aaa57e"]} serverTitles={titles} onAdd={onAdd} onRemove={() => {}} />,
    );

    fireEvent.click(screen.getByText("Add from Library"));
    fireEvent.change(screen.getByPlaceholderText("Search MCP servers..."), { target: { value: "linear: w" } });
    expect(screen.queryByText("github")).toBeNull();
    fireEvent.click(screen.getByText("Linear: Work"));
    expect(onAdd).toHaveBeenCalledWith("linear-work-91aaa57e");
  });

  // The orchestrator editor renders this selector inside a <form>. An untyped
  // trigger submits that form, which saves and closes the editor.
  it("opens the library picker without submitting an enclosing form", () => {
    const onSubmit = vi.fn();
    render(
      <form onSubmit={(e) => { e.preventDefault(); onSubmit(); }}>
        <McpSelector servers={[]} availableServers={["github", "linear"]} onAdd={() => {}} onRemove={() => {}} />
      </form>,
    );

    fireEvent.click(screen.getByText("Add from Library"));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByPlaceholderText("Search MCP servers...")).toBeInTheDocument();
  });
});
