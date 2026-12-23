import { describe, it, expect, afterEach, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { DropdownMenu, preferredAlignOf, stripHorizontalPlacement, stripVerticalPlacement } from "./DropdownMenu";

interface Rect {
  top: number;
  bottom: number;
  left?: number;
  right?: number;
}

// happy-dom has no layout engine, so each element reports the rect the test gives it.
function stubLayout(rects: Record<string, Rect>, menuHeight: number, menuWidth = 0) {
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const rect = rects[this.dataset.testid ?? ""] ?? { top: 0, bottom: 0 };
    const left = rect.left ?? 0;
    const right = rect.right ?? 0;
    return {
      top: rect.top,
      bottom: rect.bottom,
      left,
      right,
      width: right - left,
      height: rect.bottom - rect.top,
      x: left,
      y: rect.top,
      toJSON: () => ({}),
    };
  });
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(menuHeight);
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(menuWidth);
}

// A scroll container. Set both axes: happy-dom does not derive overflow-x from overflow-y as browsers do.
function renderMenu(className = "absolute right-0 w-72") {
  render(
    <div data-testid="scroller" style={{ overflowX: "auto", overflowY: "auto" }}>
      <div data-testid="anchor" className="relative">
        <DropdownMenu className={className}>
          <span>menu body</span>
        </DropdownMenu>
      </div>
    </div>,
  );
  return screen.getByText("menu body").parentElement!;
}

describe("DropdownMenu", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("opens below the trigger when it fits in the scroll container", () => {
    stubLayout({ scroller: { top: 80, bottom: 600 }, anchor: { top: 100, bottom: 120 } }, 288);
    const menu = renderMenu();
    expect(menu.className).toContain("top-full mt-1");
    expect(menu.className).not.toContain("bottom-full");
  });

  it("flips above the trigger when the scroll container's bottom edge is too close", () => {
    stubLayout({ scroller: { top: 80, bottom: 600 }, anchor: { top: 560, bottom: 580 } }, 288);
    const menu = renderMenu();
    expect(menu.className).toContain("bottom-full mb-1");
    expect(menu.className).not.toContain("top-full");
  });

  it("ignores a caller's top-full when it flips above the trigger", () => {
    stubLayout({ scroller: { top: 80, bottom: 600 }, anchor: { top: 560, bottom: 580 } }, 288);
    const menu = renderMenu("absolute right-0 top-full mt-2 w-72");
    expect(menu.className).toContain("bottom-full mb-1");
    expect(menu.className).not.toContain("top-full");
    expect(menu.className).not.toContain("mt-2");
  });

  it("lines up with the left edge when a right-aligned menu would run past the scroll container's left edge", () => {
    stubLayout(
      {
        scroller: { top: 80, bottom: 600, left: 159, right: 1000 },
        anchor: { top: 100, bottom: 120, left: 184, right: 275 },
      },
      288,
      544,
    );
    const menu = renderMenu("absolute right-0 w-[34rem]");
    expect(menu.className).toContain("left-0");
    expect(menu.className).not.toContain("right-0");
    expect(menu.style.maxWidth).toBe("");
  });

  it("keeps the right edge when the menu fits from it", () => {
    stubLayout(
      {
        scroller: { top: 80, bottom: 600, left: 0, right: 1000 },
        anchor: { top: 100, bottom: 120, left: 500, right: 540 },
      },
      288,
      300,
    );
    const menu = renderMenu("absolute right-0 w-72");
    expect(menu.className).toContain("right-0");
    expect(menu.className).not.toContain("left-0");
  });

  it("keeps a caller's left edge when the menu fits from it", () => {
    stubLayout(
      {
        scroller: { top: 80, bottom: 600, left: 0, right: 1000 },
        anchor: { top: 100, bottom: 120, left: 500, right: 540 },
      },
      288,
      300,
    );
    const menu = renderMenu("absolute left-0 w-72");
    expect(menu.className).toContain("left-0");
    expect(menu.className).not.toContain("right-0");
  });

  it("caps the width at the room on its edge when neither edge fits", () => {
    // Right-aligned room is 150px and left-aligned room is 100px. A 544px menu fits neither.
    stubLayout(
      {
        scroller: { top: 80, bottom: 600, left: 0, right: 200 },
        anchor: { top: 100, bottom: 120, left: 100, right: 150 },
      },
      288,
      544,
    );
    const menu = renderMenu("absolute right-0 w-[34rem]");
    expect(menu.className).toContain("right-0");
    expect(menu.style.maxWidth).toBe("150px");
  });
});

describe("DropdownMenu floating over the page", () => {
  const FLOATING = { matchWidth: true, onAnchorHidden: () => {} };

  /** Reports the anchor lower down while the menu is still in the page flow, as a new scrollbar would. */
  function stubFloating(menuHeight: () => number) {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      if (this.dataset.testid !== "anchor") return new DOMRect(0, 0, 0, 0);
      const floats = (this.lastElementChild as HTMLElement | null)?.style.position === "fixed";
      return new DOMRect(40, floats ? 100 : 130, 200, 20);
    });
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(menuHeight);
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(200);
  }

  function menuWith(body: string) {
    return (
      <div data-testid="anchor" className="relative">
        <DropdownMenu className="absolute left-0" floating={FLOATING}>
          <span>{body}</span>
        </DropdownMenu>
      </div>
    );
  }

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("measures its anchor after leaving the page flow", () => {
    stubFloating(() => 80);
    render(menuWith("choices"));
    // The anchor ends at 120 once the menu floats, and at 150 before.
    expect(screen.getByText("choices").parentElement!.style.top).toBe("124px");
  });

  it("makes room for choices that arrive while it is open", () => {
    let height = 70;
    stubFloating(() => height);
    const { rerender } = render(menuWith("two choices"));
    expect(screen.getByText("two choices").parentElement!.style.maxHeight).toBe("70px");
    height = 288;
    rerender(menuWith("many choices"));
    expect(screen.getByText("many choices").parentElement!.style.maxHeight).toBe("288px");
  });
});

describe("stripVerticalPlacement", () => {
  it("removes vertical placement classes and keeps the rest", () => {
    expect(stripVerticalPlacement("absolute right-0 top-full md:bottom-2 -mt-1 mb-4 w-72 max-h-72 border-b")).toBe(
      "absolute right-0 w-72 max-h-72 border-b",
    );
  });
});

describe("stripHorizontalPlacement", () => {
  it("removes horizontal placement classes and keeps the rest", () => {
    expect(stripHorizontalPlacement("absolute right-0 md:left-2 -left-1 z-50 w-[34rem] text-left")).toBe(
      "absolute z-50 w-[34rem] text-left",
    );
  });
});

describe("preferredAlignOf", () => {
  it("prefers the left edge only when the caller sets a left class", () => {
    expect(preferredAlignOf("absolute left-0 w-72")).toBe("left");
    expect(preferredAlignOf("absolute right-0 w-72")).toBe("right");
    expect(preferredAlignOf("absolute w-72")).toBe("right");
  });
});
