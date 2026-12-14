/**
 * The terminal panel's toggle, its tabs, and commands sent from a session.
 * The xterm view is replaced, since it needs a real canvas.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { TerminalProvider, useTerminal } from "./TerminalContext";
import TerminalPanel, { TerminalToggleButton, useTerminalShortcut } from "./TerminalPanel";

/** What each stand-in view's sink received, as [terminal id, data]. */
const sinkWrites = vi.hoisted(() => [] as [string, string][]);

// The stand-in attaches a real sink, as TerminalView does, and shows the exit it is given.
vi.mock("./TerminalView", async () => {
  const { useEffect } = await import("react");
  const { useTerminal } = await import("./TerminalContext");
  const { describeExit } = await import("../../lib/terminal");
  type Exit = import("../../lib/terminal").TerminalExit;
  function View({ terminalId, exit }: { terminalId: string; exit: Exit | null }) {
    const { attachSink } = useTerminal();
    useEffect(() => attachSink(terminalId, { write: (data) => sinkWrites.push([terminalId, data]) }), [attachSink, terminalId]);
    return <div data-testid={`view-${terminalId}`} data-exit={exit ? describeExit(exit) : ""} />;
  }
  return { default: View };
});

type Handler = (event: { payload: unknown }) => void;

function Shortcut() {
  const { toggle } = useTerminal();
  useTerminalShortcut(toggle);
  return null;
}

/** What the last sendToSession resolved to: a refusal, null for written, or "pending". */
let lastRefusal: string | null = "pending";

function SendButton({ text = "npm test", submit = true }: { text?: string; submit?: boolean }) {
  const { sendToSession } = useTerminal();
  return (
    <button
      onClick={() => {
        lastRefusal = "pending";
        void sendToSession({ sessionId: "s1", folder: "/work/tree", title: "Fix tests", text, submit }).then((r) => (lastRefusal = r));
      }}
    >
      {submit ? "send" : "type"}
    </button>
  );
}

function renderPanel() {
  return render(
    <TerminalProvider defaultFolder={async () => "/projects/foo"}>
      <Shortcut />
      <TerminalToggleButton />
      <SendButton />
      <SendButton text="ls -la" submit={false} />
      <TerminalPanel />
    </TerminalProvider>,
  );
}

// A hidden region has no accessible name, so it is found by its label.
function panel(): HTMLElement {
  const section = document.querySelector<HTMLElement>('section[aria-label="Terminal"]');
  if (!section) throw new Error("the terminal panel is not rendered");
  return section;
}
const calls = (command: string) => invokeMock.mock.calls.filter(([cmd]) => cmd === command);
const chatWrites = () => calls("terminal_write_from_chat");

/** The handler the provider registered for a backend event. */
function handlerFor(event: string): Handler {
  const call = [...vi.mocked(listen).mock.calls].reverse().find((args) => args[0] === event);
  if (!call) throw new Error(`no listener for ${event}`);
  return call[1] as unknown as Handler;
}

