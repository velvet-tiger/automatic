/** The error box at the end of a chat, and its Dismiss button. */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary } from "../../../lib/agentSessions";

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

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [], check_installed_editors: [] });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

it("asks to clear the error when Dismiss is pressed", () => {
  const onDismissError = vi.fn();
  const noop = () => {};
  render(
    <SessionPanel
      session={base}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={EMPTY_SESSION}
      loading={false}
      error="The agent stopped."
      onDismissError={onDismissError}
      onSend={() => Promise.resolve(true)}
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
      onArchive={noop}
      onRename={noop}
    />,
  );
  expect(screen.getByText("The agent stopped.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(onDismissError).toHaveBeenCalledTimes(1);
});
