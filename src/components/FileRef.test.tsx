import { describe, it, expect, beforeEach, vi } from "vitest";
import { invokeMock, mockInvoke, resetInvokeMock } from "../test/tauriMock";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MarkdownPreview } from "./MarkdownPreview";
import SessionFileRefActions from "../pages/utilities/agent-sessions/SessionFileRefActions";

const EDITORS = [
  { id: "finder", label: "Finder", installed: true },
  { id: "vscode", label: "VS Code", installed: true },
  { id: "zed", label: "Zed", installed: false },
];

const reply = "See `src/App.tsx:42` for the fix.";

function renderInSession(content = reply) {
  return render(
    <SessionFileRefActions sessionId="s1">
      <MarkdownPreview content={content} />
    </SessionFileRefActions>,
  );
}

function invokedWith(command: string) {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === command).map(([, args]) => args);
}

describe("FileRef actions", () => {
  beforeEach(() => {
    resetInvokeMock();
    mockInvoke({
      check_installed_editors: EDITORS,
      get_editor_icon: (args: Record<string, unknown> | undefined) =>
        args?.editorId === "vscode" ? "data:image/png;base64,AAAA" : Promise.reject("no icon"),
      agent_session_reveal_file: "/work/src/App.tsx",
      agent_session_open_file: "/work/src/App.tsx",
      agent_session_resolve_file: "/work/src/App.tsx",
    });
  });

  it("stays inert outside a session", () => {
    render(<MarkdownPreview content={reply} />);

    expect(screen.queryByRole("button", { name: /App\.tsx/ })).toBeNull();
    fireEvent.click(screen.getByText("App.tsx · L42"));
    expect(invokedWith("agent_session_reveal_file")).toEqual([]);
  });

  it("reveals the file as written on click", async () => {
    renderInSession();

    fireEvent.click(screen.getByRole("button", { name: /App\.tsx · L42/ }));

    await waitFor(() =>
      expect(invokedWith("agent_session_reveal_file")).toEqual([{ sessionId: "s1", path: "src/App.tsx" }]),
    );
  });

  it("lists the installed editors and Copy path on right-click", async () => {
    renderInSession();
    fireEvent.contextMenu(screen.getByRole("button", { name: /App\.tsx/ }));

    const menu = await screen.findByRole("menu", { name: "File actions" });
    const items = () => Array.from(menu.querySelectorAll('[role="menuitem"]')).map((el) => el.textContent);
    await waitFor(() => expect(items()).toEqual(["Finder", "VS Code", "Copy path"]));
    expect(menu.querySelector('[role="separator"]')).not.toBeNull();
    await waitFor(() =>
      expect(screen.getByRole("menuitem", { name: /VS Code/ }).querySelector("img")?.getAttribute("src"))
        .toBe("data:image/png;base64,AAAA"),
    );
  });

  it("opens the menu from the keyboard and gives focus back on Escape", async () => {
    renderInSession();
    const chip = screen.getByRole("button", { name: /App\.tsx/ });
    chip.focus();

    fireEvent.keyDown(chip, { key: "F10", shiftKey: true });
    expect(await screen.findByRole("menu", { name: "File actions" })).toBeTruthy();
    fireEvent.keyDown(document, { key: "Escape" });

    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(chip);

    fireEvent.keyDown(chip, { key: "ContextMenu" });
    expect(await screen.findByRole("menu", { name: "File actions" })).toBeTruthy();
  });

  it("stays open while the chat scrolls itself, and closes on the wheel", async () => {
    renderInSession();
    fireEvent.contextMenu(screen.getByRole("button", { name: /App\.tsx/ }));
    await screen.findByRole("menu", { name: "File actions" });

    fireEvent.scroll(document);
    expect(screen.getByRole("menu", { name: "File actions" })).toBeTruthy();

    fireEvent.wheel(document.body);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("opens the file in the chosen editor at its line", async () => {
    renderInSession();
    fireEvent.contextMenu(screen.getByRole("button", { name: /App\.tsx/ }));

    fireEvent.click(await screen.findByRole("menuitem", { name: /VS Code/ }));

    await waitFor(() =>
      expect(invokedWith("agent_session_open_file")).toEqual([
        { sessionId: "s1", path: "src/App.tsx", line: 42, editorId: "vscode" },
      ]),
    );
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("starts the copy inside the click when ClipboardItem exists", async () => {
    const write = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { write, writeText: vi.fn() }, configurable: true });
    class FakeClipboardItem {
      constructor(readonly items: Record<string, Promise<Blob>>) {}
    }
    vi.stubGlobal("ClipboardItem", FakeClipboardItem);
    try {
      renderInSession();
      fireEvent.contextMenu(screen.getByRole("button", { name: /App\.tsx/ }));

      fireEvent.click(screen.getByRole("menuitem", { name: /Copy path/ }));

      // Called synchronously, before the path is resolved.
      expect(write).toHaveBeenCalledTimes(1);
      const item = write.mock.calls[0][0][0] as FakeClipboardItem;
      expect(await (await item.items["text/plain"]).text()).toBe("/work/src/App.tsx");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("copies the resolved absolute path", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    renderInSession();
    fireEvent.contextMenu(screen.getByRole("button", { name: /App\.tsx/ }));

    fireEvent.click(screen.getByRole("menuitem", { name: /Copy path/ }));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith("/work/src/App.tsx"));
  });

  it("shows why an action failed", async () => {
    mockInvoke({
      check_installed_editors: EDITORS,
      agent_session_reveal_file: () => Promise.reject("../x.ts is outside the session's folder, so Automatic will not open it."),
    });
    renderInSession("See `../x.ts`.");

    fireEvent.click(screen.getByRole("button", { name: /x\.ts/ }));

    expect((await screen.findByRole("alert")).textContent).toContain("outside the session's folder");
  });
});
