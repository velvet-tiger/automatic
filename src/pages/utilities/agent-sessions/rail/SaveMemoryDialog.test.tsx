/**
 * Saving selected reply text as a memory: the suggested key, the edits the
 * user makes, and the `store_memory` payload with the session as source.
 */
import { invokeMock, resetInvokeMock } from "../../../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { clearGitActivityCache } from "../../../workspace/projects/editor/useProjectGitActivity";
import { SaveMemoryDialog } from "./SaveMemoryDialog";
import { selectedReplyText, ASSISTANT_REPLY_ATTR } from "./SelectionMenu";
import { mockRail, PROJECT_KEY, renderInRail } from "./railFixtures";

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
  clearGitActivityCache();
});

describe("SaveMemoryDialog", () => {
  it("stores the edited key and value with the session as source", async () => {
    await mockRail({ store_memory: "ok" });
    const onClose = vi.fn();
    renderInRail(<SaveMemoryDialog text="  Drift must use entry names.  " onClose={onClose} />);
    const key = screen.getByRole("textbox", { name: "Key" });
    expect(key).toHaveValue("learnings/drift-must-use-entry-names");
    expect(screen.getByRole("textbox", { name: "Memory" })).toHaveValue("Drift must use entry names.");

    fireEvent.change(key, { target: { value: "gotchas/drift" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Save memory" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Save memory" }));
    await waitFor(() =>
      expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "store_memory")).toEqual([
        [
          "store_memory",
          { project: PROJECT_KEY, key: "gotchas/drift", value: "Drift must use entry names.", source: "agent-session:session-1" },
        ],
      ]),
    );
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("keeps the dialog open and says why when the save fails", async () => {
    await mockRail({ store_memory: () => Promise.reject("Invalid project name") });
    const onClose = vi.fn();
    renderInRail(<SaveMemoryDialog text="A learning" onClose={onClose} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Save memory" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Save memory" }));
    expect(await screen.findByText(/Could not save the memory: Invalid project name/)).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe("SaveMemoryDialog replacing", () => {
  it("warns before it replaces a memory with the same key", async () => {
    await mockRail({
      store_memory: "ok",
      get_project_memories: { "gotchas/drift": { value: "Old learning", timestamp: "2026-12-01T00:00:00Z", source: null } },
    });
    renderInRail(<SaveMemoryDialog text="New learning" onClose={vi.fn()} />);
    fireEvent.change(screen.getByRole("textbox", { name: "Key" }), { target: { value: "gotchas/drift" } });
    expect(await screen.findByRole("alert")).toHaveTextContent("A memory with this key exists. Saving replaces it: Old learning");
    expect(screen.queryByRole("button", { name: "Save memory" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Replace memory" }));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "store_memory")).toBe(true));
  });
});

describe("SaveMemoryDialog without the memories", () => {
  it("says the key is not checked, lets the user save, and can read them again", async () => {
    await mockRail({ store_memory: "ok", get_project_memories: () => Promise.reject("store locked") });
    renderInRail(<SaveMemoryDialog text="A learning" onClose={vi.fn()} />);
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not read the project's memories, so the key is not checked: store locked");
    const memoryReads = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "get_project_memories").length;
    const before = memoryReads();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(memoryReads()).toBe(before + 1));
    fireEvent.click(screen.getByRole("button", { name: "Save memory" }));
    await waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "store_memory")).toBe(true));
  });
});

describe("selectedReplyText", () => {
  it("returns text selected inside one assistant reply only", () => {
    render(
      <div>
        <p data-testid="user">A user message</p>
        <div {...{ [ASSISTANT_REPLY_ATTR]: "" }}>
          <p data-testid="reply">An agent reply</p>
        </div>
      </div>,
    );
    const select = (el: HTMLElement) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      const selection = window.getSelection()!;
      selection.removeAllRanges();
      selection.addRange(range);
      return selection;
    };
    expect(selectedReplyText(select(screen.getByTestId("reply")))).toBe("An agent reply");
    expect(selectedReplyText(select(screen.getByTestId("user")))).toBeNull();
  });
});
