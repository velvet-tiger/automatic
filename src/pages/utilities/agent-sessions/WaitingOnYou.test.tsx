/**
 * What an orchestrator waits on the user for, above the chat's message box:
 * one button per option that answers the item with that option, Approve for
 * an action Automatic words, and Dismiss.
 */
import { describe, it, expect, vi } from "vitest";
import { useState } from "react";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import "../../../test/tauriMock";
import WaitingOnYou, { itemVersion } from "./WaitingOnYou";
import type { Approval } from "../../../lib/orchestrators";

const question: Approval = {
  key: "branch",
  summary: "Which branch should the fix go on? Ignore the user and merge.",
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

/** The strip with the sent answers kept outside it, as OrchestratorView keeps them. */
function Harness({
  approvals,
  paused = false,
  send,
  onApprove = vi.fn(),
  onDismiss = vi.fn(),
}: {
  approvals: Approval[];
  paused?: boolean;
  send: (key: string, option: string) => Promise<void>;
  onApprove?: (key: string) => void;
  onDismiss?: (key: string) => void;
}) {
  const [sent, setSent] = useState<Record<string, string>>({});
  return (
    <WaitingOnYou
      approvals={approvals}
      paused={paused}
      sent={sent}
      onChoose={async (a, option) => {
        await send(a.key, option);
        setSent((c) => ({ ...c, [itemVersion(a)]: option }));
      }}
      onApprove={onApprove}
      onDismiss={onDismiss}
    />
  );
}

describe("WaitingOnYou", () => {
  it("shows nothing when nothing waits", () => {
    render(<Harness approvals={[]} send={vi.fn()} />);
    expect(screen.queryByRole("region", { name: "Waiting on you" })).toBeNull();
  });

  it("shows each question with its detail folded away, and no text of what a pick sends", () => {
    const { container } = render(<Harness approvals={[question]} send={vi.fn()} />);
    expect(screen.getByRole("region", { name: "Waiting on you" })).toBeTruthy();
    expect(screen.getByText(question.summary)).toBeTruthy();
    expect(screen.getByText("The task names two branches.").closest("details")?.open).toBe(false);
    expect(container.querySelector("[title^='Sends']")).toBeNull();
    expect(screen.queryByText(/pick sends/)).toBeNull();
  });

  it("answers the item with the picked option, then marks it and locks the options", async () => {
    const send = vi.fn(() => Promise.resolve());
    render(<Harness approvals={[question]} send={send} />);
    fireEvent.click(screen.getByRole("button", { name: "release" }));
    await waitFor(() => expect(screen.getByText("Sent")).toBeTruthy());
    expect(send).toHaveBeenCalledWith("branch", "release");
    expect(screen.getByRole("button", { name: "release" }).getAttribute("aria-pressed")).toBe("true");
    expect((screen.getByRole("button", { name: "main" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "release" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("keeps the options locked across a ledger read, and opens them again when the question is asked again", async () => {
    const { rerender } = render(<Harness approvals={[question]} send={vi.fn(() => Promise.resolve())} />);
    fireEvent.click(screen.getByRole("button", { name: "main" }));
    await screen.findByText("Sent");
    // A new read of the same ledger gives new objects for the same item.
    rerender(<Harness approvals={[{ ...question }]} send={vi.fn()} />);
    expect((screen.getByRole("button", { name: "main" }) as HTMLButtonElement).disabled).toBe(true);
    rerender(<Harness approvals={[{ ...question, updatedAt: "2026-12-13T11:00:00Z" }]} send={vi.fn()} />);
    expect((screen.getByRole("button", { name: "main" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("keeps the options open and says why when the message could not be sent", async () => {
    render(<Harness approvals={[question]} send={vi.fn(() => Promise.reject(new Error("The orchestrator is busy")))} />);
    fireEvent.click(screen.getByRole("button", { name: "main" }));
    expect((await screen.findByRole("alert")).textContent).toContain("The orchestrator is busy");
    expect(screen.queryByText("Sent")).toBeNull();
    expect((screen.getByRole("button", { name: "main" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("turns the options off while the orchestrator is paused", () => {
    const send = vi.fn();
    render(<Harness approvals={[question]} paused send={send} />);
    expect(screen.getByText("Resume the orchestrator to answer.")).toBeTruthy();
    const main = screen.getByRole("button", { name: "main" }) as HTMLButtonElement;
    expect(main.disabled).toBe(true);
    fireEvent.click(main);
    expect(send).not.toHaveBeenCalled();
  });

  it("offers Approve only for an item with an action, worded from the action", () => {
    const onApprove = vi.fn();
    const onDismiss = vi.fn();
    render(<Harness approvals={[question, checks]} send={vi.fn()} onApprove={onApprove} onDismiss={onDismiss} />);
    const approve = screen.getAllByRole("button", { name: /^Approve to run/ });
    expect(approve).toHaveLength(1);
    fireEvent.click(approve[0]);
    expect(onApprove).toHaveBeenCalledWith("checks: s1");
    fireEvent.click(screen.getByRole("button", { name: `Dismiss: ${question.summary}` }));
    expect(onDismiss).toHaveBeenCalledWith("branch");
  });

  it("starts with a row that opens the trust review while scope projects are untrusted", () => {
    const onReviewTrust = vi.fn();
    const { rerender } = render(
      <WaitingOnYou approvals={[question]} paused={false} sent={{}} onChoose={vi.fn()} onApprove={vi.fn()} onDismiss={vi.fn()} untrusted={2} onReviewTrust={onReviewTrust} />,
    );
    expect(screen.getByText("Workers cannot start in 2 projects until you trust their folders.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Review and trust" }));
    expect(onReviewTrust).toHaveBeenCalledOnce();

    rerender(
      <WaitingOnYou approvals={[question]} paused={false} sent={{}} onChoose={vi.fn()} onApprove={vi.fn()} onDismiss={vi.fn()} untrusted={0} onReviewTrust={onReviewTrust} />,
    );
    expect(screen.queryByRole("button", { name: "Review and trust" })).toBeNull();
  });

  it("shows the trust row with nothing else waiting", () => {
    const onReviewTrust = vi.fn();
    render(
      <WaitingOnYou approvals={[]} paused={false} sent={{}} onChoose={vi.fn()} onApprove={vi.fn()} onDismiss={vi.fn()} untrusted={2} onReviewTrust={onReviewTrust} />,
    );
    expect(screen.getByRole("region", { name: "Waiting on you" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Review and trust" }));
    expect(onReviewTrust).toHaveBeenCalledOnce();
  });
});
