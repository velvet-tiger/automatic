import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { KEYBOARD_STEP } from "../lib/sessionColumns";
import ColumnResizeHandle from "./ColumnResizeHandle";

const clampTo300 = (width: number) => Math.min(width, 300);

function renderHandle(overrides: { width?: number; onChange?: (width: number) => void; onDragChange?: (dragging: boolean) => void } = {}) {
  const onChange = overrides.onChange ?? vi.fn();
  const onDragChange = overrides.onDragChange ?? vi.fn();
  render(
    <ColumnResizeHandle
      label="Resize the project column"
      width={overrides.width ?? 200}
      clamp={clampTo300}
      onChange={onChange}
      onDragChange={onDragChange}
    />,
  );
  return { handle: screen.getByRole("separator", { name: "Resize the project column" }), onChange, onDragChange };
}

describe("ColumnResizeHandle", () => {
  it("is a focusable vertical separator that reports its width", () => {
    const { handle } = renderHandle({ width: 210 });
    expect(handle.getAttribute("aria-orientation")).toBe("vertical");
    expect(handle.getAttribute("aria-valuenow")).toBe("210");
    expect(handle.tabIndex).toBe(0);
  });

  it("moves the width by one keyboard step for each arrow key", () => {
    const { handle, onChange } = renderHandle({ width: 200 });
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(onChange).toHaveBeenLastCalledWith(200 + KEYBOARD_STEP);
    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(onChange).toHaveBeenLastCalledWith(200 - KEYBOARD_STEP);
  });

  it("applies the layout limit to a keyboard move", () => {
    const { handle, onChange } = renderHandle({ width: 295 });
    fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(onChange).toHaveBeenLastCalledWith(300);
  });

  it("ignores other keys", () => {
    const { handle, onChange } = renderHandle();
    fireEvent.keyDown(handle, { key: "a" });
    expect(onChange).not.toHaveBeenCalled();
  });

  it("follows the pointer during a drag and reports the drag's start and end", () => {
    const { handle, onChange, onDragChange } = renderHandle({ width: 200 });
    fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientX: 100 });
    expect(onDragChange).toHaveBeenLastCalledWith(true);

    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 140 });
    expect(onChange).toHaveBeenLastCalledWith(240);

    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 200 });
    expect(onChange).toHaveBeenLastCalledWith(300);

    fireEvent.pointerUp(handle, { pointerId: 1, clientX: 200 });
    expect(onDragChange).toHaveBeenLastCalledWith(false);
  });

  it("ignores pointer moves when no drag is in progress", () => {
    const { handle, onChange } = renderHandle();
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 180 });
    expect(onChange).not.toHaveBeenCalled();
  });

  it("does not start a drag from a button other than the main one", () => {
    const { handle, onDragChange } = renderHandle();
    fireEvent.pointerDown(handle, { button: 2, pointerId: 1, clientX: 100 });
    expect(onDragChange).not.toHaveBeenCalled();
  });
});
