/**
 * The orchestrator's ledger panel: the work it started, its notes and its
 * recent decisions, in plain words. What waits on the user is not in the
 * ledger panel: it shows above the message box (WaitingOnYou).
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import "../../../test/tauriMock";
import { IdleRun, LedgerPanel, decisionText } from "./OrchestratorView";
import type { Ledger } from "../../../lib/orchestrators";

const ledger: Ledger = {
  work: [
    {
      sessionId: "s1",
      project: "key-app",
      externalRef: "VEL-1",
      title: "Fix the build",
      stage: "question",
      startedAt: "2026-12-12T10:00:00Z",
      updatedAt: "2026-12-12T10:00:00Z",
    },
    {
      sessionId: "s2",
      project: "key-app",
      externalRef: null,
      title: "Old work",
      stage: "ended",
      startedAt: "2026-12-12T09:00:00Z",
      updatedAt: "2026-12-12T09:00:00Z",
    },
  ],
  approvals: [
    { key: "deploy", summary: "A deploy needs you", detail: null, sessionId: null, since: "2026-12-12T10:00:00Z", updatedAt: "2026-12-12T10:00:00Z" },
  ],
  decisions: [
    { at: "2026-12-12T10:00:00Z", tool: "orch_note", target: "db", reason: "first", outcome: "noted" },
    { at: "2026-12-12T11:00:00Z", tool: "orch_answer", target: "s1 r1", reason: "the repo uses Postgres", outcome: "answered" },
  ],
  notes: { db: { text: "Postgres everywhere", at: "2026-12-12T10:00:00Z" } },
};

describe("LedgerPanel", () => {
  it("lists open work, notes and the newest decision first, and leaves out what needs the user", () => {
    const onOpen = vi.fn();
    render(<LedgerPanel ledger={ledger} projectName={() => "App"} onOpenSession={onOpen} />);
    expect(screen.queryByText("A deploy needs you")).toBeNull();
    expect(screen.queryByRole("region", { name: "Needs you" })).toBeNull();
    expect(screen.getByText("Fix the build")).toBeTruthy();
    expect(screen.getByText("App · Asking · VEL-1")).toBeTruthy();
    expect(screen.queryByText("Old work")).toBeNull();
    expect(screen.getByText("Postgres everywhere", { exact: false })).toBeTruthy();
    const decisions = screen.getByRole("region", { name: "Recent decisions" }).querySelectorAll("li");
    expect(decisions[0].textContent).toContain("Answered a question: the repo uses Postgres");

    fireEvent.click(screen.getByText("Fix the build"));
    expect(onOpen).toHaveBeenCalledWith("s1");
  });

  it("says when each section is empty", () => {
    const empty: Ledger = { work: [], approvals: [], decisions: [], notes: {} };
    render(<LedgerPanel ledger={empty} projectName={(k) => k} onOpenSession={vi.fn()} />);
    expect(screen.getByText("No sessions in flight.")).toBeTruthy();
    expect(screen.getByText("No notes yet.")).toBeTruthy();
  });

  it("shows loading and errors instead of empty sections", () => {
    const { rerender } = render(<LedgerPanel ledger={null} projectName={(k) => k} onOpenSession={vi.fn()} />);
    expect(screen.getByText("Loading the ledger…")).toBeTruthy();
    expect(screen.queryByText("No sessions in flight.")).toBeNull();
    rerender(<LedgerPanel ledger={null} error="Could not read the ledger: denied" projectName={(k) => k} onOpenSession={vi.fn()} />);
    expect(screen.getByRole("alert").textContent).toContain("denied");
  });

  it("shows decision outcomes in plain words", () => {
    const refused: Ledger = {
      ...ledger,
      decisions: [{ at: "2026-12-12T12:00:00Z", tool: "orch_merge", target: "s1", reason: "queue", outcome: "refused by merge.when.review" }],
    };
    render(<LedgerPanel ledger={refused} projectName={() => "App"} onOpenSession={vi.fn()} />);
    expect(screen.getByText("Refused: the work has no approved review", { exact: false })).toBeTruthy();
    expect(screen.queryByText(/merge\.when\.review/)).toBeNull();
  });

  it("words unknown tools as they are, and names orch_resolve", () => {
    expect(decisionText({ at: "t", tool: "orch_future", target: null, reason: "r", outcome: "o" })).toBe("orch_future: r");
    expect(decisionText({ at: "t", tool: "orch_resolve", target: "deploy", reason: "done", outcome: "resolved" })).toBe(
      "Cleared a question: done",
    );
  });
});

describe("IdleRun", () => {
  it("shows what waits on the user right above its message box", () => {
    render(<IdleRun paused={false} aboveComposer={<p>Waiting strip</p>} onSend={vi.fn()} />);
    const strip = screen.getByText("Waiting strip");
    const box = screen.getByLabelText("Message to the orchestrator");
    expect(strip.compareDocumentPosition(box) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});
