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
  error: string | null = null,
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
      error={error}
      onDismissError={() => {}}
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

  it("scrolls to the reason a turn could not restart, even when the user had scrolled up", () => {
    const scrollTo = vi.fn();
    const original = Element.prototype.scrollTo;
    Element.prototype.scrollTo = scrollTo;
    try {
      const cutOff: SessionView = { ...EMPTY_SESSION, interruptedTurn: true };
      const shown = (error: string | null) => panel({ activity: "waiting" }, cutOff, undefined, undefined, error);
      const { container, rerender } = render(shown(null));
      const conversation = container.querySelector<HTMLElement>(".overflow-y-auto")!;
      Object.defineProperty(conversation, "scrollTop", { value: 100, writable: true });
      fireEvent.wheel(conversation, { deltaY: -10 });
      expect(screen.getByRole("button", { name: "Jump to latest" })).toBeTruthy();
      scrollTo.mockClear();
      rerender(shown("There is no stopped turn to restart in this session"));
      expect(scrollTo).toHaveBeenCalledTimes(1);
      expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
    } finally {
      Element.prototype.scrollTo = original;
    }
  });

  it("offers Restart after the session has ended", () => {
    render(panel({ paused: true, running: false, activity: null }, { ...EMPTY_SESSION, exited: true }, () => Promise.resolve()));
    expect(screen.getByRole("button", { name: "Restart" })).toBeTruthy();
  });

  it("offers Pause while a failed turn waits to be retried", () => {
    render(panel({ activity: "waiting", retryPending: true }, EMPTY_SESSION, () => Promise.resolve()));
    expect(pauseButton()).not.toBeNull();
  });

  it("hides the Next step bar while paused", async () => {
    const nextStep = {
      state: "unmerged",
      folder: "/tmp/demo",
      inWorktree: true,
      branch: "fix/scroll",
      mainBranch: "main",
      uncommittedFiles: 0,
      beforeSessionFiles: [],
      aheadOfMain: 1,
      sessionCommits: null,
      head: "50a2b9ea",
    };
    mockInvoke({ agent_session_models: [], check_installed_editors: [], agent_session_next_step: nextStep });
    const finished: SessionView = {
      ...EMPTY_SESSION,
      entries: [
        { kind: "user", text: "Fix the scroll", attachments: [] },
        { kind: "assistant", text: "Done." },
      ],
    };
    const pause = () => Promise.resolve();
    const { rerender } = render(panel({ activity: "waiting" }, finished, pause));
    expect(await screen.findByRole("region", { name: "Next step" })).toBeTruthy();
    rerender(panel({ activity: "waiting", paused: true }, finished, pause));
    expect(screen.queryByRole("region", { name: "Next step" })).toBeNull();
  });

  it("moves a waiting Cursor message back when the pause came from the list, even as the turn ends", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    const pause = () => Promise.resolve();
    const { rerender } = render(panel({ agent: "cursor" }, working, pause, onSend));
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "next" } });
    fireEvent.keyDown(box, { key: "Enter" });
    expect(box.value).toBe("");
    // The pause message and the turn's end arrive in one update.
    await act(async () => rerender(panel({ agent: "cursor", activity: "waiting" }, { ...EMPTY_SESSION, paused: true }, pause, onSend)));
    expect(box.value).toBe("next");
    expect(onSend).not.toHaveBeenCalled();
  });

  it("still sends a Cursor message the user holds while the agent is pausing", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    const pause = () => Promise.resolve();
    const pausing: SessionView = { ...working, paused: true };
    const { rerender } = render(panel({ agent: "cursor", paused: true }, pausing, pause, onSend));
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "next" } });
    fireEvent.keyDown(box, { key: "Enter" });
    await act(async () => rerender(panel({ agent: "cursor", paused: true, activity: "waiting" }, { ...pausing, turnActive: false }, pause, onSend)));
    expect(onSend).toHaveBeenCalledWith("next", []);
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
