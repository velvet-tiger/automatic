/**
 * The orchestrator's ledger panel: what needs the user, the work it
 * started, its notes and its recent decisions, in plain words.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import "../../../test/tauriMock";
import { LedgerPanel, decisionText } from "./OrchestratorView";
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
  it("lists what needs the user, open work, notes and the newest decision first", () => {
    const onDismiss = vi.fn();
    const onOpen = vi.fn();
    render(<LedgerPanel ledger={ledger} projectName={() => "App"} onOpenSession={onOpen} onDismiss={onDismiss} />);
    expect(screen.getByText("A deploy needs you")).toBeTruthy();
    expect(screen.getByText("Fix the build")).toBeTruthy();
    expect(screen.getByText("App · Asking · VEL-1")).toBeTruthy();
    expect(screen.queryByText("Old work")).toBeNull();
    expect(screen.getByText("Postgres everywhere", { exact: false })).toBeTruthy();
    const decisions = screen.getByRole("region", { name: "Recent decisions" }).querySelectorAll("li");
    expect(decisions[0].textContent).toContain("Answered a question: the repo uses Postgres");

    fireEvent.click(screen.getByRole("button", { name: "Dismiss: A deploy needs you" }));
    expect(onDismiss).toHaveBeenCalledWith("deploy");
    fireEvent.click(screen.getByText("Fix the build"));
    expect(onOpen).toHaveBeenCalledWith("s1");
  });

  it("says when each section is empty", () => {
    render(<LedgerPanel ledger={null} projectName={(k) => k} onOpenSession={vi.fn()} onDismiss={vi.fn()} />);
    expect(screen.getByText("Nothing waits on you.")).toBeTruthy();
    expect(screen.getByText("No sessions in flight.")).toBeTruthy();
  });

  it("words unknown tools as they are", () => {
    expect(decisionText({ at: "t", tool: "orch_future", target: null, reason: "r", outcome: "o" })).toBe("orch_future: r");
  });
});
