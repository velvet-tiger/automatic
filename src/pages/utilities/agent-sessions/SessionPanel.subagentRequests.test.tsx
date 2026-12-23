/**
 * Requests a subagent raised show below the chat with the subagent that
 * asked, and answer with their own request id.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary, type SessionView, type SubagentEntry } from "../../../lib/agentSessions";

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

const subagent: SubagentEntry = {
  kind: "subagent",
  subagentId: "a1",
  toolCallId: "t1",
  title: "Count files",
  agentType: "Explore",
  activity: null,
  report: "",
  usage: null,
  model: null,
  status: "running",
  startedAtMs: 0,
  runStartedAtMs: 0,
  finishedRunsMs: 0,
  endedAtMs: null,
  entries: [],
};

const view: SessionView = {
  ...EMPTY_SESSION,
  entries: [subagent],
  permissions: [
    {
      requestId: "p1",
      title: "Allow Bash?",
      detail: "ls",
      reason: null,
      options: [
        { id: "allow", label: "Allow", allows: true },
        { id: "deny", label: "Deny", allows: false },
      ],
      complete: true,
      subagentId: "a1",
    },
  ],
  questions: [
    {
      requestId: "q1",
      questions: [
        { id: "0", header: "", question: "Which folder?", options: [], multiSelect: false, allowOther: true, secret: false },
      ],
      answerAsMessage: false,
      subagentId: "a1",
    },
  ],
};

function renderPanel(onAnswer: (requestId: string, optionId: string) => void, onAnswerQuestion: () => void) {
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
      onAnswer={onAnswer}
      onAnswerQuestion={onAnswerQuestion}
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

describe("SessionPanel subagent requests", () => {
  it("name the subagent that asked and answer with their own request id", () => {
    const onAnswer = vi.fn();
    const onAnswerQuestion = vi.fn();
    renderPanel(onAnswer, onAnswerQuestion);

    const labels = screen.getAllByText("Subagent: Count files (Explore)");
    expect(labels).toHaveLength(2);
    const [permissionCard, questionCard] = labels.map((label) => label.closest("div") as HTMLElement);
    expect(within(permissionCard).getByText("Allow Bash?")).toBeInTheDocument();
    fireEvent.click(within(permissionCard).getByRole("button", { name: "Allow" }));
    expect(onAnswer).toHaveBeenCalledWith("p1", "allow");

    expect(within(questionCard).getByText("Which folder?")).toBeInTheDocument();
    fireEvent.click(within(questionCard).getByRole("button", { name: "Skip" }));
    expect(onAnswerQuestion).toHaveBeenCalledWith("q1", null);

    expect(screen.getByText("Needs you")).toBeInTheDocument();
  });
});
