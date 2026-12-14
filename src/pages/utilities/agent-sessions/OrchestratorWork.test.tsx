/**
 * The Work tab: the workers an orchestrator started, from live worker
 * state, open ones first, by task, project, status and last activity.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import "../../../test/tauriMock";
import OrchestratorWork from "./OrchestratorWork";
import type { WorkRow } from "../../../lib/orchestrators";

const row = (over: Partial<WorkRow>): WorkRow => ({
  sessionId: "s1",
  project: "key-app",
  externalRef: null,
  title: "Task",
  status: "working",
  since: "2026-12-12T09:00:00Z",
  reviews: null,
  ...over,
});

describe("OrchestratorWork", () => {
  it("lists open work first, newest activity first, then merged and ended work muted", () => {
    const work = [
      row({ sessionId: "merged", title: "Merged work", status: "done", since: "2026-12-12T12:00:00Z" }),
      row({ sessionId: "older", title: "Older work", status: "review", since: "2026-12-12T09:00:00Z" }),
      row({ sessionId: "newer", title: "Newer work", externalRef: "VEL-2", status: "mergeQueue", since: "2026-12-12T11:00:00Z" }),
    ];
    render(<OrchestratorWork work={work} projectName={() => "App"} onOpenSession={vi.fn()} />);
    const rows = screen.getAllByRole("row").slice(1);
    expect(rows.map((r) => r.querySelector("td")?.textContent)).toEqual(["VEL-2Newer work", "Older work", "Merged work"]);
    expect(rows[0].textContent).toContain("App");
    expect(rows[0].textContent).toContain("Ready to merge");
    expect(rows[2].textContent).toContain("Merged");
    expect(rows[2].className).toContain("text-text-muted");
    expect(rows[0].className).not.toContain("text-text-muted");
  });

  it("says who holds a held worker and marks a review", () => {
    const work = [
      row({ sessionId: "a", title: "Paused work", status: "heldByPause", since: "2026-12-12T12:00:00Z" }),
      row({ sessionId: "b", title: "Held work", status: "heldByOrchestrator", since: "2026-12-12T11:00:00Z" }),
      row({ sessionId: "c", title: "Review of the fix", status: "idle", reviews: "a", since: "2026-12-12T10:00:00Z" }),
      row({ sessionId: "d", title: "Handed work", status: "heldByOrchestrator", heldBy: "o2", heldByName: "Reviewer", since: "2026-12-12T09:00:00Z" }),
      row({ sessionId: "e", title: "Orphan", status: "heldByOrchestrator", heldBy: "o3", heldByName: null, since: "2026-12-12T08:00:00Z" }),
    ];
    render(<OrchestratorWork work={work} projectName={(k) => k} onOpenSession={vi.fn()} />);
    const rows = screen.getAllByRole("row").slice(1);
    expect(rows[0].textContent).toContain("Held: paused by you");
    expect(rows[1].textContent).toContain("Held by the orchestrator");
    expect(rows[2].querySelector("td")?.textContent).toBe("ReviewReview of the fix");
    expect(rows[2].textContent).toContain("Idle");
    expect(rows[3].textContent).toContain("Held by Reviewer");
    expect(rows[4].textContent).toContain("Held by another orchestrator");
  });

  it("opens a session from anywhere in its row, once", () => {
    const onOpen = vi.fn();
    render(<OrchestratorWork work={[row({ title: "Fix the build" })]} projectName={(k) => k} onOpenSession={onOpen} />);
    fireEvent.click(screen.getByText("Fix the build"));
    fireEvent.click(screen.getByText("key-app"));
    expect(onOpen.mock.calls).toEqual([["s1"], ["s1"]]);
  });

  it("says when there is no work", () => {
    render(<OrchestratorWork work={[]} projectName={(k) => k} onOpenSession={vi.fn()} />);
    expect(screen.getByText(/No sessions yet/)).toBeTruthy();
  });
});
