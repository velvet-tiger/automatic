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

vi.mock("./TerminalView", () => ({
  default: ({ terminalId }: { terminalId: string }) => <div data-testid={`view-${terminalId}`} />,
}));

type Handler = (event: { payload: unknown }) => void;

function Shortcut() {
  const { toggle } = useTerminal();
  useTerminalShortcut(toggle);
  return null;
}

function SendButton() {
  const { sendToSession } = useTerminal();
  return (
    <button onClick={() => sendToSession({ sessionId: "s1", folder: "/work/tree", title: "Fix tests", text: "npm test", submit: true })}>
      send
    </button>
  );
}

function renderPanel() {
  return render(
    <TerminalProvider defaultFolder={async () => "/projects/foo"}>
      <Shortcut />
      <TerminalToggleButton />
      <SendButton />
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
    expect(calls("terminal_write")).toHaveLength(0);

    // The shell's first output (its prompt) means it can take input.
    act(() => handlerFor("terminal-output")({ payload: { id: "term-1", data: "$ " } }));
    await waitFor(() => expect(calls("terminal_write")).toEqual([["terminal_write", { id: "term-1", data: "npm test\r" }]]));

    // A second command reuses the tab.
    fireEvent.click(screen.getByRole("button", { name: "send" }));
    await waitFor(() => expect(calls("terminal_write")).toHaveLength(2));
    expect(calls("terminal_open")).toHaveLength(1);
  });
});
