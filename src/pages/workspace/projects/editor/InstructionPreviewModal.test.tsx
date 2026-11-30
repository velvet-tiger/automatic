import { beforeEach, describe, expect, it, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../../../test/tauriMock";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { InstructionPreviewModal, withoutCommentLines } from "./InstructionPreviewModal";
import type { InstructionPreview } from "../types";

const twoFiles: InstructionPreview = {
  files: [
    {
      filename: "CLAUDE.md",
      agents: ["Claude Code"],
      content: "# Claude heading\n\nUse tabs.\n",
      reason: null,
    },
    {
      filename: "AGENTS.md",
      agents: ["Codex CLI", "OpenCode"],
      content: "# Agents heading\n\n<!-- automatic:rules:start -->\nWrite short sentences.\n<!-- automatic:rules:end -->\n",
      reason: null,
    },
  ],
  silent: false,
  notes: [],
};

function renderModal(preview: InstructionPreview | (() => Promise<never>), unsaved = false) {
  mockInvoke({ preview_instruction_files: () => (typeof preview === "function" ? preview() : JSON.stringify(preview)) });
  const onClose = vi.fn();
  render(<InstructionPreviewModal projectKey="alpha-key" hasUnsavedEdits={unsaved} onClose={onClose} />);
  return onClose;
}

describe("InstructionPreviewModal", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("asks for the preview of the open project and renders the first file", async () => {
    renderModal(twoFiles);

    expect(await screen.findByRole("heading", { name: "Claude heading" })).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("preview_instruction_files", { name: "alpha-key" });
    expect(screen.queryByText("Agents heading")).toBeNull();
  });

  it("switches files with the selector and shows the rules sync adds", async () => {
    renderModal(twoFiles);
    const select = await screen.findByRole("combobox");

    await userEvent.selectOptions(select, "AGENTS.md");

    expect(screen.getByRole("heading", { name: "Agents heading" })).toBeInTheDocument();
    expect(screen.getByText("Write short sentences.")).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "AGENTS.md (Codex CLI, OpenCode)" })).toBeInTheDocument();
  });

  it("shows no selector when there is one file", async () => {
    renderModal({ ...twoFiles, files: [twoFiles.files[0]!] });

    expect(await screen.findByText("CLAUDE.md (Claude Code)")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).toBeNull();
  });

  it("shows the exact text when plain text is on", async () => {
    renderModal({ ...twoFiles, files: [twoFiles.files[1]!] });
    await screen.findByRole("heading", { name: "Agents heading" });

    await userEvent.click(screen.getByRole("checkbox", { name: "Show plain text" }));

    expect(screen.getByText(/<!-- automatic:rules:start -->/)).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Agents heading" })).toBeNull();
  });

  it("explains a file sync leaves alone, and the notes", async () => {
    renderModal({
      files: [{ filename: "AGENTS.md", agents: ["Codex CLI"], content: null, reason: "The files differ." }],
      silent: true,
      notes: ["The next sync first moves the text in .cursorrules into AGENTS.md."],
    });

    expect(await screen.findByText("The files differ.")).toBeInTheDocument();
    expect(screen.getByText(/Silent mode is on/)).toBeInTheDocument();
    expect(screen.getByText(/moves the text in .cursorrules/)).toBeInTheDocument();
  });

  it("warns that unsaved edits are not shown", async () => {
    renderModal(twoFiles, true);

    expect(await screen.findByText("Save your edits to see them here.")).toBeInTheDocument();
  });

  it("shows the error when the preview fails", async () => {
    renderModal(() => Promise.reject("Directory '/gone' does not exist"));

    expect(await screen.findByRole("alert")).toHaveTextContent("Directory '/gone' does not exist");
  });

  it("closes with the close button and with Escape", async () => {
    const onClose = renderModal(twoFiles);
    await screen.findByRole("heading", { name: "Claude heading" });

    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    await userEvent.keyboard("{Escape}");

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(2));
  });
});

describe("withoutCommentLines", () => {
  it("drops lines that hold only a comment and keeps the rest", () => {
    expect(withoutCommentLines("a\n<!-- automatic:rules:start -->\nb <!-- x --> c\n  <!-- end -->  \n")).toBe(
      "a\nb <!-- x --> c\n",
    );
  });
});
