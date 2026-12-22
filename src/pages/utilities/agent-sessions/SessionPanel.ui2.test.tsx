/**
 * UI 2.0 puts the session's title and its context rail in one row. Turning
 * it on or off keeps the panel mounted, so a draft message survives.
 */
import { resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary } from "../../../lib/agentSessions";
import { setUi2 } from "../../../lib/ui2";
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

async function renderPanel() {
  await mockRail({ agent_session_models: [], check_installed_editors: [] });
  const noop = () => {};
  render(
    <SessionPanel
      session={session}
      agents={[]}
      projectName="demo"
      projectDirectory="/tmp/demo"
      onOpenProject={noop}
      view={EMPTY_SESSION}
      loading={false}
      error={null}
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
  await screen.findByRole("navigation", { name: "Project context" });
}

/** Whether the title's row also holds the rail. */
const sharesRow = () =>
  screen.getByText("Fix the retry loop").parentElement!.contains(screen.getByRole("navigation", { name: "Project context" }));

beforeEach(() => {
  resetInvokeMock();
  localStorage.clear();
});

afterEach(() => {
  act(() => setUi2(false));
  localStorage.clear();
});

describe("SessionPanel header", () => {
  it("keeps the rail in its own row until UI 2.0 is on", async () => {
    await renderPanel();
    expect(sharesRow()).toBe(false);
  });

  it("shares one row in UI 2.0, and keeps a draft message when the look changes", async () => {
    await renderPanel();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "half a thought" } });

    act(() => setUi2(true));
    await waitFor(() => expect(sharesRow()).toBe(true));
    expect(screen.getAllByRole("navigation", { name: "Project context" })).toHaveLength(1);
    expect(screen.getByRole("textbox")).toHaveValue("half a thought");

    act(() => setUi2(false));
    await waitFor(() => expect(sharesRow()).toBe(false));
    expect(screen.getByRole("textbox")).toHaveValue("half a thought");
  });
});
