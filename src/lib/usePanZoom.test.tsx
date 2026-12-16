import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import {
  clampZoom,
  DRAG_THRESHOLD,
  fitView,
  initialView,
  MAX_ZOOM,
  MIN_ZOOM,
  panBy,
  usePanZoom,
  wheelZoomFactor,
  zoomAt,
  type Size,
} from "./usePanZoom";

describe("pan and zoom maths", () => {
  it("clamps zoom between 25% and 200%", () => {
    expect([clampZoom(0.1), clampZoom(1), clampZoom(5)]).toEqual([MIN_ZOOM, 1, MAX_ZOOM]);
    expect([MIN_ZOOM, MAX_ZOOM]).toEqual([0.25, 2]);
  });

  it("keeps the drawing point under the cursor when zooming", () => {
    const view = { x: 40, y: -20, k: 1 };
    const at = { x: 300, y: 200 };
    const world = { x: (at.x - view.x) / view.k, y: (at.y - view.y) / view.k };
    const next = zoomAt(view, 1.5, at);
    expect(next.k).toBe(1.5);
    expect(world.x * next.k + next.x).toBeCloseTo(at.x, 9);
    expect(world.y * next.k + next.y).toBeCloseTo(at.y, 9);
    expect(zoomAt(view, 10, at).k).toBe(MAX_ZOOM);
  });

  it("starts at 100%, centred across and aligned to the top", () => {
    expect(initialView({ w: 1200, h: 800 }, { w: 1600, h: 600 })).toEqual({ x: 200, y: 0, k: 1 });
  });

  it("fits the whole drawing, centred, within the zoom limits", () => {
    const content: Size = { w: 1200, h: 800 };
    const view = fitView(content, { w: 632, h: 832 });
    expect(view.k).toBeCloseTo(0.5, 9);
    expect(view.x).toBeCloseTo(16, 9);
    expect(view.y).toBeCloseTo((832 - 400) / 2, 9);
    expect(fitView(content, { w: 100, h: 100 }).k).toBe(MIN_ZOOM);
  });

  it("pans by screen pixels and zooms in for a pinch outwards", () => {
    expect(panBy({ x: 1, y: 2, k: 1.5 }, 10, -5)).toEqual({ x: 11, y: -3, k: 1.5 });
    expect(wheelZoomFactor(-10)).toBeGreaterThan(1);
    expect(wheelZoomFactor(10)).toBeLessThan(1);
  });
});

function Harness({ onClick }: { onClick: () => void }) {
  const pz = usePanZoom({ w: 1200, h: 800 });
  return (
    <div ref={pz.ref} data-testid="viewport" tabIndex={0} {...pz.handlers}>
      <span data-testid="view">{`${pz.view.x},${pz.view.y},${pz.view.k}`}</span>
      <button onClick={onClick}>node</button>
    </div>
  );
}

/** A wheel event with modifier keys. happy-dom's WheelEvent drops ctrlKey and metaKey, so they are set by hand. */
function wheel(target: Element, init: { deltaX?: number; deltaY: number; ctrlKey?: boolean; metaKey?: boolean }) {
  const e = new WheelEvent("wheel", { deltaX: init.deltaX ?? 0, deltaY: init.deltaY, bubbles: true, cancelable: true });
  Object.defineProperty(e, "ctrlKey", { value: init.ctrlKey ?? false });
  Object.defineProperty(e, "metaKey", { value: init.metaKey ?? false });
  act(() => {
    target.dispatchEvent(e);
  });
  return e;
}

const view = () => screen.getByTestId("view").textContent!.split(",").map(Number);

describe("usePanZoom", () => {
  it("pans on a drag and swallows the click that ends it", () => {
    const onClick = vi.fn();
    render(<Harness onClick={onClick} />);
    const node = screen.getByRole("button", { name: "node" });
    fireEvent.pointerDown(node, { pointerId: 1, button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(node, { pointerId: 1, clientX: 130, clientY: 90 });
    fireEvent.pointerUp(node, { pointerId: 1, clientX: 130, clientY: 90 });
    fireEvent.click(node);
    expect(view()).toEqual([30, -10, 1]);
    expect(onClick).not.toHaveBeenCalled();
  });

  it("lets a press that moves less than the threshold through as a click", () => {
    const onClick = vi.fn();
    render(<Harness onClick={onClick} />);
    const node = screen.getByRole("button", { name: "node" });
    fireEvent.pointerDown(node, { pointerId: 1, button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(node, { pointerId: 1, clientX: 100 + DRAG_THRESHOLD - 1, clientY: 100 });
    fireEvent.pointerUp(node, { pointerId: 1 });
    fireEvent.click(node);
    expect(view()).toEqual([0, 0, 1]);
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it("pans on a wheel or two-finger scroll and zooms on a pinch or Cmd with the wheel", () => {
    render(<Harness onClick={() => {}} />);
    const viewport = screen.getByTestId("viewport");
    const scroll = wheel(viewport, { deltaX: 5, deltaY: 20 });
    expect(view()).toEqual([-5, -20, 1]);
    expect(scroll.defaultPrevented).toBe(true);
    wheel(viewport, { deltaY: -50, ctrlKey: true });
    expect(view()[2]).toBeGreaterThan(1);
    const zoomed = view()[2]!;
    wheel(viewport, { deltaY: 50, metaKey: true });
    expect(view()[2]).toBeLessThan(zoomed);
  });

  it("zooms with + and - and resets with 0 while the viewport has focus", () => {
    render(<Harness onClick={() => {}} />);
    const viewport = screen.getByTestId("viewport");
    fireEvent.keyDown(viewport, { key: "+" });
    expect(view()[2]).toBeCloseTo(1.2, 9);
    fireEvent.keyDown(viewport, { key: "-" });
    fireEvent.keyDown(viewport, { key: "-" });
    expect(view()[2]).toBeCloseTo(1 / 1.2, 9);
    fireEvent.keyDown(viewport, { key: "0" });
    expect(view()[2]).toBe(1);
    // Keys pressed on a node inside belong to the node.
    fireEvent.keyDown(screen.getByRole("button", { name: "node" }), { key: "+" });
    expect(view()[2]).toBe(1);
  });
});
