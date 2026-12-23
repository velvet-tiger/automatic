/**
 * Cursor stops its running turn for a new message, so a message sent
 * mid-turn waits until the turn ends, unless the user sends it now. Claude
 * Code and Codex take the message into the running turn.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type AgentId, type SessionSummary, type SessionView } from "../../../lib/agentSessions";

function sessionOf(agent: AgentId): SessionSummary {
  return {
    id: "s1",
    agent,
    project: "demo",
    folder: "/tmp/demo",
    title: "Demo",
    agentSessionId: "cli-1",
    startedAt: "2026-12-10T00:00:00Z",
    updatedAt: "2026-12-10T00:00:00Z",
    running: true,
    activity: null,
    activitySince: null,
    backgroundTasks: 0,
  };
}

const working: SessionView = { ...EMPTY_SESSION, turnActive: true };
const idle: SessionView = { ...EMPTY_SESSION, turnActive: false };

function panel(agent: AgentId, view: SessionView, onSend: (text: string, files: string[]) => Promise<boolean>) {
  const noop = () => {};
  return (
    <SessionPanel
      session={sessionOf(agent)}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={view}
      loading={false}
      error={null}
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
      onRestartTurn={() => undefined}
      onArchive={() => undefined}
      onRename={() => undefined}
    />
  );
}

function type(text: string) {
  const box = screen.getByRole("textbox");
  fireEvent.change(box, { target: { value: text } });
  fireEvent.keyDown(box, { key: "Enter" });
}

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [], check_installed_editors: [] });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

describe("SessionPanel messages sent mid-turn", () => {
  it("holds a Cursor message until the turn ends, then sends it", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    const { rerender } = render(panel("cursor", working, onSend));
    type("first");
    type("second");
    expect(onSend).not.toHaveBeenCalled();
    expect(screen.getByRole("status", { name: "Message waiting" }).textContent).toContain("first");

    rerender(panel("cursor", idle, onSend));
    await waitFor(() => expect(onSend).toHaveBeenCalledWith("first\n\nsecond", []));
    expect(onSend).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("status", { name: "Message waiting" })).toBeNull();
  });

  it("sends a held Cursor message at once on Send now", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    render(panel("cursor", working, onSend));
    type("stop and do this");
    fireEvent.click(screen.getByRole("button", { name: "Send now" }));
    await waitFor(() => expect(onSend).toHaveBeenCalledWith("stop and do this", []));
    expect(screen.queryByRole("status", { name: "Message waiting" })).toBeNull();
  });

  it("moves a held message back to the message box on Edit", () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    render(panel("cursor", working, onSend));
    type("draft");
    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("draft");
    expect(onSend).not.toHaveBeenCalled();
  });

  it("runs a ! command at once while a Cursor turn runs", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    render(panel("cursor", working, onSend));
    type("!ls");
    await waitFor(() => expect(onSend).toHaveBeenCalledWith("!ls", []));
    expect(screen.queryByRole("status", { name: "Message waiting" })).toBeNull();
  });

  it("sends a Claude Code message into the running turn", async () => {
    const onSend = vi.fn(() => Promise.resolve(true));
    render(panel("claude", working, onSend));
    type("also this");
    await waitFor(() => expect(onSend).toHaveBeenCalledWith("also this", []));
    expect(screen.queryByRole("status", { name: "Message waiting" })).toBeNull();
  });
});
