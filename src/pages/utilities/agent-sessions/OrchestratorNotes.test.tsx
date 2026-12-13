/**
 * The Notes tab: a list of the orchestrator's notes and a reader for the
 * selected one. The reader edits and deletes a note, and lists its earlier texts.
 */
import { beforeEach, describe, it, expect } from "vitest";
import { render, screen, fireEvent, within, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import OrchestratorNotes from "./OrchestratorNotes";
import type { Ledger } from "../../../lib/orchestrators";

const ID = "3f0c1e3a-2b4d-4c8e-9a7b-1d2e3f405162";

const notes: Ledger["notes"] = {
  "worker-limit": { text: "The limit is **6** now.", at: "2026-12-13T04:34:00Z", by: "orchestrator", reason: "The limit changed." },
  "merge-pipeline": {
    text: "Merging waits on a check command.",
    at: "2026-12-13T04:36:00Z",
    by: "user",
    reason: "The user edited it.",
    history: [
      { text: "Merging waits on checks.", at: "2026-12-13T04:34:00Z", by: "orchestrator", reason: "Created it." },
      { text: "Merge waits.", at: "2026-12-13T04:20:00Z", by: "orchestrator", reason: "First." },
    ],
  },
};

/** The reader for the merge pipeline note, which opens first. */
function mergeReader(): HTMLElement {
  return screen.getByRole("article", { name: "Merge pipeline" });
}

function editor(): HTMLElement {
  return screen.getByRole("textbox", { name: "Note text" });
}

describe("OrchestratorNotes", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({});
  });

  it("lists notes newest first, with who wrote each, and opens the newest", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    const list = screen.getByRole("list", { name: "Notes" });
    const titles = within(list).getAllByRole("button").map((b) => b.querySelector("span span")?.textContent);
    expect(titles).toEqual(["Merge pipeline", "Worker limit"]);
    expect(within(list).getByText("Written by you")).toBeTruthy();
    expect(within(list).getByText("Written by the orchestrator")).toBeTruthy();
    const reader = mergeReader();
    expect(within(reader).getByText("Merging waits on a check command.")).toBeTruthy();
    expect(within(reader).getByText(/Written by you/)).toBeTruthy();
    expect(within(reader).getByText(/Changed 2 times/)).toBeTruthy();
  });

  it("clamps the list preview without a block class that would undo the clamp", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    const list = screen.getByRole("list", { name: "Notes" });
    const preview = within(list).getByText("Merging waits on a check command.");
    expect(preview.className.split(" ")).toContain("line-clamp-2");
    expect(preview.className.split(" ")).not.toContain("block");
  });

  it("lists the earlier texts newest first, with who wrote each and why", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    const changes = within(screen.getByRole("region", { name: "Changes" })).getAllByRole("listitem");
    expect(changes.map((c) => c.textContent)).toEqual([
      expect.stringContaining("The orchestrator · Created it."),
      expect.stringContaining("The orchestrator · First."),
    ]);
    expect(changes[0].textContent).toContain("Merging waits on checks.");
  });

  it("renders the note as markdown and keeps the pick when the ledger refreshes", () => {
    const { rerender } = render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    const reader = screen.getByRole("article", { name: "Worker limit" });
    expect(within(reader).getByText("6").tagName).toBe("STRONG");
    expect(within(reader).getByText(/Written by the orchestrator/)).toBeTruthy();

    rerender(
      <OrchestratorNotes
        id={ID}
        notes={{ ...notes, "merge-pipeline": { ...notes["merge-pipeline"], text: "Newer text", at: "2026-12-13T05:00:00Z" } }}
      />,
    );
    expect(screen.getByRole("article", { name: "Worker limit" })).toBeTruthy();

    const { "worker-limit": _gone, ...rest } = notes;
    rerender(<OrchestratorNotes id={ID} notes={rest} />);
    expect(screen.getByRole("article", { name: "Merge pipeline" })).toBeTruthy();
  });

  it("filters the list by title and text", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.change(screen.getByRole("searchbox", { name: "Filter notes" }), { target: { value: "limit" } });
    const list = screen.getByRole("list", { name: "Notes" });
    expect(within(list).getAllByRole("button").map((b) => b.textContent)).toEqual([expect.stringContaining("Worker limit")]);
    fireEvent.change(screen.getByRole("searchbox", { name: "Filter notes" }), { target: { value: "nothing like it" } });
    expect(screen.getByText("No notes match.")).toBeTruthy();
  });

  it("leaves out the change count and the Changes list for a note that never changed", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    expect(screen.queryByText(/Changed/)).toBeNull();
    expect(screen.queryByRole("region", { name: "Changes" })).toBeNull();
  });

  it("says when there are no notes", () => {
    render(<OrchestratorNotes id={ID} notes={{}} />);
    expect(screen.getByText(/No notes yet/)).toBeTruthy();
  });

  it("saves an edited note when the editor loses focus", async () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(within(mergeReader()).getByRole("button", { name: "Edit" }));
    fireEvent.change(editor(), { target: { value: "Merging waits on checks and review." } });
    fireEvent.blur(editor());
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("orchestrator_set_note", {
        id: ID,
        key: "merge-pipeline",
        text: "Merging waits on checks and review.",
      }),
    );
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
  });

  it("saves nothing when the text did not change", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(within(mergeReader()).getByRole("button", { name: "Edit" }));
    fireEvent.blur(editor());
    expect(invokeMock).not.toHaveBeenCalled();
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
  });

  it("cancels an edit on Escape without saving", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(within(mergeReader()).getByRole("button", { name: "Edit" }));
    fireEvent.change(editor(), { target: { value: "Something else" } });
    fireEvent.keyDown(editor(), { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();
    expect(within(mergeReader()).getByText("Merging waits on a check command.")).toBeTruthy();
  });

  it("keeps the note and says so when the edited text is blank", () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(within(mergeReader()).getByRole("button", { name: "Edit" }));
    fireEvent.change(editor(), { target: { value: "   " } });
    fireEvent.blur(editor());
    expect(invokeMock).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent("A note needs some text");
    expect(within(mergeReader()).getByText("Merging waits on a check command.")).toBeTruthy();
  });

  it("shows an error line when the save fails", async () => {
    invokeMock.mockRejectedValueOnce("The orchestrator no longer exists");
    render(<OrchestratorNotes id={ID} notes={notes} />);
    fireEvent.click(within(mergeReader()).getByRole("button", { name: "Edit" }));
    fireEvent.change(editor(), { target: { value: "Changed text" } });
    fireEvent.blur(editor());
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not save the note: The orchestrator no longer exists");
  });

  it("asks once more before deleting a note, then removes it", async () => {
    render(<OrchestratorNotes id={ID} notes={notes} />);
    const reader = mergeReader();
    fireEvent.click(within(reader).getByRole("button", { name: "Delete" }));
    expect(invokeMock).not.toHaveBeenCalled();
    fireEvent.click(within(reader).getByRole("button", { name: "Cancel" }));
    expect(within(reader).getByRole("button", { name: "Delete" })).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalled();
    fireEvent.click(within(reader).getByRole("button", { name: "Delete" }));
    fireEvent.click(within(reader).getByRole("button", { name: "Delete note" }));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("orchestrator_remove_note", { id: ID, key: "merge-pipeline" }));
  });
});
