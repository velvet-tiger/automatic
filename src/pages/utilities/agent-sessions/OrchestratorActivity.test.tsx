/**
 * The Activity tab: what the orchestrator did, grouped by run, with filters,
 * folded repeats and outcomes in plain words.
 */
import { describe, it, expect } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/react";
import "../../../test/tauriMock";
import OrchestratorActivity from "./OrchestratorActivity";
import type { Decision, WorkItem } from "../../../lib/orchestrators";

const work: WorkItem[] = [
  {
    sessionId: "0e3f5a52-6d7a",
    project: "key-app",
    externalRef: "VEL-671",
    title: "Lift the pin",
    stage: "review",
    startedAt: "2026-12-13T04:00:00Z",
    updatedAt: "2026-12-13T04:00:00Z",
  },
];

const decisions: Decision[] = [
  { at: "2026-12-13T04:00:00Z", tool: "run", target: "run-1", reason: "you sent a message", outcome: "started a run" },
  { at: "2026-12-13T04:01:00Z", tool: "orch_note", target: "merge-permission", reason: "Records the permission.", outcome: "noted" },
  { at: "2026-12-13T04:02:00Z", tool: "orch_merge", target: "0e3f5a52-6d7a", reason: "first try", outcome: "refused by merge.when.checks" },
  { at: "2026-12-13T04:02:20Z", tool: "orch_merge", target: "0e3f5a52-6d7a", reason: "second try", outcome: "refused by merge.when.checks" },
  { at: "2026-12-13T04:03:00Z", tool: "orch_escalate", target: "Set a check command", reason: "Only you can set it.", outcome: "escalated" },
  { at: "2026-12-13T04:04:00Z", tool: "orch_start_session", target: "0e3f5a52-6d7a", reason: "Needs a review.", outcome: "started" },
  { at: "2026-12-13T04:10:00Z", tool: "run", target: "run-1", reason: "idle", outcome: "ended the run; the next event starts a fresh one" },
];

const render_ = (list: Decision[] = decisions) =>
  render(<OrchestratorActivity decisions={list} work={work} projectName={(k) => k} />);

describe("OrchestratorActivity", () => {
  it("groups by run, names targets by task, and words outcomes", () => {
    render_();
    const run = screen.getByRole("region", { name: /^Run / });
    expect(run.textContent).toContain("5 actions, 2 refused, 1 asked you");
    expect(within(run).getAllByText("VEL-671 Lift the pin").length).toBeGreaterThan(0);
    expect(within(run).queryByText(/0e3f5a52/)).toBeNull();
    expect(within(run).getByText("Merge permission")).toBeTruthy();
    const refused = within(run).getByText("Refused: checks have not passed");
    expect(refused.className).toContain("text-danger");
    expect(within(run).getByText("Escalated").className).toContain("text-warning");
    expect(within(run).getByText("Started").className).toContain("text-success");
    expect(screen.queryByText(/merge\.when\.checks/)).toBeNull();
  });

  it("folds repeats into one row that opens to each reason", () => {
    render_();
    const folded = screen.getByRole("button", { expanded: false });
    expect(folded.textContent).toContain("×2");
    expect(screen.getByText("second try")).toBeTruthy();
    expect(screen.queryByText(/first try/)).toBeNull();
    fireEvent.click(folded);
    expect(folded.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText(/first try/)).toBeTruthy();
    expect(screen.getByText(/second try/)).toBeTruthy();
  });

  it("hides run starts and stops until asked", () => {
    render_();
    expect(screen.queryByText("you sent a message")).toBeNull();
    fireEvent.click(screen.getByRole("checkbox", { name: "Show run starts and stops" }));
    expect(screen.getByText("you sent a message")).toBeTruthy();
    expect(screen.getByText("idle")).toBeTruthy();
  });

  it("filters by kind, with a count on each chip", () => {
    render_();
    expect(screen.getByRole("button", { name: "All 5" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Refused 2" }));
    expect(screen.queryByText("Only you can set it.")).toBeNull();
    expect(screen.getByText("Refused: checks have not passed")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Asked you 1" }));
    expect(screen.getByText("Only you can set it.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Started and merged 1" }));
    expect(screen.getByText("Needs a review.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Notes 1" }));
    expect(screen.getByText("Records the permission.")).toBeTruthy();
    expect(screen.queryByText("Needs a review.")).toBeNull();
  });

  it("puts entries outside any run under Between runs", () => {
    render_([{ at: "2026-12-13T05:00:00Z", tool: "orch_send", target: "0e3f5a52-6d7a", reason: "nudge", outcome: "sent" }]);
    expect(screen.getByRole("region", { name: /^Between runs/ }).textContent).toContain("Sent a message");
  });

  it("says when there is nothing, or nothing matches", () => {
    const { unmount } = render_([]);
    expect(screen.getByText(/Nothing yet/)).toBeTruthy();
    unmount();
    render_([decisions[0]]);
    expect(screen.getByText("Nothing matches this filter.")).toBeTruthy();
  });
});
