/**
 * Where the menu over selected text goes. It keeps its natural size near an
 * edge, stays inside its container, and does not cover the selection.
 */
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { SelectionMenu } from "./SelectionMenu";

const CONTAINER = new DOMRect(100, 50, 600, 400);
const MENU = { width: 400, height: 30 };

function Chat() {
  const container = useRef<HTMLDivElement>(null);
  const conversation = useRef<HTMLDivElement>(null);
  return (
    <div ref={container} data-testid="container">
      <div ref={conversation}>
        <p data-assistant-reply="">Some reply text</p>
      </div>
      <SelectionMenu container={container} conversation={conversation} onSave={() => {}} onQuote={() => {}} onNewSession={() => {}} />
    </div>
  );
}

/** Select the reply, drawn at `selected` in the window, and return the menu. */
function openMenuOver(selected: DOMRect): HTMLElement {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    if (this.dataset.testid === "container") return CONTAINER;
    if (this.getAttribute("role") === "menu") return new DOMRect(0, 0, MENU.width, MENU.height);
    return new DOMRect();
  });
  render(<Chat />);
  const text = screen.getByText("Some reply text");
  const range = document.createRange();
  range.selectNodeContents(text);
  range.getBoundingClientRect = () => selected;
  const selection = window.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  vi.spyOn(selection, "getRangeAt").mockReturnValue(range);
  fireEvent.mouseUp(text);
  return screen.getByRole("menu", { name: "Selected text" });
}

afterEach(() => vi.restoreAllMocks());

describe("SelectionMenu placement", () => {
  it("opens above the selection, lined up with its left edge", () => {
    expect(openMenuOver(new DOMRect(150, 250, 80, 20))).toHaveStyle({ left: "50px", top: "162px" });
  });

  it("moves left to stay inside the container near its right edge", () => {
    expect(openMenuOver(new DOMRect(620, 250, 60, 20))).toHaveStyle({ left: "192px", top: "162px" });
  });

  it("opens below a selection that has no room above it", () => {
    expect(openMenuOver(new DOMRect(150, 60, 80, 20))).toHaveStyle({ left: "50px", top: "38px" });
  });

  it("stays inside the container when the selection fills it", () => {
    expect(openMenuOver(new DOMRect(150, 20, 80, 500))).toHaveStyle({ left: "50px", top: "8px" });
  });

  it("keeps each label on one line", () => {
    openMenuOver(new DOMRect(620, 250, 60, 20));
    for (const item of screen.getAllByRole("menuitem")) expect(item).toHaveClass("whitespace-nowrap");
    expect(screen.getByRole("menu")).toHaveClass("w-max");
  });
});
