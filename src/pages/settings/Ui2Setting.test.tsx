import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { isUi2On, setUi2 } from "../../lib/ui2";
import Ui2Setting from "./Ui2Setting";

afterEach(() => {
  setUi2(false);
  localStorage.clear();
});

describe("Ui2Setting", () => {
  it("starts unchecked and says the look is a preview", () => {
    render(<Ui2Setting />);
    const box = screen.getByRole("checkbox", { name: "UI 2.0" });
    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription(/off by default/);
  });

  it("turns UI 2.0 on and off at once", () => {
    render(<Ui2Setting />);
    const box = screen.getByRole("checkbox", { name: "UI 2.0" });
    fireEvent.click(box);
    expect(box).toBeChecked();
    expect(isUi2On()).toBe(true);
    expect(document.documentElement.getAttribute("data-ui")).toBe("2");
    fireEvent.click(box);
    expect(box).not.toBeChecked();
    expect(isUi2On()).toBe(false);
    expect(document.documentElement.hasAttribute("data-ui")).toBe(false);
  });
});
