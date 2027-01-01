/**
 * UI 2.0 puts the session's title and its context rail in one row. Turning
 * it on or off keeps the panel mounted, so a draft message survives.
 */
import { resetInvokeMock } from "../../../test/tauriMock";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import SessionPanel from "./SessionPanel";
import { EMPTY_SESSION, type SessionSummary } from "../../../lib/agentSessions";
import { setUi2 } from "../../../lib/ui2";
import { GENERAL_WORK_TYPE } from "../../../lib/workTypes";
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

async function renderPanel(
  over: Partial<SessionSummary> = {},
  routes: Parameters<typeof mockRail>[0] = {},
  onSetWorkType?: (workType: string) => Promise<void>,
) {
  await mockRail({ agent_session_models: [], check_installed_editors: [], ...routes });
  const noop = () => {};
  render(
    <SessionPanel
      session={{ ...session, ...over }}
      agents={[]}
      projectName="demo"
      projectDirectory="/tmp/demo"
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
      onRestartTurn={() => undefined}
      onArchive={() => undefined}
      onRename={() => undefined}
      onSetWorkType={onSetWorkType}
    />,
  );
}

const railShown = () => screen.findByRole("navigation", { name: "Project context" });
/** The branch in the title line, outside the rail. */
const branchLabel = () => screen.queryByTitle("Worktree: /tmp/demo");
const IN_WORKTREE = { worktreeBranch: "session/retry" };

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
    await railShown();
    expect(sharesRow()).toBe(false);
  });

  it("shares one row in UI 2.0, and keeps a draft message when the look changes", async () => {
    await renderPanel();
    await railShown();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "half a thought" } });

    act(() => setUi2(true));
    await waitFor(() => expect(sharesRow()).toBe(true));
    expect(screen.getAllByRole("navigation", { name: "Project context" })).toHaveLength(1);
    expect(screen.getByRole("textbox")).toHaveValue("half a thought");

    act(() => setUi2(false));
    await waitFor(() => expect(sharesRow()).toBe(false));
    expect(screen.getByRole("textbox")).toHaveValue("half a thought");
  });

  it("leaves the branch to the Git chip in UI 2.0", async () => {
    setUi2(true);
    await renderPanel(IN_WORKTREE);
    await railShown();
    await waitFor(() => expect(branchLabel()).toBeNull());
  });

  it("names the branch in UI 2.0 when the user turned the Git chip off", async () => {
    localStorage.setItem("automatic.agentSessions.rail.hiddenChips", JSON.stringify(["git"]));
    setUi2(true);
    await renderPanel(IN_WORKTREE);
    await railShown();
    expect(branchLabel()).toHaveTextContent("session/retry");
  });

  it("names the branch in UI 2.0 when the project cannot be read", async () => {
    setUi2(true);
    await renderPanel(IN_WORKTREE, {
      read_project: () => {
        throw new Error("no such project");
      },
    });
    await screen.findByText(/Could not read the project/);
    expect(branchLabel()).toHaveTextContent("session/retry");
  });
});

describe("SessionPanel work type", () => {
  it.each([false, true])("names the session's work type beside its project (UI 2.0: %s)", async (ui2) => {
    setUi2(ui2);
    await renderPanel({ workType: { name: "Bug fix" } });
    await railShown();
    expect(screen.getByTitle("Work type: Bug fix")).toHaveTextContent("Bug fix");
  });

  const TYPES = { types: [GENERAL_WORK_TYPE, { ...GENERAL_WORK_TYPE, id: "bug-fix", name: "Bug fix" }], problem: null };
  const picker = () => screen.getByRole("button", { name: "Work type" });

  it("switches a General session to another type, once at a time", async () => {
    const onSetWorkType = vi.fn(() => new Promise<void>(() => {}));
    await renderPanel({}, { agent_session_work_types: TYPES }, onSetWorkType);
    await railShown();
    expect(picker()).toHaveTextContent("General");
    fireEvent.click(picker());
    fireEvent.click(await screen.findByRole("option", { name: /Bug fix/ }));
    expect(onSetWorkType.mock.calls).toEqual([["bug-fix"]]);
    expect(picker()).toBeDisabled();
  });

  it("keeps the name of a type deleted since", async () => {
    await renderPanel({ workType: { name: "Old type" } }, { agent_session_work_types: TYPES }, () => Promise.resolve());
    await railShown();
    expect(picker()).toHaveTextContent("Old type");
  });

  it.each([{ paused: true }, { running: false }])("cannot switch a session that takes no message: %o", async (over) => {
    await renderPanel(over, { agent_session_work_types: TYPES }, () => Promise.resolve());
    await railShown();
    expect(picker()).toBeDisabled();
  });

  it("shows nothing for a General session without a picker", async () => {
    await renderPanel();
    await railShown();
    expect(screen.queryByTitle(/^Work type:/)).toBeNull();
  });
});
