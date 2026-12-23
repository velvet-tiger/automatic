import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import reactTsIconUrl from "material-icon-theme/icons/react_ts.svg?url";
import { GitHubMarkdown, downloadFileName, MarkdownPreview, MULTILINE_RUN_REFUSAL } from "./MarkdownPreview";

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

  it("opens a pull request link with the pull request handler, not the browser", () => {
    const onOpenPullRequest = vi.fn();
    render(<MarkdownPreview content="Review: https://github.com/acme/app/pull/1008" onOpenPullRequest={onOpenPullRequest} />);

    fireEvent.click(screen.getByRole("link", { name: "https://github.com/acme/app/pull/1008" }));

    expect(onOpenPullRequest).toHaveBeenCalledWith({ repo: "acme/app", number: 1008 });
    expect(openUrl).not.toHaveBeenCalled();
  });

  it("opens a pull request link in the browser without a pull request handler", () => {
    render(<MarkdownPreview content="[PR](https://github.com/acme/app/pull/1008)" />);

    fireEvent.click(screen.getByRole("link", { name: "PR" }));

    expect(openUrl).toHaveBeenCalledWith("https://github.com/acme/app/pull/1008");
  });

  it("opens other links in the browser when it has a pull request handler", () => {
    const onOpenPullRequest = vi.fn();
    render(<MarkdownPreview content="[issue](https://github.com/acme/app/issues/3)" onOpenPullRequest={onOpenPullRequest} />);

    fireEvent.click(screen.getByRole("link", { name: "issue" }));

    expect(openUrl).toHaveBeenCalledWith("https://github.com/acme/app/issues/3");
    expect(onOpenPullRequest).not.toHaveBeenCalled();
  });

  it("links the items of a list", () => {
    render(<MarkdownPreview content={"Sources:\n- [One](https://one.example)\n- [Two](https://two.example)"} />);

    expect(screen.getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual([
      "https://one.example",
      "https://two.example",
    ]);
  });
});

describe("MarkdownPreview nesting", () => {
  // An agent reply with a fenced block and a bullet list indented under a
  // numbered step. The old line parser showed the fences and dashes as text.
  const step = [
    "1. Start the local database and take a backup.",
    "   ```bash",
    "   make db-up",
    "   read -rs PCLI_PROGRAMME_DATABASE_URL; export PCLI_PROGRAMME_DATABASE_URL",
    "   ```",
    "   - **Value for `read`:** the database URL",
    "   - **Expected output:** `{\"action\":\"backup\"}`",
    "2. Restore it.",
  ].join("\n");

  it("renders a code block and a sub-list inside a list item", () => {
    const { container } = render(<MarkdownPreview content={step} />);

    const items = container.querySelectorAll("ol > li");
    expect(items).toHaveLength(2);
    expect(items[0]!.querySelector("pre")?.textContent).toContain(
      "make db-up\nread -rs PCLI_PROGRAMME_DATABASE_URL; export PCLI_PROGRAMME_DATABASE_URL",
    );
    expect(Array.from(items[0]!.querySelectorAll("ul > li")).map((li) => li.textContent)).toEqual([
      "Value for read: the database URL",
      'Expected output: {"action":"backup"}',
    ]);
    expect(container.textContent).not.toContain("```");
  });

  it("formats code inside bold text", () => {
    const { container } = render(<MarkdownPreview content={step} />);

    expect(container.querySelector("strong code")?.textContent).toBe("read");
  });

  it("copies an indented block without its indent", () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(<MarkdownPreview content={step} codeBlockActions />);

    fireEvent.click(screen.getByRole("button", { name: "Copy" }));

    expect(writeText).toHaveBeenCalledWith(
      "make db-up\nread -rs PCLI_PROGRAMME_DATABASE_URL; export PCLI_PROGRAMME_DATABASE_URL",
    );
  });

  it("keeps the start number of an ordered list", () => {
    const { container } = render(<MarkdownPreview content={"3. Third\n4. Fourth"} />);

    expect(container.querySelector("ol")?.getAttribute("start")).toBe("3");
  });
});

