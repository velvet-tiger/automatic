import { describe, it, expect, beforeEach } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import WhatsNewModal from "./WhatsNewModal";

const show = { version: "1.45.0", action: "show", notes: "### Added\n\n- Release notes after an update." };

describe("WhatsNewModal", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("shows the notes and records the version on OK", async () => {
    mockInvoke({ get_whats_new: show });
    render(<WhatsNewModal ready hidden={false} />);

    expect(await screen.findByRole("dialog", { name: "What's new in 1.45.0" })).toBeTruthy();
    expect(screen.getByText("Release notes after an update.")).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalledWith("mark_whats_new_seen");

    await userEvent.click(screen.getByRole("button", { name: "OK" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(invokeMock).toHaveBeenCalledWith("mark_whats_new_seen");
  });

  it("records a fresh install without showing anything", async () => {
    mockInvoke({ get_whats_new: { version: "1.45.0", action: "record" } });
    render(<WhatsNewModal ready hidden={false} />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("mark_whats_new_seen"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows nothing for a version already seen", async () => {
    mockInvoke({ get_whats_new: { version: "1.45.0", action: "none" } });
    render(<WhatsNewModal ready hidden={false} />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_whats_new"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(invokeMock).not.toHaveBeenCalledWith("mark_whats_new_seen");
  });

  it("shows nothing when the settings cannot be read", async () => {
    mockInvoke({ get_whats_new: () => Promise.reject("settings.json is not valid JSON") });
    render(<WhatsNewModal ready hidden={false} />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_whats_new"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(invokeMock).not.toHaveBeenCalledWith("mark_whats_new_seen");
  });

  it("waits until ready before checking", async () => {
    mockInvoke({ get_whats_new: show });
    const { rerender } = render(<WhatsNewModal ready={false} hidden={false} />);

    expect(invokeMock).not.toHaveBeenCalled();
    rerender(<WhatsNewModal ready hidden={false} />);

    expect(await screen.findByRole("dialog", { name: "What's new in 1.45.0" })).toBeTruthy();
  });

  it("checks while the first-run wizard shows, so a fresh install is recorded before the wizard finishes", async () => {
    mockInvoke({ get_whats_new: { version: "1.45.0", action: "record" } });
    const { rerender } = render(<WhatsNewModal ready hidden />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("mark_whats_new_seen"));
    // The wizard closes. No second check runs, so the notes never show.
    rerender(<WhatsNewModal ready hidden={false} />);
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "get_whats_new")).toHaveLength(1);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("stays behind the wizard and ignores Escape until it closes", async () => {
    mockInvoke({ get_whats_new: show });
    const { rerender } = render(<WhatsNewModal ready hidden />);

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_whats_new"));
    expect(screen.queryByRole("dialog")).toBeNull();
    await userEvent.keyboard("{Escape}");
    expect(invokeMock).not.toHaveBeenCalledWith("mark_whats_new_seen");

    rerender(<WhatsNewModal ready hidden={false} />);
    expect(await screen.findByRole("dialog", { name: "What's new in 1.45.0" })).toBeTruthy();
  });
});
