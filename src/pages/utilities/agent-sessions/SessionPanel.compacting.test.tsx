/**
 * The chat says that the agent is compacting the conversation, from the
 * request until the notice with the result.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary, type SessionView } from "../../../lib/agentSessions";

const session: SessionSummary = {
  id: "s1",
  agent: "claude",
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

function renderPanel(view: SessionView) {
  const noop = () => {};
  return render(
    <SessionPanel
      session={session}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={view}
      loading={false}
      error={null}
      onDismissError={() => {}}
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
      onRestartTurn={() => undefined}
      onArchive={() => undefined}
      onRename={() => undefined}
    />,
  );
}

beforeEach(() => {
  localStorage.clear();
  mockInvoke({ agent_session_models: [], check_installed_editors: [] });
});

afterEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

const LINE = "Compacting the conversation";
const afterReply: SessionView = {
  ...EMPTY_SESSION,
  entries: [{ kind: "assistant", text: "All done." }],
  turnActive: true,
  compacting: true,
};

describe("SessionPanel compacting", () => {
  it("says so when the last entry is the reply before /compact", () => {
    renderPanel(afterReply);
    expect(screen.getByText(LINE)).toBeInTheDocument();
  });

  it("takes the place of Working", () => {
    renderPanel({ ...afterReply, entries: [] });
    expect(screen.getByText(LINE)).toBeInTheDocument();
    expect(screen.queryByText("Working")).not.toBeInTheDocument();
  });

  it("goes when the compaction is over", () => {
    renderPanel({ ...afterReply, entries: [], compacting: false });
    expect(screen.queryByText(LINE)).not.toBeInTheDocument();
    expect(screen.getByText("Working")).toBeInTheDocument();
  });
});