describe("MarkdownPreview inline text", () => {
  it("keeps underscores inside a word", () => {
    const { container } = render(<MarkdownPreview content="Set PCLI_PROGRAMME_DATABASE_URL first." />);

    expect(container.querySelector("em")).toBeNull();
    expect(container.textContent).toBe("Set PCLI_PROGRAMME_DATABASE_URL first.");
  });

  it("shows HTML-like placeholders as text", () => {
    const { container } = render(<MarkdownPreview content={"Save it to <folder>/transfer.json.\n\n<b onclick=\"x()\">hi</b>"} />);

    expect(container.querySelector("b")).toBeNull();
    expect(container.textContent).toContain("Save it to <folder>/transfer.json.");
    expect(container.textContent).toContain('<b onclick="x()">hi</b>');
  });

  it("shows an image as a link and never loads it", () => {
    const { container } = render(<MarkdownPreview content="![diagram](https://example.com/d.png)" />);

    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByRole("link", { name: "diagram" }).getAttribute("href")).toBe("https://example.com/d.png");
  });

  it("renders a table", () => {
    const { container } = render(<MarkdownPreview content={"| A | B |\n|---|---|\n| 1 | 2 |"} />);

    expect(Array.from(container.querySelectorAll("th")).map((th) => th.textContent)).toEqual(["A", "B"]);
    expect(Array.from(container.querySelectorAll("td")).map((td) => td.textContent)).toEqual(["1", "2"]);
  });
});

describe("MarkdownPreview Run button", () => {
  it("offers Run on shell blocks only, and only when given a handler", () => {
    const content = "```bash\nnpm test\n```\n\n```ts\nconst x = 1;\n```";
    const { unmount } = render(<MarkdownPreview content={content} codeBlockActions />);
    expect(screen.queryByRole("button", { name: "Run" })).toBeNull();
    unmount();

    const onRunCommand = vi.fn().mockResolvedValue(null);
    render(<MarkdownPreview content={content} codeBlockActions onRunCommand={onRunCommand} />);
    const run = screen.getAllByRole("button", { name: "Run" });
    expect(run).toHaveLength(1);
    expect(run[0]).toHaveAttribute("title", expect.stringContaining("only after you press Run there"));

    fireEvent.click(run[0]);
    expect(onRunCommand).toHaveBeenCalledWith("npm test");
  });

  it("offers Run on an unfenced one-line command, but not on unfenced output", () => {
    const onRunCommand = vi.fn().mockResolvedValue(null);
    const content = "```\ncd /tmp/worktree && npm run tauri dev\n```\n\n```\nadded 3 packages\nok\n```\n\n```text\nnpm test\n```";
    render(<MarkdownPreview content={content} codeBlockActions onRunCommand={onRunCommand} />);

    const run = screen.getAllByRole("button", { name: "Run" });
    expect(run).toHaveLength(1);
    fireEvent.click(run[0]);
    expect(onRunCommand).toHaveBeenCalledWith("cd /tmp/worktree && npm run tauri dev");
  });

  it("runs a console block's command without its prompt and output", () => {
    const onRunCommand = vi.fn().mockResolvedValue(null);
    const content = "```console\n$ npm test\n> app@1.0.0 test\nok\n```";
    render(<MarkdownPreview content={content} codeBlockActions onRunCommand={onRunCommand} />);

    fireEvent.click(screen.getByRole("button", { name: "Run" }));
    // "> app@1.0.0 test" follows a complete command, so it is output, not a continuation.
    expect(onRunCommand).toHaveBeenCalledWith("npm test");
  });

  it("never sends a multi-line block, and says why", () => {
    const onRunCommand = vi.fn().mockResolvedValue(null);
    render(<MarkdownPreview content={"```bash\nnpm install\nnpm test\n```"} codeBlockActions onRunCommand={onRunCommand} />);

    const run = screen.getByRole("button", { name: "Run" });
    expect(run).toHaveAttribute("title", MULTILINE_RUN_REFUSAL);
    fireEvent.click(run);
    expect(onRunCommand).not.toHaveBeenCalled();
    expect(screen.getByText(MULTILINE_RUN_REFUSAL)).toBeTruthy();
  });

  it("shows the terminal's refusal", async () => {
    const onRunCommand = vi.fn().mockResolvedValue("Another program is running in this terminal.");
    render(<MarkdownPreview content={"```sh\nls\n```"} codeBlockActions onRunCommand={onRunCommand} />);
    fireEvent.click(screen.getByRole("button", { name: "Run" }));
    expect(await screen.findByText("Another program is running in this terminal.")).toBeTruthy();
  });

  it("clears an earlier refusal when a later Run succeeds", async () => {
    const onRunCommand = vi.fn().mockResolvedValueOnce("Not now.").mockResolvedValueOnce(null);
    render(<MarkdownPreview content={"```sh\nls\n```"} codeBlockActions onRunCommand={onRunCommand} />);
    fireEvent.click(screen.getByRole("button", { name: "Run" }));
    expect(await screen.findByText("Not now.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Run" }));
    await waitFor(() => expect(screen.queryByText("Not now.")).toBeNull());
  });
});

