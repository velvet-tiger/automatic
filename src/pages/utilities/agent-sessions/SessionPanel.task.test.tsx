/** Which sessions get a Task chip, and whose tasks it reads. */
import { invokeMock, resetInvokeMock } from "../../../test/tauriMock";
import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { EMPTY_SESSION } from "../../../lib/agentSessions";
import { sessionFixture } from "../../../test/agentMapFixtures";
import { detailOf, link, task, TRACKER } from "../../../plugins/tasks/fixtures";
import { clearTasks } from "../../../plugins/tasks/tasksStore";
import { mockRail } from "./rail/railFixtures";

vi.mock("./AgentSessionsProvider", () => ({ useAgentSessions: () => ({ sessions: [] }) }));

import SessionPanel from "./SessionPanel";

const SHOP = task("SHOP-142", "started");

async function renderPanel(orchestratorScope: string | null) {
  await mockRail({
    agent_session_models: [],
    check_installed_editors: [],
    list_app_plugins: [{ id: "tasks", enabled: true }],
    read_project_task_tracker: TRACKER,
    read_project_task: detailOf(SHOP),
  });
  const noop = () => {};
  render(
    <SessionPanel
      // An older session names its project by name.
      session={sessionFixture("s1", "demo", { taskLink: link("SHOP-142") })}
      agents={[]}
      projectName="demo"
      projectDirectory="/tmp/demo"
      taskProjectKey="key-demo"
      orchestratorScope={orchestratorScope}
      onOpenProject={noop}
      view={EMPTY_SESSION}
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
      onRestartTurn={() => undefined}
      onArchive={() => undefined}
      onRename={() => undefined}
    />,
  );
  await screen.findByRole("navigation", { name: "Project context" });
}
const reads = () => invokeMock.mock.calls.filter(([name]) => name === "read_project_task").map(([, args]) => args);
const chip = () => document.querySelector('button[data-chip="task"]');

describe("the Task chip of a session", () => {
  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
    localStorage.clear();
  });

  it("reads the linked task from the session's project by its key", async () => {
    await renderPanel(null);
    await waitFor(() => expect(chip()).toHaveTextContent("SHOP-142Cooking"));
    expect(reads()).toEqual([{ project: "key-demo", taskId: SHOP.id }]);
  });

  it("is not there for a run of an orchestrator, and reads nothing", async () => {
    await renderPanel("demo");
    expect(chip()).toBeNull();
    expect(reads()).toEqual([]);
  });
});