describe("TerminalPanel", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    localStorage.clear();
    sinkWrites.length = 0;
    lastRefusal = "pending";
    let next = 0;
    mockInvoke({ terminal_list: [], terminal_open: () => `term-${++next}` });
  });

  it("shows on the button with one tab in the project folder, and hides without ending the shell", async () => {
    renderPanel();
    expect(panel()).toHaveAttribute("aria-hidden", "true");

    fireEvent.click(screen.getByRole("button", { name: "Show terminal (Ctrl+`)" }));
    expect(panel()).toHaveAttribute("aria-hidden", "false");
    expect(await screen.findByTestId("view-term-1")).toBeTruthy();
    expect(calls("terminal_open")).toEqual([["terminal_open", { cwd: "/projects/foo", cols: 100, rows: 24 }]]);
    expect(screen.getByRole("tab", { name: "foo" })).toHaveAttribute("aria-selected", "true");

    fireEvent.click(screen.getByRole("button", { name: "Hide terminal (Ctrl+`)" }));
    expect(panel()).toHaveAttribute("aria-hidden", "true");

    fireEvent.click(screen.getByRole("button", { name: "Show terminal (Ctrl+`)" }));
    expect(panel()).toHaveAttribute("aria-hidden", "false");
    expect(calls("terminal_open")).toHaveLength(1);
    expect(calls("terminal_close")).toHaveLength(0);
  });

  it("toggles on Ctrl+`", async () => {
    renderPanel();
    fireEvent.keyDown(window, { key: "`", code: "Backquote", ctrlKey: true });
    expect(panel()).toHaveAttribute("aria-hidden", "false");
    await screen.findByTestId("view-term-1");

    fireEvent.keyDown(window, { key: "`", code: "Backquote", ctrlKey: true });
    expect(panel()).toHaveAttribute("aria-hidden", "true");
  });

  it("ends the shell when its tab closes, and hides with the last tab", async () => {
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "Show terminal (Ctrl+`)" }));
    await screen.findByTestId("view-term-1");

    fireEvent.click(screen.getByRole("button", { name: "Close foo" }));
    expect(calls("terminal_close")).toEqual([["terminal_close", { id: "term-1" }]]);
    expect(panel()).toHaveAttribute("aria-hidden", "true");
  });

  it("runs a session's command in its own tab once the shell is ready", async () => {
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "send" }));
    expect(panel()).toHaveAttribute("aria-hidden", "false");
    await screen.findByTestId("view-term-1");
    expect(calls("terminal_open")).toEqual([["terminal_open", { cwd: "/work/tree", cols: 100, rows: 24 }]]);
    expect(screen.getByRole("tab", { name: "Fix tests" })).toHaveAttribute("aria-selected", "true");
    expect(chatWrites()).toHaveLength(0);
    expect(lastRefusal).toBe("pending");

    // The shell's first output (its prompt) means it can take input.
    act(() => handlerFor("terminal-output")({ payload: { id: "term-1", data: "$ " } }));
    await waitFor(() =>
      expect(chatWrites()).toEqual([["terminal_write_from_chat", { id: "term-1", text: "npm test", submit: true }]]),
    );
    await waitFor(() => expect(lastRefusal).toBeNull());

    // A second command reuses the tab.
    fireEvent.click(screen.getByRole("button", { name: "send" }));
    await waitFor(() => expect(chatWrites()).toHaveLength(2));
    expect(calls("terminal_open")).toHaveLength(1);
  });

  it("types a Run command without Enter, after the shell's output reaches the view", async () => {
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "type" }));
    await screen.findByTestId("view-term-1");

    act(() => handlerFor("terminal-output")({ payload: { id: "term-1", data: "$ " } }));
    await waitFor(() =>
      expect(chatWrites()).toEqual([["terminal_write_from_chat", { id: "term-1", text: "ls -la", submit: false }]]),
    );
    expect(sinkWrites).toEqual([["term-1", "$ "]]);
    await waitFor(() => expect(lastRefusal).toBeNull());
  });

  it("refuses multi-line text without opening a terminal", async () => {
    render(
      <TerminalProvider defaultFolder={async () => null}>
        <SendButton text={"npm install\nnpm test"} submit={false} />
        <TerminalPanel />
      </TerminalProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "type" }));
    await waitFor(() => expect(lastRefusal).toBe("Only a single-line command can be sent to the terminal."));
    expect(calls("terminal_open")).toHaveLength(0);
    expect(panel()).toHaveAttribute("aria-hidden", "true");
  });

  it("passes on the backend's refusal, such as another program in the foreground", async () => {
    const busy = "Another program is running in this terminal. Finish or quit it, then try again.";
    let next = 0;
    mockInvoke({
      terminal_list: [],
      terminal_open: () => `term-${++next}`,
      terminal_write_from_chat: () => Promise.reject(busy),
    });
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "type" }));
    await screen.findByTestId("view-term-1");
    act(() => handlerFor("terminal-output")({ payload: { id: "term-1", data: "$ " } }));
    await waitFor(() => expect(lastRefusal).toBe(busy));
  });

  it("marks a tab whose shell ended, and opens a new shell in the same folder for the next command", async () => {
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "send" }));
    const view = await screen.findByTestId("view-term-1");

    act(() => handlerFor("terminal-exit")({ payload: { id: "term-1", exitCode: 2, signal: null } }));
    await waitFor(() => expect(view).toHaveAttribute("data-exit", "Shell exited with status 2."));

    fireEvent.click(screen.getByRole("button", { name: "send" }));
    await screen.findByTestId("view-term-2");
    expect(calls("terminal_close")).toEqual([["terminal_close", { id: "term-1" }]]);
    expect(calls("terminal_open")).toEqual([
      ["terminal_open", { cwd: "/work/tree", cols: 100, rows: 24 }],
      ["terminal_open", { cwd: "/work/tree", cols: 100, rows: 24 }],
    ]);
  });

  it("keeps an exit that arrives before the tab knows its terminal", async () => {
    let resolveOpen: (id: string) => void = () => {};
    mockInvoke({ terminal_list: [], terminal_open: () => new Promise<string>((resolve) => (resolveOpen = resolve)) });
    renderPanel();
    fireEvent.click(screen.getByRole("button", { name: "send" }));
    await waitFor(() => expect(calls("terminal_open")).toHaveLength(1));

    act(() => handlerFor("terminal-exit")({ payload: { id: "term-9", exitCode: 127, signal: null } }));
    await act(async () => resolveOpen("term-9"));

    expect(await screen.findByTestId("view-term-9")).toHaveAttribute("data-exit", "Shell exited with status 127.");
    // The command was not sent to the dead shell, and the caller learns why.
    expect(chatWrites()).toHaveLength(0);
    await waitFor(() => expect(lastRefusal).toBe("The terminal's shell ended before the command was sent."));
  });
});