describe("MarkdownPreview file chips", () => {
  it("shows a link to a file as a chip with its name and line", async () => {
    const { container } = render(<MarkdownPreview content="See [the editor](src/pages/Editor.tsx#L22) for it." />);

    const chip = screen.getByTitle("src/pages/Editor.tsx:22");
    expect(chip.textContent).toBe("Editor.tsx · L22");
    expect(chip.className).toContain("text-brand");
    expect(screen.queryByRole("link")).toBeNull();
    expect(container.textContent).not.toContain("the editor");
    await waitFor(() => expect(chip.querySelector("img")?.getAttribute("src")).toBe(reactTsIconUrl));
    expect(chip.querySelector("img")?.getAttribute("alt")).toBe("");
  });

  it("keeps a link target with a colon line suffix", () => {
    render(<MarkdownPreview content="[the readme](README.md:10)" />);

    expect(screen.getByTitle("README.md:10").textContent).toBe("README.md · L10");
  });

  it("keeps a link target with a Windows drive", () => {
    render(<MarkdownPreview content={"[main](C:\\work\\main.rs:9)"} />);

    expect(screen.getByTitle("C:\\work\\main.rs:9").textContent).toBe("main.rs · L9");
  });

  it("keeps a web link as a link", () => {
    render(<MarkdownPreview content="[docs](https://example.com/guide.md)" />);

    expect(screen.getByRole("link", { name: "docs" }).getAttribute("href")).toBe("https://example.com/guide.md");
    expect(screen.queryByTitle("https://example.com/guide.md")).toBeNull();
  });

  it("shows a code span that holds a path as a chip", () => {
    const { container } = render(<MarkdownPreview content="Edit `src-tauri/src/lib.rs:40-52` next." />);

    expect(screen.getByTitle("src-tauri/src/lib.rs:40-52").textContent).toBe("lib.rs · L40-52");
    expect(container.querySelector("code")).toBeNull();
  });

  it.each(["npm test", "1.2.0", "obj.method", "console.log", "process.env", "res.json", "this.props", "a.b", "Next.js", "Node.js", "D3.js"])("leaves the code span `%s` as code", (text) => {
    render(<MarkdownPreview content={`Run \`${text}\` first.`} />);

    expect(screen.getByText(text).tagName).toBe("CODE");
  });

  it("leaves a path in a fenced block as code", () => {
    const { container } = render(<MarkdownPreview content={"```\nsrc/App.tsx:42\n```"} />);

    expect(container.querySelector("pre")?.textContent).toContain("src/App.tsx:42");
    expect(screen.queryByTitle("src/App.tsx:42")).toBeNull();
  });
});

