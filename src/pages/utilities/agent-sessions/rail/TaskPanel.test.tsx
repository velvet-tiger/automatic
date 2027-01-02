/** The Task chip and panel of a session's rail. */
import { invokeMock, resetInvokeMock, type InvokeRoute } from "../../../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { sessionFixture } from "../../../../test/agentMapFixtures";
import type { SessionSummary, TaskLink } from "../../../../lib/agentSessions";
import { setUi2 } from "../../../../lib/ui2";
import { comment, detailOf, link, projectStatuses, sessionLink, STATUS_NAMES, task, taskError, taskList, taskSessions, TRACKER } from "../../../../plugins/tasks/fixtures";
import { onShowTaskRequested } from "../../../../plugins/tasks/showTask";
import { forgetStatusChanges } from "../../../../plugins/tasks/statusChanges";
import { forgetLastLink } from "../../../../plugins/tasks/taskLinks";
import { TaskLinkToast } from "../../../../plugins/tasks/TaskLinkToast";
import { clearTasks, compareSessions, loadTracker, projectTasks, refreshTasks } from "../../../../plugins/tasks/tasksStore";

const provider = vi.hoisted(() => ({ sessions: [] as unknown[] }));
vi.mock("../AgentSessionsProvider", () => ({ useAgentSessions: () => ({ sessions: provider.sessions as SessionSummary[] }) }));

import ContextRail from "./ContextRail";
import { mockRail, PROJECT_KEY, renderInRail, SESSION_ID } from "./railFixtures";

const SHOP = task("SHOP-142", "started", { title: "Fix the cart" });
const DETAIL = detailOf(SHOP, {
  description: "First part.\n\nSecond part.",
  comments: [
    comment("c2", { body: "Newest words", created_at: "2026-12-30T01:00:00Z" }),
    comment("c1", { body: "Older words", created_at: "2026-12-28T01:00:00Z" }),
  ],
});
const LINK = link("SHOP-142");
const MERGED = taskSessions({
  outOfStep: [{ taskId: SHOP.id, reason: "merged", sessionIds: [SESSION_ID], mergedAt: null }],
  links: [sessionLink(SESSION_ID, "SHOP-142", { work: "merged" })],
});
const fail = (error: unknown) => () => Promise.reject(error);
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const ROUTES: Record<string, InvokeRoute> = {
  list_app_plugins: [{ id: "tasks", enabled: true }],
  read_project_task_tracker: TRACKER,
  list_project_tasks: taskList([SHOP, task("SHOP-7", "to_do", { title: "Add a coupon" }), task("SHOP-1", "done")]),
  read_project_task: DETAIL,
  project_task_sessions: taskSessions(),
  project_task_statuses: projectStatuses(),
};
const mock = (over: Record<string, InvokeRoute> = {}) => act(() => mockRail({ ...ROUTES, ...over }));
const chip = () => document.querySelector<HTMLElement>('button[data-chip="task"]');
/** The rail of a session linked to `taskLink`, with its Task panel open. */
async function openPanel(taskLink: TaskLink | null, turnActive = false) {
  renderInRail(<><ContextRail /><TaskLinkToast /></>, null, { turnActive, task: { link: taskLink } });
  await waitFor(() => expect(chip()).not.toBeNull());
  fireEvent.click(chip()!);
  return within(screen.getByRole("dialog", { name: "Task" }));
}

