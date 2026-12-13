/**
 * The Notes tab: a list of the orchestrator's notes and a reader for the
 * selected one, with the decisions that changed it.
 */
import { describe, it, expect } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/react";
import "../../../test/tauriMock";
import OrchestratorNotes from "./OrchestratorNotes";
import type { Decision, Ledger } from "../../../lib/orchestrators";

const notes: Ledger["notes"] = {
  "worker-limit": { text: "The limit is **6** now.", at: "2026-12-13T04:34:00Z" },
  "merge-pipeline": { text: "Merging waits on a check command.", at: "2026-12-13T04:36:00Z" },
};

const decisions: Decision[] = [
  { at: "2026-12-13T04:34:00Z", tool: "orch_note", target: "merge-pipeline", reason: "Created it.", outcome: "noted" },
  { at: "2026-12-13T04:34:00Z", tool: "orch_note", target: "worker-limit", reason: "The limit changed.", outcome: "noted" },
  { at: "2026-12-13T04:36:00Z", tool: "orch_note", target: "merge-pipeline", reason: "The hand-off failed.", outcome: "noted" },
];

describe("OrchestratorNotes", () => {
  it("lists notes newest first and opens the newest in the reader", () => {
    render(<OrchestratorNotes notes={notes} decisions={decisions} />);
    const list = screen.getByRole("list", { name: "Notes" });
    const titles = within(list).getAllByRole("button").map((b) => b.querySelector("span span")?.textContent);
    expect(titles).toEqual(["Merge pipeline", "Worker limit"]);
    const reader = screen.getByRole("article", { name: "Merge pipeline" });
    expect(within(reader).getByText("Merging waits on a check command.")).toBeTruthy();
    expect(within(reader).getByText(/Changed 2 times/)).toBeTruthy();
    expect(within(reader).getByText(/keeps this for its later runs/)).toBeTruthy();
    const changes = within(screen.getByRole("region", { name: "Changes" })).getAllByRole("listitem");
    expect(changes.map((c) => c.textContent)).toEqual([
      expect.stringContaining("The hand-off failed."),
      expect.stringContaining("Created it."),
    ]);
  });

  it("renders the note as markdown and keeps the pick when the ledger refreshes", () => {
    const { rerender } = render(<OrchestratorNotes notes={notes} decisions={decisions} />);
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    const reader = screen.getByRole("article", { name: "Worker limit" });
    expect(within(reader).getByText("6").tagName).toBe("STRONG");
    expect(within(reader).getByText(/Changed 1 time ·/)).toBeTruthy();

    rerender(
      <OrchestratorNotes
        notes={{ ...notes, "merge-pipeline": { text: "Newer text", at: "2026-12-13T05:00:00Z" } }}
        decisions={decisions}
      />,
    );
    expect(screen.getByRole("article", { name: "Worker limit" })).toBeTruthy();

    const { "worker-limit": _gone, ...rest } = notes;
    rerender(<OrchestratorNotes notes={rest} decisions={decisions} />);
    expect(screen.getByRole("article", { name: "Merge pipeline" })).toBeTruthy();
  });

  it("filters the list by title and text", () => {
    render(<OrchestratorNotes notes={notes} decisions={decisions} />);
    fireEvent.change(screen.getByRole("searchbox", { name: "Filter notes" }), { target: { value: "limit" } });
    const list = screen.getByRole("list", { name: "Notes" });
    expect(within(list).getAllByRole("button").map((b) => b.textContent)).toEqual([expect.stringContaining("Worker limit")]);
    fireEvent.change(screen.getByRole("searchbox", { name: "Filter notes" }), { target: { value: "nothing like it" } });
    expect(screen.getByText("No notes match.")).toBeTruthy();
  });

  it("leaves out the change count when the kept decisions hold none", () => {
    render(<OrchestratorNotes notes={notes} decisions={[]} />);
    expect(screen.queryByText(/Changed/)).toBeNull();
    expect(screen.queryByRole("region", { name: "Changes" })).toBeNull();
  });

  it("says when there are no notes", () => {
    render(<OrchestratorNotes notes={{}} decisions={[]} />);
    expect(screen.getByText(/No notes yet/)).toBeTruthy();
  });
});
