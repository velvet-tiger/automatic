/**
 * The Notes tab: a list of the orchestrator's notes and a reader for the
 * selected one. The reader edits and deletes a note, and lists its earlier texts.
 */
import { beforeEach, describe, it, expect, vi } from "vitest";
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

function renderNotes(list: Ledger["notes"] = notes) {
  return render(<OrchestratorNotes id={ID} notes={list} />);
}

/** The reader for the merge pipeline note, which opens first. */
function mergeReader(): HTMLElement {
  return screen.getByRole("article", { name: "Merge pipeline" });
}

function editor(): HTMLTextAreaElement {
  return screen.getByRole("textbox", { name: "Note text" }) as HTMLTextAreaElement;
}

function startEditingMerge() {
  fireEvent.click(within(mergeReader()).getByRole("button", { name: "Edit" }));
}

describe("OrchestratorNotes", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({});
  });

  it("lists notes newest first, with who wrote each, and opens the newest", () => {
    renderNotes();
    const list = screen.getByRole("list", { name: "Notes" });
    const titles = within(list).getAllByRole("button").map((b) => b.querySelector("span span")?.textContent);
    expect(titles).toEqual(["Merge pipeline", "Worker limit"]);
    expect(within(list).getByText("Written by you")).toBeTruthy();
    expect(within(list).getByText("Written by the orchestrator")).toBeTruthy();
    const reader = mergeReader();
    expect(within(reader).getByText("Merging waits on a check command.")).toBeTruthy();
    expect(within(reader).getByText(/Written by you/)).toBeTruthy();
    expect(within(reader).getByText(/2 earlier versions kept/)).toBeTruthy();
  });

  it("clamps the list preview without a block class that would undo the clamp", () => {
    renderNotes();
    const list = screen.getByRole("list", { name: "Notes" });
    const preview = within(list).getByText("Merging waits on a check command.");
    expect(preview.className.split(" ")).toContain("line-clamp-2");
    expect(preview.className.split(" ")).not.toContain("block");
  });

  it("makes each row button a block, so a clamped preview's hidden lines cannot set the row height", () => {
    renderNotes();
    const list = screen.getByRole("list", { name: "Notes" });
    // An inline-block button sits on its last line box, which is a hidden
    // line of the clamp, and WebKit grows the row to reach it.
    for (const button of within(list).getAllByRole("button")) {
      expect(button.className.split(" ")).toContain("block");
    }
  });

  it("lists the earlier texts newest first, with who wrote each and why", () => {
    renderNotes();
    const changes = within(screen.getByRole("region", { name: "Changes" })).getAllByRole("listitem");
    expect(changes.map((c) => c.textContent)).toEqual([
      expect.stringContaining("The orchestrator · Created it."),
      expect.stringContaining("The orchestrator · First."),
    ]);
    expect(changes[0].textContent).toContain("Merging waits on checks.");
  });

  it("shows why the current text was set", () => {
    renderNotes();
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    expect(within(screen.getByRole("article", { name: "Worker limit" })).getByText("Why: The limit changed.")).toBeTruthy();
  });

  it("renders the note as markdown and keeps the pick when the ledger refreshes", () => {
    const { rerender } = renderNotes();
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
    renderNotes();
    fireEvent.change(screen.getByRole("searchbox", { name: "Filter notes" }), { target: { value: "limit" } });
    const list = screen.getByRole("list", { name: "Notes" });
    expect(within(list).getAllByRole("button").map((b) => b.textContent)).toEqual([expect.stringContaining("Worker limit")]);
    fireEvent.change(screen.getByRole("searchbox", { name: "Filter notes" }), { target: { value: "nothing like it" } });
    expect(screen.getByText("No notes match.")).toBeTruthy();
  });

  it("leaves out the version count and the Changes list for a note that never changed", () => {
    renderNotes();
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    expect(screen.queryByText(/earlier version/)).toBeNull();
    expect(screen.queryByRole("region", { name: "Changes" })).toBeNull();
  });

  it("says when there are no notes", () => {
    renderNotes({});
    expect(screen.getByText(/No notes yet/)).toBeTruthy();
  });

  it("saves an edited note when the editor loses focus", async () => {
    renderNotes();
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "Merging waits on checks and review." } });
    fireEvent.blur(editor());
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("orchestrator_set_note", {
        id: ID,
        key: "merge-pipeline",
        text: "Merging waits on checks and review.",
      }),
    );
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull());
  });

  it("saves nothing when the text did not change", () => {
    renderNotes();
    startEditingMerge();
    fireEvent.blur(editor());
    expect(invokeMock).not.toHaveBeenCalled();
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
  });

  it("cancels an edit on Escape without saving", () => {
    renderNotes();
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "Something else" } });
    fireEvent.keyDown(editor(), { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();
    expect(within(mergeReader()).getByText("Merging waits on a check command.")).toBeTruthy();
  });

  it("keeps the editor open with the draft when the edited text is blank", () => {
    renderNotes();
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "   " } });
    fireEvent.blur(editor());
    expect(invokeMock).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent("A note needs some text");
    expect(editor().value).toBe("   ");
  });

  it("keeps the editor open with the draft when a save fails", async () => {
    invokeMock.mockRejectedValueOnce("The orchestrator no longer exists");
    renderNotes();
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "Changed text" } });
    fireEvent.blur(editor());
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not save the note: The orchestrator no longer exists");
    expect(editor().value).toBe("Changed text");
  });

  it("asks once more before deleting a note, then removes it", async () => {
    renderNotes();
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

  it("shows an error and keeps the note when a delete fails", async () => {
    invokeMock.mockRejectedValueOnce("The orchestrator no longer exists");
    renderNotes();
    const reader = mergeReader();
    fireEvent.click(within(reader).getByRole("button", { name: "Delete" }));
    fireEvent.click(within(reader).getByRole("button", { name: "Delete note" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not delete the note: The orchestrator no longer exists");
    expect(within(mergeReader()).getByText("Merging waits on a check command.")).toBeTruthy();
  });

  it("keeps the selected note and an untouched edit when a run changes the note during the edit", () => {
    const { rerender } = renderNotes();
    startEditingMerge();
    const refreshed: Ledger["notes"] = {
      ...notes,
      "merge-pipeline": { ...notes["merge-pipeline"], text: "Run's newer text", at: "2026-12-13T05:00:00Z", by: "orchestrator" },
      "worker-limit": { ...notes["worker-limit"], at: "2026-12-13T05:10:00Z" },
    };
    rerender(<OrchestratorNotes id={ID} notes={refreshed} />);
    expect(screen.getByRole("article", { name: "Merge pipeline" })).toBeTruthy();
    expect(editor()).toBeTruthy();
    fireEvent.blur(editor());
    expect(invokeMock).not.toHaveBeenCalled();
    expect(within(mergeReader()).getByText("Run's newer text")).toBeTruthy();
  });

  it("keeps a typed draft when a run changed the note, and saves it on the next blur", async () => {
    const { rerender } = renderNotes();
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "My draft" } });
    const refreshed: Ledger["notes"] = {
      ...notes,
      "merge-pipeline": { ...notes["merge-pipeline"], text: "Run's newer text", at: "2026-12-13T05:00:00Z", by: "orchestrator" },
    };
    rerender(<OrchestratorNotes id={ID} notes={refreshed} />);
    fireEvent.blur(editor());
    expect(invokeMock).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent("The note changed while you were editing");
    expect(editor().value).toBe("My draft");
    expect(within(screen.getByRole("region", { name: "Newer text" })).getByText("Run's newer text")).toBeTruthy();
    fireEvent.blur(editor());
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("orchestrator_set_note", { id: ID, key: "merge-pipeline", text: "My draft" }),
    );
  });

  it("closes an edit when the selection moves, and does not reopen it when the note is picked again", () => {
    renderNotes();
    startEditingMerge();
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Merge pipeline/ }));
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("keeps the draft with a notice when a run removes the note being edited, and saves it as the note again", async () => {
    const { rerender } = renderNotes();
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "My draft" } });
    const { "merge-pipeline": _removed, ...rest } = notes;
    rerender(<OrchestratorNotes id={ID} notes={rest} />);
    expect(screen.getByRole("alert")).toHaveTextContent("This note was removed while you were editing.");
    expect(editor().value).toBe("My draft");
    fireEvent.blur(editor());
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("orchestrator_set_note", { id: ID, key: "merge-pipeline", text: "My draft" }),
    );
  });

  it("keeps the draft when a run removes the last note", () => {
    const { rerender } = renderNotes({ "merge-pipeline": notes["merge-pipeline"] });
    startEditingMerge();
    fireEvent.change(editor(), { target: { value: "Last draft" } });
    rerender(<OrchestratorNotes id={ID} notes={{}} />);
    expect(screen.getByRole("alert")).toHaveTextContent("This note was removed while you were editing.");
    expect(editor().value).toBe("Last draft");
  });

  it("closes a draft for a removed note once the user picks another note", () => {
    const { rerender } = renderNotes();
    startEditingMerge();
    const { "merge-pipeline": _removed, ...rest } = notes;
    rerender(<OrchestratorNotes id={ID} notes={rest} />);
    expect(screen.getByRole("alert")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /Worker limit/ }));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Note text" })).toBeNull();
    expect(screen.getByRole("article", { name: "Worker limit" })).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("saves nothing while the window does not have focus", () => {
    const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    try {
      renderNotes();
      startEditingMerge();
      fireEvent.change(editor(), { target: { value: "Half written" } });
      fireEvent.blur(editor());
      expect(invokeMock).not.toHaveBeenCalled();
      expect(editor().value).toBe("Half written");
    } finally {
      focus.mockRestore();
    }
  });
});
