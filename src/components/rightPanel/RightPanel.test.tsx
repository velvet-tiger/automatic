/**
 * The right panel's toggle, shortcut, picker and surfaces. The session
 * state and the Changes section are stand-ins, so the tests need no
 * running session.
 */
import { describe, it, expect, beforeEach, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { TerminalProvider, useTerminal } from "../terminal/TerminalContext";
import { RIGHT_PANEL_SHORTCUT_LABEL } from "../../lib/rightPanel";
import { RightPanelProvider, useRightPanel } from "./RightPanelContext";
import RightPanel, { RightPanelToggleButton, useRightPanelShortcut } from "./RightPanel";

/** What the stand-in session provider reports. */
const sessionsState = vi.hoisted(() => ({
  feed: null as null | { sessionId: string; view: { exited: boolean; turnActive: boolean } },
  sessions: [] as { id: string; running: boolean }[],
}));

vi.mock("../../pages/utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => sessionsState,
}));
vi.mock("../../pages/utilities/agent-sessions/changes/ChangesSection", () => ({
  default: ({ sessionId, turnActive }: { sessionId: string; turnActive: boolean }) => (
    <div data-testid="changes" data-session={sessionId} data-turn={String(turnActive)} />
  ),
}));

function Shortcut() {
  const { toggle } = useRightPanel();
  useRightPanelShortcut(toggle);
  return null;
}

function TerminalState() {
  const { isOpen } = useTerminal();
  return <div data-testid="terminal" data-open={String(isOpen)} />;
}

function renderPanel() {
  return render(
    <TerminalProvider defaultFolder={async () => null}>
      <RightPanelProvider>
        <Shortcut />
        <RightPanelToggleButton />
        <TerminalState />
        <RightPanel />
      </RightPanelProvider>
    </TerminalProvider>,
  );
}

// A hidden region has no accessible name, so it is found by its label.
function panel(): HTMLElement {
  const aside = document.querySelector<HTMLElement>('aside[aria-label="Right panel"]');
  if (!aside) throw new Error("the right panel is not rendered");
  return aside;
}

const showLabel = `Show right panel (${RIGHT_PANEL_SHORTCUT_LABEL})`;
const hideLabel = `Hide right panel (${RIGHT_PANEL_SHORTCUT_LABEL})`;
const onMac = RIGHT_PANEL_SHORTCUT_LABEL.startsWith("⌥");
const pressShortcut = () =>
  fireEvent.keyDown(window, { key: "∫", code: "KeyB", altKey: true, metaKey: onMac, ctrlKey: !onMac });

function openPanel() {
  fireEvent.click(screen.getByRole("button", { name: showLabel }));
}