describe("GitHubMarkdown", () => {
  const CURSOR_FOOTER =
    '<!-- CURSOR_AGENT_PR_BODY_END -->\n\n<div><a href="https://cursor.com/agents/bc-1?a=b&c=d"><picture>' +
    '<source media="(prefers-color-scheme: dark)" srcset="https://cursor.com/dark.png">' +
    '<img alt="Open in Web" width="114" src="https://cursor.com/light.png"></picture></a>&nbsp;</div>';

  it("hides comments and shows an image button as one text link", () => {
    const { container } = render(<GitHubMarkdown content={`<!-- BEGIN -->\nUpgrade zlib.\n${CURSOR_FOOTER}`} />);
    expect(container.textContent?.replace(/\s+/g, " ").trim()).toBe("Upgrade zlib. Open in Web");
    const links = container.querySelectorAll("a");
    expect(links).toHaveLength(1);
    expect(links[0].getAttribute("href")).toBe("https://cursor.com/agents/bc-1?a=b&c=d");
    expect(container.querySelector("img, picture, source")).toBeNull();
    fireEvent.click(links[0]);
    expect(openUrl).toHaveBeenCalledWith("https://cursor.com/agents/bc-1?a=b&c=d");
  });

  it("removes scripts, handlers, styles, embeds and unsafe links", () => {
    const { container } = render(
      <GitHubMarkdown
        content={
          '<script>alert(1)</script><style>p{display:none}</style><iframe src="https://evil.example"></iframe>' +
          '<form action="https://evil.example"><button>Go</button></form><svg onload="x()"></svg>' +
          '<p onclick="x()" style="position:fixed" class="fixed inset-0">text</p>' +
          '<a href="javascript:x()">bad</a><a href="file:///etc/passwd">file</a>'
        }
      />,
    );
    expect(container.querySelector("script, style, iframe, form, button, svg, a, [onclick], [style], .fixed")).toBeNull();
    expect(container.textContent).not.toContain("alert(1)");
    expect(container.textContent).toContain("text");
  });

  it("keeps file paths whole", () => {
    render(<GitHubMarkdown content="Both `Dockerfile` and `extractor/Dockerfile` changed." />);
    expect(screen.getByText("extractor/Dockerfile").tagName).toBe("CODE");
    expect(screen.getByText("Dockerfile").tagName).toBe("CODE");
  });

  it("keeps single line breaks", () => {
    const { container } = render(<GitHubMarkdown content={"one\ntwo"} />);
    expect(container.querySelectorAll("br")).toHaveLength(1);
  });

  it("renders a collapsible section with markdown inside", () => {
    const { container } = render(
      <GitHubMarkdown content={"<details>\n<summary>Release notes</summary>\n\n- **one**\n\n</details>"} />,
    );
    expect(container.querySelector("details > summary")?.textContent).toBe("Release notes");
    expect(container.querySelector("details li strong")?.textContent).toBe("one");
  });

  it("keeps fenced code, HTML pre text, tables and task lists", () => {
    const { container } = render(
      <GitHubMarkdown content={"```html\n<!-- kept --><b>x</b>\n```\n\n<pre>a<br>b</pre>\n\n| A |\n|---|\n| 1 |\n\n- [x] done"} />,
    );
    const blocks = Array.from(container.querySelectorAll("pre"), (pre) => pre.textContent);
    expect(blocks[0]).toContain("<!-- kept --><b>x</b>");
    expect(blocks[1]).toBe("ab");
    expect(container.querySelectorAll("pre br")).toHaveLength(1);
    expect(container.querySelector("td")?.textContent).toBe("1");
    expect(container.querySelector<HTMLInputElement>("input[type=checkbox]")?.checked).toBe(true);
  });

  it("does not repeat unclosed formatting tags in every later block", () => {
    const names = ["b", "I", "code", "font", "strong"];
    const open = Array.from({ length: 200 }, (_, i) => `<${names[i % names.length]} id=${i}>`).join("");
    const { container } = render(<GitHubMarkdown content={`<p>${open}</p>${"<p>x".repeat(300)}`} />);
    expect(container.querySelectorAll("*").length).toBeLessThan(1_000);
  });

  it("does not repeat an unclosed link in every later block, or nest links", () => {
    const { container } = render(
      <GitHubMarkdown content={`<p><a href="https://a.example">one <a href="https://b.example">two</a>${"<p>x".repeat(50)}`} />,
    );
    expect(container.querySelectorAll("a")).toHaveLength(1);
    expect(container.textContent).toContain("one two");
  });

  it("renders formatting tags in HTML and in markdown", () => {
    const { container } = render(<GitHubMarkdown content={"<B>one</B> <em>two</em> **three** <code>a</code> `b`"} />);
    expect(container.querySelector("b")?.textContent).toBe("one");
    expect(container.querySelector("em")?.textContent).toBe("two");
    expect(container.querySelector("strong")?.textContent).toBe("three");
    expect(container.querySelectorAll("code")).toHaveLength(2);
  });

  it("keeps everything in an HTML pre, with images as links", () => {
    const { container } = render(
      <GitHubMarkdown
        content={'<pre>Run <code>npm ci</code> then <code>npm test</code> <img alt="shot" src="https://example.com/s.png"></pre>'}
      />,
    );
    expect(container.querySelector("pre")?.textContent).toBe("Run npm ci then npm test shot");
    expect(container.querySelector("pre a")?.getAttribute("href")).toBe("https://example.com/s.png");
    expect(container.querySelector("img")).toBeNull();
  });

  it("turns font ligatures off, so >= is not drawn as one symbol", () => {
    render(<GitHubMarkdown content="Needs `zlib>=1.4`." />);
    expect(screen.getByText("zlib>=1.4").closest('[class*="font-variant-ligatures:none"]')).not.toBeNull();
  });

  it.each([
    ["300 open divs", "<div>".repeat(300)],
    ["13,000 open divs", "<div>".repeat(13_000)],
    ["1,500 quote markers", "> ".repeat(1_500)],
    ["32,000 quote markers", ">".repeat(32_000)],
    ["quote markers after a footnote label", `[^1]: ${">".repeat(32_000)}`],
    ["footnote labels between quote markers", `${">".repeat(150)}[^a\\]b]: `.repeat(200)],
    ["4,000 emphasis markers", `${"*".repeat(4_000)}a${"*".repeat(4_000)}`],
    ["6,000 emphasis pairs in one paragraph", `${"*a ".repeat(3_000)}${"a* ".repeat(3_000)}`],
    ["6,000 strikethrough pairs in one paragraph", `${"~~a ".repeat(3_000)}${"a~ ".repeat(3_000)}`],
    ["many runs of 199 emphasis markers", `${`${"*".repeat(199)}a `.repeat(20)}${`a${"*".repeat(199)} `.repeat(20)}`],
    ["lists stepped across lines", Array.from({ length: 10 }, (_, i) => `${" ".repeat(398 * i)}${"- ".repeat(199)}x\n`).join("")],
    ["1,500 list markers", "- ".repeat(1_500)],
    ["a table padded to 160,000 cells", `${"|a".repeat(400)}\n${"|-".repeat(400)}\n${"|x\n".repeat(400)}\n`],
    ["a table padded to 40 million cells", `${"|".repeat(5_001)}\n${"-|".repeat(5_000)}\n${"x\n".repeat(8_000)}\n`],
  ])("shows the source for %s", (_name, markup) => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    const { container } = render(<GitHubMarkdown content={`${markup}deep`} />);
    expect(container.textContent).toBe(`${markup}deep`);
    logged.mockRestore();
  });

  it("renders ordinary nesting", () => {
    const { container } = render(<GitHubMarkdown content={`${"> ".repeat(20)}deep`} />);
    expect(container.querySelectorAll("blockquote")).toHaveLength(20);
  });
});

describe("an image inside a link", () => {
  it("shows its label in the one outer link", () => {
    const { container } = render(<MarkdownPreview content="[![build](https://ci.example/b.svg)](https://ci.example)" />);
    expect(container.querySelectorAll("a")).toHaveLength(1);
    expect(container.querySelector("a")?.getAttribute("href")).toBe("https://ci.example");
    expect(container.textContent).toBe("build");
  });

  it("keeps one link when a handler opens the pull request", () => {
    const onOpenPullRequest = vi.fn();
    const { container } = render(
      <MarkdownPreview
        content="[![status](https://ci.example/b.svg)](https://github.com/acme/app/pull/7)"
        onOpenPullRequest={onOpenPullRequest}
      />,
    );
    expect(container.querySelectorAll("a")).toHaveLength(1);
    fireEvent.click(container.querySelector("a")!);
    expect(onOpenPullRequest).toHaveBeenCalledWith({ repo: "acme/app", number: 7 });
  });
});
