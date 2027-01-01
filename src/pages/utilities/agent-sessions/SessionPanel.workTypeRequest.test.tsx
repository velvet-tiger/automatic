/** The chat shows the agent's request for another work type, and says when it cannot be approved. */
import { resetInvokeMock } from "../../../test/tauriMock";
import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import SessionPanel from "./SessionPanel";
import { applyEvent, EMPTY_SESSION, type SessionEvent, type SessionSummary } from "../../../lib/agentSessions";
import { mockRail, PROJECT_KEY } from "./rail/railFixtures";

const session: SessionSummary = {
  id: "s1",
  agent: "claude",
  project: PROJECT_KEY,
  folder: "/tmp/demo",
  title: "Fix the retry loop",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

const asked: SessionEvent = {
  type: "workTypeRequested",
  request: { requestId: "w1", workType: "bug-fix", name: "Bug fix", summary: "S", current: "Explore", reason: "It is a bug" },
};

async function renderPanel(over: Partial<SessionSummary> = {}, events: SessionEvent[] = []) {
  await mockRail({ agent_session_models: [], check_installed_editors: [] });
  const noop = () => {};
  render(
    <SessionPanel
      session={{ ...session, ...over }}
      agents={[]}
      projectName="demo"
      projectDirectory="/tmp/demo"
      onOpenProject={noop}
      view={[asked, ...events].reduce(applyEvent, EMPTY_SESSION)}
      loading={false}
      error={null}
      onDismissError={noop}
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
  return screen.findByRole("button", { name: "Change work type" });
}

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

describe("a work type request in the chat", () => {
  it("can be approved while the agent waits, and during a Claude turn", async () => {
    expect(await renderPanel({}, [{ type: "turnStarted" }])).toBeEnabled();
  });

  it.each([
    ["the session ended", { running: false }, [], "Resume the session"],
    ["the session is paused", { paused: true }, [], "The session is paused"],
    ["a Cursor turn runs", { agent: "cursor" as const }, [{ type: "turnStarted" as const }], "when the agent finishes its turn"],
  ])("cannot be approved while %s", async (_state, over, events, reason) => {
    expect(await renderPanel(over, events)).toBeDisabled();
    expect(screen.getByText(new RegExp(reason, "i"), { selector: "[role=status]" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Not now" })).toBeEnabled();
  });
});
