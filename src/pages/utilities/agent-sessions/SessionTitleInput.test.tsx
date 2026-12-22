import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import SessionTitleInput from "./SessionTitleInput";

it("does not undo a name a model gave while the box was open", () => {
  const onSave = vi.fn();
  const onDone = vi.fn();
  const { rerender } = render(<SessionTitleInput title="the build is broken" onSave={onSave} onDone={onDone} />);
  rerender(<SessionTitleInput title="Fix the build" onSave={onSave} onDone={onDone} />);
  fireEvent.blur(screen.getByLabelText("Session name"));
  expect(onSave).not.toHaveBeenCalled();
  expect(onDone).toHaveBeenCalledTimes(1);
});