describe.each([false, true])("the session's task, UI 2.0 %s", (ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
    forgetLastLink();
    forgetStatusChanges();
    localStorage.clear();
    vi.mocked(openUrl).mockClear();
    provider.sessions = [sessionFixture(SESSION_ID, PROJECT_KEY, { taskLink: LINK })];
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  it("shows the key at once, and the status once the task is read", async () => {
    let answer: (value: unknown) => void = () => {};
    await mock({ read_project_task: () => new Promise((resolve) => (answer = resolve)) });
    renderInRail(<ContextRail />, null, { task: { link: LINK } });
    await waitFor(() => expect(calls("read_project_task")).toEqual([{ project: PROJECT_KEY, taskId: SHOP.id }]));
    expect(chip()).toHaveTextContent(/^Task SHOP-142$/);
    await act(async () => answer(DETAIL));
    expect(chip()).toHaveTextContent("Task SHOP-142Cooking");
    // The list is not read for a linked session.
    expect(calls("list_project_tasks")).toEqual([]);
  });

  it("changes the status, and takes it back from the panel", async () => {
    const done = task("X-1", "done").status;
    await mock({ set_task_status: { outcome: "changed", from: SHOP.status, to: done } });
    const panel = await openPanel(LINK);
    fireEvent.click(await panel.findByRole("button", { name: "Status of SHOP-142" }));
    fireEvent.click(screen.getByRole("option", { name: STATUS_NAMES.done }));
    await waitFor(() => expect(chip()).toHaveTextContent(`Task SHOP-142${STATUS_NAMES.done}`));
    await mock({ set_task_status: { outcome: "unchanged", reason: "statusChanged", now: task("X-1", "to_do").status } });
    fireEvent.click(await panel.findByRole("button", { name: "Undo the change of SHOP-142" }));
    await waitFor(() => expect(chip()).toHaveTextContent(`Task SHOP-142${STATUS_NAMES.to_do}`));
    expect(calls("set_task_status")).toEqual([
      { project: PROJECT_KEY, taskId: SHOP.id, statusId: done.id, shownStatusId: SHOP.status.id },
      { project: PROJECT_KEY, taskId: SHOP.id, statusId: SHOP.status.id, shownStatusId: done.id },
    ]);
  });

  it("shows the key alone when the read fails, and the reason with Try again in the panel", async () => {
    await mock({ read_project_task: fail(taskError("unreachable", "Linear cannot be reached.")) });
    const panel = await openPanel(LINK);
    expect(await panel.findByRole("alert")).toHaveTextContent("Linear cannot be reached.");
    expect(chip()).toHaveTextContent(/^Task SHOP-142$/);
    await mock();
    fireEvent.click(panel.getByRole("button", { name: "Try again" }));
    expect(await panel.findByText("Fix the cart")).toBeInTheDocument();
    expect(panel.queryByRole("alert")).toBeNull();
  });

  it("offers no Try again during a rate limit", async () => {
    const until = new Date(Date.now() + 60_000).toISOString();
    await mock({ read_project_task: fail(taskError("rate_limited", "Linear asks to wait.", until)) });
    const panel = await openPanel(LINK);
    expect(await panel.findByRole("alert")).toHaveTextContent("Linear asks to wait.");
    expect(panel.queryByRole("button", { name: "Try again" })).toBeNull();
    fireEvent.focus(window);
    expect(calls("read_project_task")).toHaveLength(1);
  });

  it("shows the task, its first paragraph, the newest comment and what is out of step", async () => {
    await mock({ project_task_sessions: MERGED });
    const panel = await openPanel(LINK);
    expect(await panel.findByText("Fix the cart")).toBeInTheDocument();
    expect(panel.getByRole("button", { name: "Status of SHOP-142" })).toHaveTextContent("Cooking");
    for (const text of ["SHOP-142", "First part.", "Newest words"]) expect(panel.getByText(text)).toBeInTheDocument();
    for (const text of ["Second part.", "Older words"]) expect(panel.queryByText(text)).toBeNull();
    expect(await panel.findByText("Merged. Linear still says Cooking.")).toBeInTheDocument();
    fireEvent.click(panel.getByRole("button", { name: "Open in Linear" }));
    expect(openUrl).toHaveBeenCalledWith(SHOP.url);
    const shown = vi.fn();
    const stop = onShowTaskRequested(shown);
    fireEvent.click(panel.getByRole("button", { name: "Show in Tasks" }));
    stop();
    expect(shown).toHaveBeenCalledWith({ project: PROJECT_KEY, taskId: SHOP.id });
    expect(screen.queryByRole("dialog", { name: "Task" })).toBeNull();
  });

  it.each([
    ["works", MERGED],
    ["fails", fail(taskError("failed", "Git is missing."))],
  ])("leaves the project's own comparison as it is when the panel's %s", async (_, answer) => {
    const project = taskSessions({ withoutTask: ["other"] });
    await mock({ project_task_sessions: project });
    await loadTracker(PROJECT_KEY);
    await refreshTasks(PROJECT_KEY, { asked: false });
    await compareSessions(PROJECT_KEY);
    const before = projectTasks(PROJECT_KEY).comparison;
    expect(before.result).toBe(project);
    await mock({ project_task_sessions: answer });
    const panel = await openPanel(LINK);
    expect(await panel.findByText(/Merged\. Linear still says|Git is missing\./)).toBeInTheDocument();
    expect(calls("project_task_sessions").slice(-1)[0]).toMatchObject({ tasks: [{ id: SHOP.id }] });
    expect(projectTasks(PROJECT_KEY).comparison).toBe(before);
  });

  it("counts this project's sessions only, and an older one that has the project's name", async () => {
    provider.sessions = [
      sessionFixture(SESSION_ID, "demo", { taskLink: LINK }),
      sessionFixture("elsewhere", "key-other", { taskLink: LINK }),
    ];
    await mock({ project_task_sessions: MERGED });
    const panel = await openPanel(LINK);
    expect(await panel.findByText("Merged. Linear still says Cooking.")).toBeInTheDocument();
  });

  it("says that a comparison is slow, or waits for the turn", async () => {
    await mock({ project_task_sessions: () => new Promise(() => {}) });
    const panel = await openPanel(LINK);
    expect(await panel.findByText("Comparing this task with its sessions", {}, { timeout: 3000 })).toBeInTheDocument();
  });

  it("compares when the turn ends, and says so", async () => {
    await mock();
    const panel = await openPanel(LINK, true);
    expect(await panel.findByText("This task is compared with its sessions when the turn ends.")).toBeInTheDocument();
    expect(calls("project_task_sessions")).toEqual([]);
  });

  it("reads again on focus once the last read is over a minute old", async () => {
    await mock();
    renderInRail(<ContextRail />, null, { task: { link: LINK } });
    await waitFor(() => expect(chip()).toHaveTextContent("Cooking"));
    await act(async () => void fireEvent.focus(window));
    expect(calls("read_project_task")).toHaveLength(1);
    const now = vi.spyOn(Date, "now").mockReturnValue(Date.now() + 61_000);
    await act(async () => void fireEvent.focus(window));
    now.mockRestore();
    expect(calls("read_project_task")).toHaveLength(2);
  });

  it("reads the tasks to link to again when a rate limit ends", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const until = new Date(Date.now() + 90_000).toISOString();
      await mock({ list_project_tasks: fail(taskError("rate_limited", "Linear asks to wait.", until)) });
      const panel = await openPanel(null);
      expect(await panel.findByRole("alert")).toHaveTextContent("Linear asks to wait.");
      await mock();
      await act(() => vi.advanceTimersByTimeAsync(92_000));
      expect(panel.getByRole("button", { name: "Link to SHOP-142 Fix the cart" })).toBeInTheDocument();
      expect(panel.queryByRole("alert")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a refusal in the toast when the panel closed before it came", async () => {
    let refuse: (reason: unknown) => void = () => {};
    await mock({ agent_session_set_task: () => new Promise((_, reject) => (refuse = reject)) });
    const panel = await openPanel(LINK);
    fireEvent.click(await panel.findByRole("button", { name: "Unlink" }));
    await waitFor(() => expect(calls("agent_session_set_task")).toHaveLength(1));
    fireEvent.click(chip()!);
    expect(screen.queryByRole("dialog", { name: "Task" })).toBeNull();
    await act(async () => refuse("The session is starting."));
    expect(screen.getByRole("alert")).toHaveTextContent("Could not change the task of “My session”: The session is starting.");
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("undoes the second of two quick changes back to the first, before the session list is read again", async () => {
    await mock();
    const panel = await openPanel(LINK);
    fireEvent.click(await panel.findByRole("button", { name: "Link to another task" }));
    fireEvent.click(await panel.findByRole("button", { name: "Link to SHOP-7 Add a coupon" }));
    fireEvent.click(await panel.findByRole("button", { name: "Unlink" }));
    expect(await screen.findByText("“My session” unlinked from SHOP-7")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls("agent_session_set_task")).toHaveLength(3));
    expect(calls("agent_session_set_task").slice(-1)).toEqual([{ sessionId: SESSION_ID, taskLink: link("SHOP-7") }]);
  });

  it("unlinks with Undo", async () => {
    await mock();
    const panel = await openPanel(LINK);
    fireEvent.click(await panel.findByRole("button", { name: "Unlink" }));
    expect(await screen.findByText("“My session” unlinked from SHOP-142")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls("agent_session_set_task")).toHaveLength(2));
    expect(calls("agent_session_set_task")).toEqual([
      { sessionId: SESSION_ID, taskLink: null },
      { sessionId: SESSION_ID, taskLink: LINK },
    ]);
  });

  it("replaces the link, and Undo puts the earlier one back", async () => {
    await mock();
    const panel = await openPanel(LINK);
    fireEvent.click(await panel.findByRole("button", { name: "Link to another task" }));
    fireEvent.click(await panel.findByRole("button", { name: "Link to SHOP-7 Add a coupon" }));
    expect(await screen.findByText("“My session” linked to SHOP-7")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls("agent_session_set_task")).toHaveLength(2));
    expect(calls("agent_session_set_task")).toEqual([
      { sessionId: SESSION_ID, taskLink: link("SHOP-7") },
      { sessionId: SESSION_ID, taskLink: LINK },
    ]);
  });

  it("keeps the task on screen when the engine refuses", async () => {
    await mock({ agent_session_set_task: fail("The session is starting. Try again in a moment.") });
    const panel = await openPanel(LINK);
    await panel.findByText("Fix the cart");
    fireEvent.click(panel.getByRole("button", { name: "Unlink" }));
    expect(await panel.findByText(/The session is starting\. Try again in a moment\./)).toBeInTheDocument();
    expect(panel.getByText("Fix the cart")).toBeInTheDocument();
    expect(panel.getByRole("button", { name: "Unlink" })).toBeEnabled();
  });

  it("offers the open tasks to a session with no link", async () => {
    await mock();
    const panel = await openPanel(null);
    expect(chip()).toHaveTextContent("No task");
    fireEvent.click(await panel.findByRole("button", { name: "Link to SHOP-142 Fix the cart" }));
    expect(panel.queryByRole("button", { name: /SHOP-1 / })).toBeNull();
    await waitFor(() => expect(calls("agent_session_set_task")).toEqual([{ sessionId: SESSION_ID, taskLink: LINK }]));
    expect(calls("read_project_task")).toEqual([]);
  });

  it("does not read a task of another account, and offers to link again or unlink", async () => {
    await mock();
    const panel = await openPanel(link("SHOP-142", { account: "acc-old" }));
    expect(await panel.findByText(/now come from another account/)).toBeInTheDocument();
    expect(panel.getByText("SHOP-142")).toBeInTheDocument();
    expect(panel.getByRole("button", { name: "Link to another task" })).toBeInTheDocument();
    expect(panel.getByRole("button", { name: "Unlink" })).toBeInTheDocument();
    expect(panel.queryByRole("button", { name: "Show in Tasks" })).toBeNull();
    expect(calls("read_project_task")).toEqual([]);
  });

  it("shows no chip for a run of an orchestrator, or for a project with no tracker", async () => {
    await mock({ read_project_task_tracker: null });
    renderInRail(<ContextRail />, null, {});
    await screen.findByRole("navigation", { name: "Project context" });
    expect(chip()).toBeNull();
    expect(calls("read_project_task_tracker")).toEqual([]);
    renderInRail(<ContextRail />, null, { task: { link: null } });
    await waitFor(() => expect(calls("read_project_task_tracker")).not.toEqual([]));
    expect(chip()).toBeNull();
  });

  it("reads nothing and shows no chip while the plugin is off", async () => {
    await mock({ list_app_plugins: [] });
    renderInRail(<ContextRail />, null, { task: { link: LINK } });
    await screen.findByRole("navigation", { name: "Project context" });
    fireEvent.focus(window);
    expect(chip()).toBeNull();
    for (const command of ["read_project_task_tracker", "read_project_task", "list_project_tasks", "project_task_sessions"]) {
      expect(calls(command)).toEqual([]);
    }
  });
});