describe("RightPanel", () => {
  beforeEach(() => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    localStorage.clear();
    sessionsState.feed = null;
    sessionsState.sessions = [];
    let next = 0;
    mockInvoke({ terminal_list: [], terminal_open: () => `term-${++next}` });
  });

  it("shows and hides on the toggle button, and keeps the open state", () => {
    renderPanel();
    expect(panel()).toHaveAttribute("aria-hidden", "true");

    openPanel();
    expect(panel()).toHaveAttribute("aria-hidden", "false");
    expect(screen.getByRole("button", { name: hideLabel })).toHaveAttribute("aria-pressed", "true");
    expect(localStorage.getItem("automatic.rightPanelOpen")).toBe("true");

    fireEvent.click(screen.getByRole("button", { name: hideLabel }));
    expect(panel()).toHaveAttribute("aria-hidden", "true");
    expect(localStorage.getItem("automatic.rightPanelOpen")).toBe("false");
  });

  it("starts open when it was open at the last launch", () => {
    localStorage.setItem("automatic.rightPanelOpen", "true");
    renderPanel();
    expect(panel()).toHaveAttribute("aria-hidden", "false");
  });

  it("toggles on its shortcut", () => {
    renderPanel();
    pressShortcut();
    expect(panel()).toHaveAttribute("aria-hidden", "false");
    pressShortcut();
    expect(panel()).toHaveAttribute("aria-hidden", "true");
  });

  it("takes the closed panel out of the tab order", () => {
    renderPanel();
    expect(panel()).toHaveAttribute("inert");
    openPanel();
    expect(panel()).not.toHaveAttribute("inert");
  });

  it("opens on the picker with focus on its first row", () => {
    renderPanel();
    openPanel();
    expect(screen.getByRole("heading", { name: "Open a surface" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Terminal/ })).toHaveFocus();
    expect(screen.getByRole("button", { name: /Changes/ })).toBeInTheDocument();
  });

  it("opens a surface from its letter key, and + goes back to the picker", () => {
    renderPanel();
    openPanel();
    fireEvent.keyDown(screen.getByRole("button", { name: /Terminal/ }), { key: "d" });
    expect(screen.getByText("Open an agent session to see its changes.")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Open a surface" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Open a surface" }));
    expect(screen.getByRole("heading", { name: "Open a surface" })).toBeInTheDocument();
  });

  it("ignores a letter key held with a modifier", () => {
    renderPanel();
    openPanel();
    fireEvent.keyDown(screen.getByRole("button", { name: /Terminal/ }), { key: "d", metaKey: true });
    expect(screen.getByRole("heading", { name: "Open a surface" })).toBeInTheDocument();
  });

  it("shows the bottom terminal from the Terminal row, and stays on the picker", async () => {
    renderPanel();
    openPanel();
    expect(screen.getByTestId("terminal")).toHaveAttribute("data-open", "false");

    fireEvent.keyDown(screen.getByRole("button", { name: /Terminal/ }), { key: "t" });
    expect(screen.getByTestId("terminal")).toHaveAttribute("data-open", "true");
    expect(screen.getByRole("heading", { name: "Open a surface" })).toBeInTheDocument();
    // With no tabs yet, showing the terminal opens a shell.
    await vi.waitFor(() => expect(invokeMock.mock.calls.some(([cmd]) => cmd === "terminal_open")).toBe(true));
  });

  it("shows the open session's changes, with its turn state", () => {
    sessionsState.feed = { sessionId: "s-1", view: { exited: false, turnActive: true } };
    sessionsState.sessions = [{ id: "s-1", running: true }];
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Changes/ }));
    const changes = screen.getByTestId("changes");
    expect(changes).toHaveAttribute("data-session", "s-1");
    expect(changes).toHaveAttribute("data-turn", "true");
  });

  it("reports no running turn for a session that is not running", () => {
    sessionsState.feed = { sessionId: "s-1", view: { exited: false, turnActive: true } };
    sessionsState.sessions = [{ id: "s-1", running: false }];
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Changes/ }));
    expect(screen.getByTestId("changes")).toHaveAttribute("data-turn", "false");
  });

  it("resizes from its left edge and saves the width after a key press", () => {
    renderPanel();
    openPanel();
    const handle = screen.getByRole("separator", { name: "Resize the right panel" });
    const start = Number(handle.getAttribute("aria-valuenow"));

    fireEvent.keyDown(handle, { key: "ArrowLeft" });
    const wider = Number(handle.getAttribute("aria-valuenow"));
    expect(wider).toBeGreaterThan(start);
    expect(localStorage.getItem("automatic.rightPanelWidth")).toBe(String(wider));
  });

  it("saves a dragged width only when the drag ends", () => {
    renderPanel();
    openPanel();
    const handle = screen.getByRole("separator", { name: "Resize the right panel" });
    const start = Number(handle.getAttribute("aria-valuenow"));

    fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientX: 600 });
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 560 });
    expect(Number(handle.getAttribute("aria-valuenow"))).toBe(start + 40);
    expect(localStorage.getItem("automatic.rightPanelWidth")).toBeNull();

    fireEvent.pointerUp(handle, { pointerId: 1, clientX: 560 });
    expect(localStorage.getItem("automatic.rightPanelWidth")).toBe(String(start + 40));
  });
});
