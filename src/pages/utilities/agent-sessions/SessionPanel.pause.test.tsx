/**
 * Pausing from the chat: the Pause button while the agent works, then a bar
 * with Restart while the session is paused.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../lib/agentSessions";

const base: SessionSummary = {
  id: "s1",
  agent: "claude",
  project: "demo",
  folder: "/tmp/demo",
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: "working",
  activitySince: null,
  backgroundTasks: 0,
};
const working: SessionView = { ...EMPTY_SESSION, turnActive: true };

function panel(
  over: Partial<SessionSummary>,
  view: SessionView,
  onSetPaused?: (paused: boolean) => Promise<void>,
  onSend: () => Promise<boolean> = () => Promise.resolve(true),
) {
  const noop = () => {};
  return (
    <SessionPanel
      session={{ ...base, ...over }}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={view}
      loading={false}
      error={null}
      onSend={onSend}
      onCancel={noop}
      onCompact={noop}
      onAnswer={noop}
      onAnswerQuestion={noop}
      onAnswerSessionRequest={() => Promise.resolve()}
      onSetMode={noop}
      onSetChoice={noop}
      onSwitchAgent={noop}
      onResume={() => Promise.resolve()}
      onRestartTurn={noop}
      onSetPaused={onSetPaused}
      onArchive={noop}
      onRename={noop}
    />
  );
}

const pauseButton = () => screen.queryByRole("button", { name: "Pause this session" });
const bar = () => screen.queryByRole("status", { name: "Session paused" });

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [], check_installed_editors: [] });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

describe("SessionPanel pause", () => {
  it("pauses a working session once, however often the button is pressed", async () => {
    let settle = () => {};
    const onSetPaused = vi.fn(() => new Promise<void>((resolve) => (settle = resolve)));
    render(panel({}, working, onSetPaused));
    fireEvent.click(pauseButton()!);
    expect(pauseButton()).toBeNull();
    expect(onSetPaused.mock.calls).toEqual([[true]]);
    await act(async () => settle());
  });

  it("offers Pause for background tasks, and not when idle or for an orchestrator run", () => {
    const pause = () => Promise.resolve();
    const { rerender } = render(panel({ activity: "waiting" }, EMPTY_SESSION, pause));
    expect(pauseButton()).toBeNull();
    rerender(panel({ activity: "waiting", backgroundTasks: 1 }, EMPTY_SESSION, pause));
    expect(pauseButton()).not.toBeNull();
    rerender(panel({}, working));
    expect(pauseButton()).toBeNull();
  });

  it("says Pausing, then Paused, and restarts", async () => {
    const onSetPaused = vi.fn(() => Promise.resolve());
    const { rerender } = render(panel({ paused: true }, working, onSetPaused));
    expect(bar()!.textContent).toContain("Pausing.");
    expect(pauseButton()).toBeNull();
    const cutOff: SessionView = { ...EMPTY_SESSION, interruptedTurn: true };
    rerender(panel({ paused: true, activity: "waiting" }, cutOff, onSetPaused));
    expect(bar()!.textContent).toContain("Paused.");
    expect(screen.queryByRole("button", { name: "Restart turn" })).toBeNull();
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Restart" })));
    expect(onSetPaused.mock.calls).toEqual([[false]]);
  });

  it("offers Restart after the session has ended", () => {
    render(panel({ paused: true, running: false, activity: null }, { ...EMPTY_SESSION, exited: true }, () => Promise.resolve()));
    expect(screen.getByRole("button", { name: "Restart" })).toBeTruthy();
  });

  it("moves a waiting Cursor message back to the box, so it does not end the pause", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    const { rerender } = render(panel({ agent: "cursor" }, working, () => Promise.resolve(), onSend));
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "next" } });
    fireEvent.keyDown(box, { key: "Enter" });
    await act(async () => fireEvent.click(pauseButton()!));
    expect(box.value).toBe("next");
    rerender(panel({ agent: "cursor", paused: true, activity: "waiting" }, EMPTY_SESSION, () => Promise.resolve(), onSend));
    expect(onSend).not.toHaveBeenCalled();
  });
});
