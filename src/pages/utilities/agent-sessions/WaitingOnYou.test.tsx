/**
 * What an orchestrator waits on the user for, above the chat's message box:
 * one item at a time, with one button per option that answers it, Approve
 * for an action Automatic words, and Dismiss.
 */
import { describe, it, expect, vi } from "vitest";
import { useState } from "react";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import "../../../test/tauriMock";
import WaitingOnYou, { FIRST_ITEM, itemVersion, shownIndex, type WaitingView } from "./WaitingOnYou";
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

/** The panel with the sent answers and the view kept outside it, as OrchestratorView keeps them. */
function Harness({
  approvals,
  paused = false,
  send,
  onApprove = vi.fn(),
  onDismiss = vi.fn(),
  untrusted,
  onReviewTrust,
}: {
  approvals: Approval[];
  paused?: boolean;
  send: (key: string, option: string) => Promise<void>;
  onApprove?: (key: string) => void;
  onDismiss?: (key: string) => void;
  untrusted?: number;
  onReviewTrust?: () => void;
}) {
  const [sent, setSent] = useState<Record<string, string>>({});
  const [view, setView] = useState<WaitingView>(FIRST_ITEM);
  return (
    <WaitingOnYou
      approvals={approvals}
      paused={paused}
      sent={sent}
      view={view}
      onView={setView}
      onChoose={async (a, option) => {
        await send(a.key, option);
        setSent((c) => ({ ...c, [itemVersion(a)]: option }));
      }}
      onApprove={onApprove}
      onDismiss={onDismiss}
      onOpenSession={vi.fn()}
      sessionLabel={(id) => (id === "s1" ? "AURA-1" : null)}
      untrusted={untrusted}
      onReviewTrust={onReviewTrust}
    />
  );
}

describe("WaitingOnYou", () => {
  it("shows nothing when nothing waits", () => {
    render(<Harness approvals={[]} send={vi.fn()} />);
    expect(screen.queryByRole("region", { name: "Waiting on you" })).toBeNull();
  });

  it("shows the question with its background open, and no text of what a pick sends", () => {
    const { container } = render(<Harness approvals={[question]} send={vi.fn()} />);
    expect(screen.getByRole("region", { name: "Waiting on you" })).toBeTruthy();
    expect(screen.getByText(question.summary)).toBeTruthy();
    expect(screen.getByText("The task names two branches.").closest("details")).toBeNull();
    expect(screen.getByText("AURA-1")).toBeTruthy();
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
    expect(screen.queryByRole("button", { name: /^Approve to run/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: `Dismiss: ${question.summary}` }));
    expect(onDismiss).toHaveBeenCalledWith("branch");
    fireEvent.click(screen.getByRole("button", { name: "Next item" }));
    fireEvent.click(screen.getByRole("button", { name: /^Approve to run/ }));
    expect(onApprove).toHaveBeenCalledWith("checks: s1");
  });

  it("dismisses any item from its row in the list, without opening it", () => {
    const onDismiss = vi.fn();
    render(<Harness approvals={[question, checks]} send={vi.fn()} onDismiss={onDismiss} />);
    fireEvent.click(screen.getByRole("button", { name: "1 of 2" }));
    fireEvent.click(screen.getByRole("button", { name: `Dismiss: ${checks.summary}` }));
    expect(onDismiss).toHaveBeenCalledWith("checks: s1");
    expect(screen.getByRole("button", { name: `Dismiss: ${question.summary}` })).toBeTruthy();
  });

  it("starts with a row that opens the trust review while scope projects are untrusted", () => {
    const onReviewTrust = vi.fn();
    const { rerender } = render(
      <Harness approvals={[question]} send={vi.fn()} untrusted={2} onReviewTrust={onReviewTrust} />,
    );
    expect(screen.getByText("Workers cannot start in 2 projects until you trust their folders.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Review and trust" }));
    expect(onReviewTrust).toHaveBeenCalledOnce();

    rerender(
      <Harness approvals={[question]} send={vi.fn()} untrusted={0} onReviewTrust={onReviewTrust} />,
    );
    expect(screen.queryByRole("button", { name: "Review and trust" })).toBeNull();
  });

  it("shows the trust row with nothing else waiting", () => {
    const onReviewTrust = vi.fn();
    render(
      <Harness approvals={[]} send={vi.fn()} untrusted={2} onReviewTrust={onReviewTrust} />,
    );
    expect(screen.getByRole("region", { name: "Waiting on you" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Review and trust" }));
    expect(onReviewTrust).toHaveBeenCalledOnce();
  });

  it("shows what picking an option means, and still sends only the option", async () => {
    const send = vi.fn(() => Promise.resolve());
    render(<Harness approvals={[{ ...question, optionNotes: { main: "Ships with the next release." } }]} send={send} />);
    expect(screen.getByText("Ships with the next release.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "main" }));
    await screen.findByText("Sent");
    expect(send).toHaveBeenCalledWith("branch", "main");
  });

  it("shows one item at a time, and the next one once an answered item goes", () => {
    const third: Approval = { ...question, key: "day", summary: "Which day?" };
    const { rerender } = render(<Harness approvals={[question, checks, third]} send={vi.fn()} />);
    expect(screen.queryByText("Looks harmless")).toBeNull();
    expect((screen.getByRole("button", { name: "Previous item" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Next item" }));
    expect(screen.getByText("Looks harmless")).toBeTruthy();
    rerender(<Harness approvals={[question, third]} send={vi.fn()} />);
    expect(screen.getByText("Which day?")).toBeTruthy();
    rerender(<Harness approvals={[question]} send={vi.fn()} />);
    expect(screen.getByText(question.summary)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Next item" })).toBeNull();
  });

  it("stays on the item it shows when an earlier one goes", () => {
    const view: WaitingView = { mode: "item", key: "checks: s1", index: 1 };
    expect(shownIndex([question, checks], view)).toBe(1);
    expect(shownIndex([checks], view)).toBe(0);
    expect(shownIndex([], view)).toBe(0);
  });

  it("lists every item, and opens the one picked", () => {
    render(<Harness approvals={[question, checks]} send={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "1 of 2" }));
    expect(screen.getByText(question.summary)).toBeTruthy();
    fireEvent.click(screen.getByText("Looks harmless"));
    expect(screen.getByRole("button", { name: /^Approve to run/ })).toBeTruthy();
  });

  it("minimises to one line and opens again on the same item", () => {
    render(<Harness approvals={[question, checks]} send={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Next item" }));
    fireEvent.click(screen.getByRole("button", { name: "Minimise" }));
    expect(screen.getByText("2 waiting on you")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Approve to run/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /2 waiting on you/ }));
    expect(screen.getByRole("button", { name: /^Approve to run/ })).toBeTruthy();
  });

  it("keeps the line breaks and HTML of the background, and shows costly markup as plain text", () => {
    const { container, rerender } = render(<Harness approvals={[{ ...question, detail: "One\nTwo <b>raw</b>" }]} send={vi.fn()} />);
    expect(container.querySelector("br")).toBeTruthy();
    expect(container.textContent).toContain("<b>raw</b>");

    const table = `|${"a|".repeat(3000)}\n|${"-|".repeat(3000)}\n${"|x\n".repeat(2000)}`;
    for (const detail of [`${"> ".repeat(5000)}deep`, "*a ".repeat(5000), table]) {
      rerender(<Harness approvals={[{ ...question, detail }]} send={vi.fn()} />);
      expect(container.querySelector(".whitespace-pre-wrap")?.textContent).toBe(detail);
      expect(screen.getByRole("button", { name: "main" })).toBeTruthy();
    }
  });
});
