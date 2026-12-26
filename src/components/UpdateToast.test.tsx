import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import UpdateToast, { DISMISSED_UPDATE_KEY } from "./UpdateToast";

const update = vi.hoisted(() => ({
  status: "ready" as string,
  updateInfo: { version: "1.55.0" } as { version: string } | null,
  restartApp: vi.fn(),
}));

vi.mock("../contexts/UpdateContext", () => ({
  useUpdate: () => update,
}));

const READY_TEXT = /is ready to install/;

describe("UpdateToast", () => {
  beforeEach(() => {
    localStorage.clear();
    update.status = "ready";
    update.updateInfo = { version: "1.55.0" };
    update.restartApp.mockClear();
  });

  afterEach(() => {
    cleanup();
  });

  it("renders nothing unless an update is ready", () => {
    update.status = "downloading";
    const { container } = render(<UpdateToast />);
    expect(container.innerHTML).toBe("");
  });

  it("shows the ready version with Restart Now and a dismiss button", () => {
    render(<UpdateToast />);
    expect(screen.queryByText("Automatic 1.55.0 is ready to install.")).not.toBeNull();
    expect(screen.queryByRole("button", { name: "Restart Now" })).not.toBeNull();
    expect(screen.queryByRole("button", { name: "Dismiss update notice" })).not.toBeNull();
  });

  it("hides after dismiss and stays hidden after a remount", () => {
    const { unmount } = render(<UpdateToast />);
    fireEvent.click(screen.getByRole("button", { name: "Dismiss update notice" }));
    expect(screen.queryByText(READY_TEXT)).toBeNull();
    expect(localStorage.getItem(DISMISSED_UPDATE_KEY)).toBe("1.55.0");

    unmount();
    render(<UpdateToast />);
    expect(screen.queryByText(READY_TEXT)).toBeNull();
  });

  it("shows again when a different version is ready", () => {
    localStorage.setItem(DISMISSED_UPDATE_KEY, "1.55.0");
    update.updateInfo = { version: "1.56.0" };
    render(<UpdateToast />);
    expect(screen.queryByText("Automatic 1.56.0 is ready to install.")).not.toBeNull();
  });

  it("keeps Restart Now working", () => {
    render(<UpdateToast />);
    fireEvent.click(screen.getByRole("button", { name: "Restart Now" }));
    expect(update.restartApp).toHaveBeenCalledTimes(1);
  });
});
