import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { fireEvent, render, screen } from "@testing-library/react";
import { downloadFileName, MarkdownPreview } from "./MarkdownPreview";

const reply = "Here is the prompt.\n\n```markdown\n# Continue\n\nWork here.\n```";

describe("MarkdownPreview code block actions", () => {
  beforeEach(() => {
    resetInvokeMock();
  });

  it("shows no buttons unless asked", () => {
    render(<MarkdownPreview content={reply} />);

    expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Download" })).toBeNull();
  });

  it("copies the block's text", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(<MarkdownPreview content={reply} codeBlockActions />);

    fireEvent.click(screen.getByRole("button", { name: "Copy" }));

    expect(writeText).toHaveBeenCalledWith("# Continue\n\nWork here.");
    expect(await screen.findByRole("button", { name: "Copied" })).toBeTruthy();
  });

  it("saves the block's text with a name from its language", async () => {
    mockInvoke({ save_text_file: "/tmp/snippet.md" });
    render(<MarkdownPreview content={reply} codeBlockActions />);

    fireEvent.click(screen.getByRole("button", { name: "Download" }));

    expect(await screen.findByRole("button", { name: "Saved" })).toBeTruthy();
    expect(invokeMock).toHaveBeenCalledWith("save_text_file", {
      content: "# Continue\n\nWork here.",
      defaultName: "snippet.md",
    });
  });

  it("shows nothing when the user cancels the Save dialog", async () => {
    mockInvoke({ save_text_file: null });
    render(<MarkdownPreview content={reply} codeBlockActions />);

    fireEvent.click(screen.getByRole("button", { name: "Download" }));

    await vi.waitFor(() => expect(invokeMock).toHaveBeenCalled());
    expect(screen.getByRole("button", { name: "Download" })).toBeTruthy();
  });

  it("shows the error when saving fails", async () => {
    mockInvoke({
      save_text_file: () => {
        throw "could not save /x/snippet.md: denied";
      },
    });
    render(<MarkdownPreview content={reply} codeBlockActions />);

    fireEvent.click(screen.getByRole("button", { name: "Download" }));

    expect(await screen.findByText("could not save /x/snippet.md: denied")).toBeTruthy();
  });
});

describe("downloadFileName", () => {
  it("maps known languages and falls back to .txt", () => {
    expect(downloadFileName("MARKDOWN")).toBe("snippet.md");
    expect(downloadFileName("ts")).toBe("snippet.ts");
    expect(downloadFileName("")).toBe("snippet.txt");
    expect(downloadFileName("cobol")).toBe("snippet.txt");
  });
});
