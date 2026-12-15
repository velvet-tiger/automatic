import { describe, it, expect, vi, afterEach } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import ContextMenu, { CONTEXT_MENU_SEPARATOR, placeMenu } from "./ContextMenu";

const items = [
  { label: "One", onSelect: vi.fn() },
  CONTEXT_MENU_SEPARATOR,
  { label: "Two", onSelect: vi.fn() },
  { label: "Three", onSelect: vi.fn() },
];

describe("placeMenu", () => {
  const viewport = { width: 800, height: 600 };

  it("keeps the point when the menu fits", () => {
    expect(placeMenu(100, 100, { width: 160, height: 200 }, viewport)).toEqual({ left: 100, top: 100 });
  });

  it("moves up and left to stay inside the window", () => {
    expect(placeMenu(750, 580, { width: 160, height: 200 }, viewport)).toEqual({ left: 632, top: 392 });
  });

  it("pins a menu taller than the window to the top", () => {
    expect(placeMenu(100, 500, { width: 160, height: 900 }, viewport)).toEqual({ left: 100, top: 8 });
  });
});

describe("ContextMenu", () => {
  afterEach(() => vi.restoreAllMocks());

  it("opens near the bottom edge inside the window", () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      x: 0, y: 0, left: 0, top: 0, right: 160, bottom: 300, width: 160, height: 300, toJSON: () => ({}),
    });
    render(<ContextMenu x={20} y={window.innerHeight - 10} label="Actions" items={items} onClose={() => {}} />);

    const menu = screen.getByRole("menu", { name: "Actions" });
    expect(menu.style.top).toBe(`${window.innerHeight - 300 - 8}px`);
  });

  it("moves focus with the arrow keys, Home and End", () => {
    render(<ContextMenu x={0} y={0} label="Actions" items={items} onClose={() => {}} />);
    const menu = screen.getByRole("menu");
    const [one, two, three] = screen.getAllByRole("menuitem");
    expect(document.activeElement).toBe(one);

    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(two);
    fireEvent.keyDown(menu, { key: "End" });
    expect(document.activeElement).toBe(three);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(one);
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toBe(three);
    fireEvent.keyDown(menu, { key: "Home" });
    expect(document.activeElement).toBe(one);
  });

  it("gives focus back to its opener when it closes", () => {
    const opener = document.createElement("button");
    document.body.appendChild(opener);
    opener.focus();
    const { unmount } = render(<ContextMenu x={0} y={0} label="Actions" items={items} onClose={() => {}} />);
    expect(document.activeElement).not.toBe(opener);

    unmount();

    expect(document.activeElement).toBe(opener);
    opener.remove();
  });
});
