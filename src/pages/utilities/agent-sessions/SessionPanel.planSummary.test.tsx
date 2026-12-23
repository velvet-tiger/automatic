/**
 * A question card quotes the Problem and Solution of the plan the agent
 * wrote just before asking, so approving a long plan needs no scrolling.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary, type SessionView, type TranscriptEntry } from "../../../lib/agentSessions";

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

const question: SessionView["questions"][number] = {
  requestId: "q1",
  questions: [{ id: "0", header: "Plan", question: "Go ahead?", options: [], multiSelect: false, allowOther: true, secret: false }],
  answerAsMessage: false,
};

function viewWith(entries: TranscriptEntry[]): SessionView {
  return { ...EMPTY_SESSION, entries, questions: [question] };
}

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

describe("SessionPanel question card plan summary", () => {
  it("quotes the plan's Problem and Solution inside the card", () => {
    renderPanel(
      viewWith([
        { kind: "user", text: "fix it", attachments: [] },
        { kind: "assistant", text: "**Problem:** Sign-ups log nothing.\n\n**Solution:** Log every outcome.\n\n**Plan:**\n\n1. Step one." },
      ]),
    );
    const card = screen.getByText("Go ahead?").closest("div.rounded-xl") as HTMLElement;
    const summary = card.querySelector("details");
    expect(summary).not.toBeNull();
    expect(summary).toHaveTextContent("Plan summary");
    expect(summary).toHaveTextContent("Solution: Log every outcome.");
    expect(summary).toHaveTextContent("Problem: Sign-ups log nothing.");
    expect(summary).not.toHaveTextContent("Step one.");
  });

  it("shows no summary when the reply has no Solution", () => {
    renderPanel(viewWith([{ kind: "assistant", text: "Which folder should I use?" }]));
    const card = screen.getByText("Go ahead?").closest("div.rounded-xl") as HTMLElement;
    expect(card.querySelector("details")).toBeNull();
  });
});
