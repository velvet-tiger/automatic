/**
 * The microphone button in both message boxes: it shows only when this
 * build can dictate, and only while the box can take a message.
 */
import { mockInvoke, resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import SessionPanel from "./SessionPanel";
import NewSession from "./NewSession";
import { EMPTY_SESSION, type SessionSummary } from "../../../lib/agentSessions";
import { resetDictationAvailabilityForTests } from "../../../lib/dictation";
import { resetSessionDefaultsForTests } from "../../../lib/sessionDefaultsSetting";
import { agentSetup } from "../../../test/agentSetup";

const MIC = "Dictate a message";

const session: SessionSummary = {
  id: "s1",
  agent: "claude",
  project: "demo",
  folder: "/work/app",
  title: "Demo",
  agentSessionId: "cli-1",
  startedAt: "2026-12-10T00:00:00Z",
  updatedAt: "2026-12-10T00:00:00Z",
  running: true,
  activity: null,
  activitySince: null,
  backgroundTasks: 0,
};

function renderPanel(running: boolean) {
  const noop = () => {};
  return render(
    <SessionPanel
      session={{ ...session, running }}
      agents={[]}
      projectName="demo"
      projectDirectory={null}
      onOpenProject={noop}
      view={EMPTY_SESSION}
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
      onRestartTurn={noop}
      onArchive={noop}
      onRename={noop}
    />,
  );
}

function renderNewSession() {
  return render(
    <NewSession
      agents={[agentSetup({ agent: "claude", label: "Claude", version: "2" })]}
      projects={[{ key: "key-app", name: "App", directory: "/tmp/app", readOnly: false }]}
      preferredProject={null}
      onRecheck={async () => {}}
      onStarted={() => {}}
    />,
  );
}

/** Lets the availability check and other startup reads answer. */
async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

beforeEach(() => {
  localStorage.clear();
  resetDictationAvailabilityForTests();
  resetSessionDefaultsForTests();
});

afterEach(() => {
  resetInvokeMock();
  resetDictationAvailabilityForTests();
});

describe("SessionPanel microphone", () => {
  it("shows when this build can dictate and the session runs", async () => {
    mockInvoke({ speech_available: true, agent_session_models: [] });
    renderPanel(true);
    expect(await screen.findByRole("button", { name: MIC })).toBeInTheDocument();
  });

  it("stays hidden when this build cannot dictate", async () => {
    mockInvoke({ speech_available: false, agent_session_models: [] });
    renderPanel(true);
    await settle();
    expect(screen.queryByRole("button", { name: MIC })).not.toBeInTheDocument();
  });

  it("stays hidden when the session has ended", async () => {
    mockInvoke({ speech_available: true, agent_session_models: [] });
    renderPanel(false);
    await settle();
    expect(screen.queryByRole("button", { name: MIC })).not.toBeInTheDocument();
  });
});

describe("NewSession microphone", () => {
  function mockScreen(available: boolean) {
    mockInvoke({
      speech_available: available,
      read_settings: { agent_sessions_enabled: true },
      agent_session_models: [],
      agent_session_default_choice: { model: null, effort: null },
      agent_session_worktree_repositories: { projectIsRepository: true, repositories: [] },
      // Never answers, so a send keeps the form busy.
      agent_session_folder_trust: () => new Promise(() => {}),
    });
  }

  it("shows when this build can dictate", async () => {
    mockScreen(true);
    renderNewSession();
    expect(await screen.findByRole("button", { name: MIC })).toBeInTheDocument();
  });

  it("stays hidden when this build cannot dictate", async () => {
    mockScreen(false);
    renderNewSession();
    await settle();
    expect(screen.queryByRole("button", { name: MIC })).not.toBeInTheDocument();
  });

  it("hides while the form is busy starting the session", async () => {
    mockScreen(true);
    renderNewSession();
    await screen.findByRole("button", { name: MIC });

    fireEvent.change(screen.getByLabelText("Message"), { target: { value: "Fix the bug" } });
    await waitFor(() => expect(screen.getByRole("button", { name: "Send" })).toBeEnabled());
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: MIC })).not.toBeInTheDocument());
  });
});
