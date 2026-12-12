import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { fireEvent, render, screen } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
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

describe("MarkdownPreview syntax highlighting", () => {
  it("colours a fenced block once the highlighter loads", async () => {
    const { container } = render(<MarkdownPreview content={'```ts\nconst a = "<b>hi</b>";\n```'} />);

    await vi.waitFor(() => expect(container.querySelector("pre span[style]")).not.toBeNull());
    const keyword = Array.from(container.querySelectorAll<HTMLSpanElement>("pre span")).find((s) => s.textContent === "const");
    expect(keyword?.style.color).toBe("var(--shiki-token-keyword)");
  });

  it("shows HTML in code as text, never as markup", async () => {
    const { container } = render(<MarkdownPreview content={'```html\n<b onclick="x()">hi</b>\n```'} codeBlockActions />);

    await vi.waitFor(() => expect(container.querySelector("pre span[style]")).not.toBeNull());
    expect(container.querySelector("pre b")).toBeNull();
    expect(container.querySelector("pre")?.textContent).toBe('<b onclick="x()">hi</b>');
  });

  it("leaves an unknown language as plain text", () => {
    const { container } = render(<MarkdownPreview content={"```cobol\nDISPLAY 'HI'.\n```"} />);

    expect(container.querySelector("pre")?.textContent).toContain("DISPLAY 'HI'.");
    expect(container.querySelector("pre span[style]")).toBeNull();
  });
});

describe("MarkdownPreview links", () => {
  beforeEach(() => {
    vi.mocked(openUrl).mockClear();
  });

  it("renders a markdown link with its label and address", () => {
    render(<MarkdownPreview content="See [the docs](https://example.com/docs) for more." />);

    expect(screen.getByRole("link", { name: "the docs" }).getAttribute("href")).toBe("https://example.com/docs");
    expect(screen.queryByText(/\]\(/)).toBeNull();
  });

  it("opens the address with the system opener on click", () => {
    render(<MarkdownPreview content="[docs](https://example.com/docs)" />);

    fireEvent.click(screen.getByRole("link", { name: "docs" }));

    expect(openUrl).toHaveBeenCalledWith("https://example.com/docs");
  });

  it("keeps underscores in an address whole and still italicises later text", () => {
    const { container } = render(<MarkdownPreview content="[guide](https://example.com/a_b_c) and _more_" />);

    expect(screen.getByRole("link", { name: "guide" }).getAttribute("href")).toBe("https://example.com/a_b_c");
    expect(container.querySelector("em")?.textContent).toBe("more");
  });

  it("shows a link with an unsafe scheme as plain text", () => {
    const { container } = render(<MarkdownPreview content="[run it](javascript:alert)" />);

    expect(screen.queryByRole("link")).toBeNull();
    expect(container.textContent).toContain("run it");
    expect(container.textContent).not.toContain("javascript");
  });

  it("leaves a link inside inline code as code", () => {
    render(<MarkdownPreview content="Write `[label](https://example.com)` in the file." />);

    expect(screen.queryByRole("link")).toBeNull();
    expect(screen.getByText("[label](https://example.com)").tagName).toBe("CODE");
  });

  it("links the items of a list", () => {
    render(<MarkdownPreview content={"Sources:\n- [One](https://one.example)\n- [Two](https://two.example)"} />);

    expect(screen.getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual([
      "https://one.example",
      "https://two.example",
    ]);
  });
});
