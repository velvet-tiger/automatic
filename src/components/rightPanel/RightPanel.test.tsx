/**
 * The right panel's toggle, shortcut, picker and surfaces. The session
 * state and the Changes section are stand-ins, so the tests need no
 * running session.
 */
import { describe, it, expect, beforeEach, afterEach, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { invokeMock, mockInvoke, resetInvokeMock } from "../../test/tauriMock";
import { listen } from "@tauri-apps/api/event";
import { TerminalProvider, useTerminal } from "../terminal/TerminalContext";
import { MIN_MAIN_CONTENT_WIDTH, MIN_RIGHT_PANEL_WIDTH, RIGHT_PANEL_SHORTCUT_LABEL } from "../../lib/rightPanel";
import { loadAgentSessionsEnabled, resetAgentSessionsEnabledForTests } from "../../lib/agentSessionsSetting";
import { RightPanelProvider, useRightPanel } from "./RightPanelContext";
import RightPanel, { RightPanelToggleButton, useRightPanelShortcut } from "./RightPanel";

/** What the stand-in session provider reports. */
const sessionsState = vi.hoisted(() => ({
  feed: null as null | { sessionId: string; view: { exited: boolean; turnActive: boolean } },
  sessions: [] as { id: string; running: boolean }[],
  orchestrators: [] as { id: string; run: { id: string } | null }[],
  orchestratorId: null as string | null,
}));

vi.mock("../../pages/utilities/agent-sessions/AgentSessionsProvider", () => ({
  useAgentSessions: () => sessionsState,
}));
vi.mock("../../pages/utilities/agent-sessions/changes/ChangesSection", () => ({
  default: ({ sessionId, turnActive }: { sessionId: string; turnActive: boolean }) => (
    <div data-testid="changes" data-session={sessionId} data-turn={String(turnActive)} />
  ),
}));

// xterm needs a real layout, so its screen is a stand-in.
vi.mock("../terminal/TerminalView", () => ({
  default: ({ terminalId, visible, focusNonce }: { terminalId: string; visible: boolean; focusNonce: number | null }) => (
    <div data-testid="terminal-view" data-terminal={terminalId} data-visible={String(visible)} data-focus={focusNonce ?? ""} />
  ),
}));

function Shortcut() {
  const { toggle } = useRightPanel();
  useRightPanelShortcut(toggle);
  return null;
}

/** The bottom panel's state, and a button for its toggle. */
function BottomTerminal() {
  const { isOpen, tabs, toggle } = useTerminal();
  return (
    <div data-testid="terminal" data-open={String(isOpen)} data-tabs={tabs.length}>
      <button onClick={toggle}>Toggle bottom</button>
    </div>
  );
}

/**
 * The room the main content and the panel share. jsdom lays nothing out, so
 * the stand-in layout reports it through the row's and main's edges.
 */
let room = 1200;

let rectSpy: { mockRestore: () => void } | null = null;

/** The main content and the panel, side by side as App places them. */
function Layout() {
  const mainRef = useRef<HTMLElement>(null);
  return (
    <div data-testid="row">
      <main ref={mainRef} />
      <RightPanel besideRef={mainRef} />
    </div>
  );
}

function renderPanel(defaultFolder: () => Promise<string | null> = async () => null) {
  return render(
    <TerminalProvider defaultFolder={defaultFolder}>
      <RightPanelProvider>
        <Shortcut />
        <RightPanelToggleButton />
        <BottomTerminal />
        <Layout />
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
  beforeEach(async () => {
    resetInvokeMock();
    vi.mocked(listen).mockClear();
    localStorage.clear();
    sessionsState.feed = null;
    sessionsState.sessions = [];
    sessionsState.orchestrators = [];
    sessionsState.orchestratorId = null;
    room = 1200;
    // The row holds a 100px sidebar, then the main content and the panel.
    rectSpy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      if (this.tagName === "MAIN") return DOMRect.fromRect({ x: 100, width: 0 });
      if (this.dataset.testid === "row") return DOMRect.fromRect({ x: 0, width: 100 + room });
      return DOMRect.fromRect({ width: 0 });
    });
    let next = 0;
    mockInvoke({ terminal_list: [], terminal_open: () => `term-${++next}`, read_settings: { agent_sessions_enabled: true } });
    await loadAgentSessionsEnabled();
  });

  afterEach(() => {
    rectSpy?.mockRestore();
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

  /** Open the panel and pick Terminal, then wait for its shell's screen. */
  async function openSideTerminal() {
    openPanel();
    fireEvent.keyDown(screen.getByRole("button", { name: /Terminal/ }), { key: "t" });
    return screen.findByTestId("terminal-view");
  }
  const openCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === "terminal_open");

  it("opens a shell in the panel itself, in the home folder even with a project open", async () => {
    renderPanel(async () => "/work/project");
    const view = await openSideTerminal();
    expect(panel()).toContainElement(view);
    expect(view).toHaveAttribute("data-visible", "true");
    expect(view).not.toHaveAttribute("data-focus", "");
    expect(openCalls()).toHaveLength(1);
    expect(openCalls()[0][1]).toMatchObject({ cwd: null });
    expect(screen.queryByRole("heading", { name: "Open a surface" })).toBeNull();
  });

  it("keeps its terminal apart from the bottom panel's tabs", async () => {
    renderPanel(async () => "/work/project");
    await openSideTerminal();
    const bottom = screen.getByTestId("terminal");
    expect(bottom).toHaveAttribute("data-open", "false");
    expect(bottom).toHaveAttribute("data-tabs", "0");

    // The bottom panel has no tab of its own yet, so it opens one in the project.
    fireEvent.click(screen.getByRole("button", { name: "Toggle bottom" }));
    await vi.waitFor(() => expect(openCalls()).toHaveLength(2));
    expect(openCalls()[1][1]).toMatchObject({ cwd: "/work/project" });
    expect(bottom).toHaveAttribute("data-tabs", "1");

    fireEvent.click(screen.getByRole("button", { name: "Close terminal" }));
    expect(bottom).toHaveAttribute("data-open", "true");
    expect(bottom).toHaveAttribute("data-tabs", "1");
  });

  it("keeps the same shell when the panel hides or shows the picker", async () => {
    renderPanel();
    const view = await openSideTerminal();
    const focus = view.getAttribute("data-focus");
    pressShortcut();
    expect(view).toHaveAttribute("data-visible", "false");
    pressShortcut();
    expect(view).toHaveAttribute("data-visible", "true");
    expect(view.getAttribute("data-focus")).not.toBe(focus);

    fireEvent.click(screen.getByRole("button", { name: "Open a surface" }));
    expect(view).toHaveAttribute("data-visible", "false");
    fireEvent.click(screen.getByRole("button", { name: /Terminal/ }));
    expect(screen.getByTestId("terminal-view")).toBe(view);
    expect(view).toHaveAttribute("data-visible", "true");
    expect(openCalls()).toHaveLength(1);
  });

  it("ends the shell on close and goes back to the picker", async () => {
    renderPanel();
    await openSideTerminal();
    fireEvent.click(screen.getByRole("button", { name: "Close terminal" }));
    expect(invokeMock).toHaveBeenCalledWith("terminal_close", { id: "term-1" });
    expect(screen.queryByTestId("terminal-view")).toBeNull();
    expect(screen.getByRole("heading", { name: "Open a surface" })).toBeInTheDocument();
  });

  it("starts a new shell from the picker once the last one ended", async () => {
    renderPanel();
    await openSideTerminal();
    const onExit = vi.mocked(listen).mock.calls.find(([name]) => name === "terminal-exit")?.[1];
    if (!onExit) throw new Error("nothing listens for terminal exits");
    act(() => onExit({ event: "terminal-exit", id: 1, payload: { id: "term-1", exitCode: 0, signal: null } }));
    expect(screen.getByTestId("terminal-view")).toHaveAttribute("data-terminal", "term-1");

    fireEvent.click(screen.getByRole("button", { name: "Open a surface" }));
    fireEvent.click(screen.getByRole("button", { name: /Terminal/ }));
    await vi.waitFor(() => expect(screen.getByTestId("terminal-view")).toHaveAttribute("data-terminal", "term-2"));
  });

  it("shows why the shell could not start, and tries again from the picker", async () => {
    mockInvoke({ terminal_list: [], terminal_open: () => Promise.reject("no shell found") });
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Terminal/ }));
    expect(await screen.findByText("no shell found")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Open a surface" }));
    fireEvent.click(screen.getByRole("button", { name: /Terminal/ }));
    await vi.waitFor(() => expect(openCalls()).toHaveLength(2));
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

  it("reads no changes for an orchestrator's run", () => {
    sessionsState.feed = { sessionId: "run-1", view: { exited: false, turnActive: true } };
    sessionsState.orchestrators = [{ id: "orch-1", run: { id: "run-1" } }];
    sessionsState.orchestratorId = "orch-1";
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Changes/ }));
    expect(screen.queryByTestId("changes")).toBeNull();
    expect(screen.getByText(/An orchestrator changes no files itself/)).toBeInTheDocument();
  });

  it("reports no running turn for a session that is not running", () => {
    sessionsState.feed = { sessionId: "s-1", view: { exited: false, turnActive: true } };
    sessionsState.sessions = [{ id: "s-1", running: false }];
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Changes/ }));
    expect(screen.getByTestId("changes")).toHaveAttribute("data-turn", "false");
  });

  it("reports no running turn for an exited session", () => {
    sessionsState.feed = { sessionId: "s-1", view: { exited: true, turnActive: true } };
    sessionsState.sessions = [{ id: "s-1", running: true }];
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Changes/ }));
    expect(screen.getByTestId("changes")).toHaveAttribute("data-turn", "false");
  });

  it("reports no running turn for a session missing from the list", () => {
    sessionsState.feed = { sessionId: "s-1", view: { exited: false, turnActive: true } };
    sessionsState.sessions = [];
    renderPanel();
    openPanel();
    fireEvent.click(screen.getByRole("button", { name: /Changes/ }));
    expect(screen.getByTestId("changes")).toHaveAttribute("data-turn", "false");
  });

  it("hides Changes while agents are off", () => {
    resetAgentSessionsEnabledForTests();
    renderPanel();
    openPanel();
    expect(screen.queryByRole("button", { name: /Changes/ })).toBeNull();
    fireEvent.keyDown(screen.getByRole("button", { name: /Terminal/ }), { key: "d" });
    expect(screen.getByRole("heading", { name: "Open a surface" })).toBeInTheDocument();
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

  it("stops a drag at the room the main content leaves", () => {
    renderPanel();
    openPanel();
    const handle = screen.getByRole("separator", { name: "Resize the right panel" });
    const max = 1200 - MIN_MAIN_CONTENT_WIDTH;

    fireEvent.pointerDown(handle, { button: 0, pointerId: 1, clientX: 600 });
    fireEvent.pointerMove(handle, { pointerId: 1, clientX: 0 });
    expect(Number(handle.getAttribute("aria-valuenow"))).toBe(max);
    fireEvent.pointerUp(handle, { pointerId: 1, clientX: 0 });
    expect(localStorage.getItem("automatic.rightPanelWidth")).toBe(String(max));
    expect(panel().style.width).toBe(`${max}px`);
  });

  it("stops the arrow keys at the minimum width", () => {
    renderPanel();
    openPanel();
    const handle = screen.getByRole("separator", { name: "Resize the right panel" });
    for (let i = 0; i < 20; i++) fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(Number(handle.getAttribute("aria-valuenow"))).toBe(MIN_RIGHT_PANEL_WIDTH);
    expect(localStorage.getItem("automatic.rightPanelWidth")).toBe(String(MIN_RIGHT_PANEL_WIDTH));
  });

  it("shows a saved width too wide for the room narrower, and keeps the saved width for a wider window", () => {
    localStorage.setItem("automatic.rightPanelOpen", "true");
    localStorage.setItem("automatic.rightPanelWidth", "900");
    renderPanel();
    const max = 1200 - MIN_MAIN_CONTENT_WIDTH;
    expect(panel().style.width).toBe(`${max}px`);
    expect(localStorage.getItem("automatic.rightPanelWidth")).toBe("900");

    // The window grows, so the room does.
    room = 1700;
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    expect(panel().style.width).toBe("900px");
  });

  it("never takes more than the room beside the sidebars", () => {
    localStorage.setItem("automatic.rightPanelOpen", "true");
    room = 200;
    renderPanel();
    expect(panel().style.width).toBe("200px");
  });
});
