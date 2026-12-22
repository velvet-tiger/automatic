import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { getStoredTheme, setStoredTheme } from "../lib/theme";
import { setUi2 } from "../lib/ui2";
import { SidebarThemeSwitcher } from "./SidebarThemeSwitcher";

beforeEach(() => setStoredTheme("dark"));

afterEach(() => {
  setUi2(false);
  localStorage.clear();
});

describe("SidebarThemeSwitcher in UI 2.0", () => {
  beforeEach(() => setUi2(true));

  it("opens the theme list from a button named after the current theme, and applies a choice", () => {
    render(<SidebarThemeSwitcher />);
    const button = screen.getByRole("button", { name: "Theme: Dark" });
    expect(button).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(screen.getByRole("button", { name: "Cyberpunk" }));
    expect(getStoredTheme()).toBe("cyberpunk");
    expect(screen.queryByRole("button", { name: "Coral" })).toBeNull();
    expect(screen.getByRole("button", { name: "Theme: Cyberpunk" })).toBeInTheDocument();
  });

  it("closes the list on Escape without changing the theme", () => {
    render(<SidebarThemeSwitcher />);
    fireEvent.click(screen.getByRole("button", { name: "Theme: Dark" }));
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("button", { name: "Cyberpunk" })).toBeNull();
    expect(getStoredTheme()).toBe("dark");
  });
});
