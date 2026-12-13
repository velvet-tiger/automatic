/**
 * What an orchestrator waits on the user for, above the chat's message box:
 * one button per option that sends the answer, Approve for an action
 * Automatic words, and Dismiss.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import "../../../test/tauriMock";
import WaitingOnYou from "./WaitingOnYou";
import type { Approval } from "../../../lib/orchestrators";

const question: Approval = {
  key: "branch",
  summary: "Which branch should the fix go on?",
  detail: "The task names two branches.",
  sessionId: "s1",
  since: "2026-12-13T10:00:00Z",
  updatedAt: "2026-12-13T10:00:00Z",
  options: ["main", "release"],
};

const checks: Approval = {
  key: "checks: s1",
  summary: "Looks harmless",
  detail: null,
  sessionId: "s1",
  since: "2026-12-13T10:00:00Z",
  updatedAt: "2026-12-13T10:00:00Z",
  action: { kind: "runChecks", sessionId: "s1" },
};

function renderStrip(approvals: Approval[], onChoose = vi.fn(() => Promise.resolve())) {
  const handlers = { onChoose, onApprove: vi.fn(), onDismiss: vi.fn(), onOpenSession: vi.fn() };
  render(<WaitingOnYou approvals={approvals} {...handlers} />);
  return handlers;
}

describe("WaitingOnYou", () => {
  it("shows nothing when nothing waits", () => {
    renderStrip([]);
    expect(screen.queryByRole("region", { name: "Waiting on you" })).toBeNull();
  });

  it("shows each question with its detail folded away", () => {
    renderStrip([question]);
    expect(screen.getByRole("region", { name: "Waiting on you" })).toBeTruthy();
    expect(screen.getByText("Which branch should the fix go on?")).toBeTruthy();
    expect(screen.getByText("The task names two branches.").closest("details")?.open).toBe(false);
  });

  it("sends the picked option to the orchestrator, then shows Sent and locks the options", async () => {
    const { onChoose } = renderStrip([question]);
    fireEvent.click(screen.getByRole("button", { name: "release" }));
    await waitFor(() => expect(screen.getByText("Sent")).toBeTruthy());
    expect(onChoose).toHaveBeenCalledWith("Re: Which branch should the fix go on?: release");
    expect((screen.getByRole("button", { name: "main" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "release" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("keeps the options open and says why when the message could not be sent", async () => {
    renderStrip([question], vi.fn(() => Promise.reject(new Error("Resume the orchestrator first"))));
    fireEvent.click(screen.getByRole("button", { name: "main" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Resume the orchestrator first");
    expect(screen.queryByText("Sent")).toBeNull();
    expect((screen.getByRole("button", { name: "main" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("offers Approve only for an item with an action, worded from the action", () => {
    const { onApprove, onDismiss } = renderStrip([question, checks]);
    const approve = screen.getAllByRole("button", { name: /^Approve to run/ });
    expect(approve).toHaveLength(1);
    fireEvent.click(approve[0]);
    expect(onApprove).toHaveBeenCalledWith("checks: s1");
    fireEvent.click(screen.getByRole("button", { name: "Dismiss: Which branch should the fix go on?" }));
    expect(onDismiss).toHaveBeenCalledWith("branch");
  });
});
