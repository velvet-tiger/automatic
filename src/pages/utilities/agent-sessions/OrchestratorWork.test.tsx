/**
 * The Work tab: the sessions an orchestrator started, live ones first, by
 * task, project, stage and last update.
 */
import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent } from "@testing-library/react";
import "../../../test/tauriMock";
import OrchestratorWork from "./OrchestratorWork";
import type { WorkItem } from "../../../lib/orchestrators";

const item = (over: Partial<WorkItem>): WorkItem => ({
  sessionId: "s1",
  project: "key-app",
  externalRef: null,
  title: "Task",
  stage: "working",
  startedAt: "2026-12-12T09:00:00Z",
  updatedAt: "2026-12-12T09:00:00Z",
  ...over,
});

describe("OrchestratorWork", () => {
  it("lists live work first, newest update first, then ended and merged work muted", () => {
    const work = [
      item({ sessionId: "merged", title: "Merged work", stage: "done", updatedAt: "2026-12-12T12:00:00Z" }),
      item({ sessionId: "older", title: "Older work", stage: "review", updatedAt: "2026-12-12T09:00:00Z" }),
      item({ sessionId: "newer", title: "Newer work", externalRef: "VEL-2", stage: "mergeQueue", updatedAt: "2026-12-12T11:00:00Z" }),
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

  it("opens a session from anywhere in its row, once", () => {
    const onOpen = vi.fn();
    render(<OrchestratorWork work={[item({ title: "Fix the build" })]} projectName={(k) => k} onOpenSession={onOpen} />);
    fireEvent.click(screen.getByText("Fix the build"));
    fireEvent.click(screen.getByText("key-app"));
    expect(onOpen.mock.calls).toEqual([["s1"], ["s1"]]);
  });

  it("says when there is no work", () => {
    render(<OrchestratorWork work={[]} projectName={(k) => k} onOpenSession={vi.fn()} />);
    expect(screen.getByText(/No sessions yet/)).toBeTruthy();
  });
});
