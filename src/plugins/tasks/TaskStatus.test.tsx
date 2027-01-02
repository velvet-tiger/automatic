/** Changing a status in the Tasks area: the status list, the Board and the settings. */
// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { listen } from "@tauri-apps/api/event";
import { AGENT_SESSION_EVENT } from "../../lib/agentSessions";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { sessionFixture } from "../../test/agentMapFixtures";
import { setUi2 } from "../../lib/ui2";
import { detailOf, keyAccount, link, projectStatuses, shownMove, STATUS_NAMES, statusUpdates, task, taskError, taskList, taskSessions, team, teamStatus, TRACKER } from "./fixtures";
import { loadTaskLayout, saveTaskLayout, type TaskLayout } from "./layoutSetting";
import { forgetStatusChanges } from "./statusChanges";
import { TaskToasts } from "./StatusToast";
import TasksArea, { type AreaSessions } from "./TasksArea";
import { clearTasks } from "./tasksStore";
import type { StatusUpdates, Task } from "./types";

const OPS = team({
  id: "team-2",
  name: "Ops",
  statuses: [teamStatus("to_do", { id: "o-todo", name: "Queue" }), teamStatus("done", { id: "o-done", name: "Shipped" })],
  targets: { default_start: null, default_pull_request: null, default_merge: "o-done", merged: "o-done" },
});
const A1 = task("A-1", "started", { title: "Fix the cart" });
const TASKS = [A1, task("A-4", "done", { title: "Old work" })];
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const fail = (error: unknown) => () => Promise.reject(error);
const change = (to = "s-done", from = "s-started") => ({ project: "key-a", taskId: A1.id, statusId: to, shownStatusId: from });

/** A stand-in for the tracker, which remembers the statuses it was given. */
function trackerOf(tasks: Task[]) {
  let now = tasks;
  const find = (id: unknown) => [...team().statuses, ...OPS.statuses].find((status) => status.id === id)!;
  return {
    list: () => taskList(now),
    detail: (args: InvokeArgs) => detailOf(now.find((t) => t.id === args?.taskId)!),
    move: (args: InvokeArgs) => {
      now = now.map((t) => (t.id === args?.taskId ? { ...t, status: find(args?.statusId) } : t));
      return { outcome: "changed", from: find(args?.shownStatusId), to: find(args?.statusId) };
    },
  };
}

function show(layout: TaskLayout, over: Record<string, InvokeRoute> = {}, tasks: Task[] = TASKS, sessions?: Partial<AreaSessions>) {
  saveTaskLayout(layout);
  const tracker = trackerOf(tasks);
  mockInvoke({
    read_project_task_tracker: TRACKER,
    list_project_tasks: tracker.list,
    read_project_task: tracker.detail,
    list_linear_key_accounts: { accounts: [keyAccount("acc-1")], damaged: [] },
    list_linear_projects: { projects: [TRACKER.project], more: false },
    project_task_statuses: projectStatuses(),
    project_task_sessions: taskSessions(),
    read_task_status_settings: statusUpdates(),
    save_task_status_settings: (args: InvokeArgs) => args?.settings,
    set_task_status: tracker.move,
    session_task_moves: [],
    ...over,
  });
  return render(
    <>
      <TasksArea projectKey="key-a" projectName="shop" onOpenIntegrations={() => {}} sessions={sessions && { list: [], agentsOn: true, ...sessions }} />
      <TaskToasts />
    </>,
  );
}

beforeEach(() => {
  resetInvokeMock();
  vi.mocked(listen).mockClear();
  clearTasks();
  forgetStatusChanges();
  localStorage.clear();
});
afterEach(() => act(() => setUi2(false)));

describe.each([false, true])("the status of a task, UI 2.0 %s", (ui2) => {
  beforeEach(() => act(() => setUi2(ui2)));

  const choose = async (name: string) => {
    const [status] = await screen.findAllByRole("button", { name: "Status of A-1" });
    fireEvent.click(status!);
    fireEvent.click(screen.getByRole("option", { name }));
  };

  it.each(["table", "list"] as const)("changes from the %s, with Undo that outlives its message", async (layout) => {
    show(layout);
    await choose(STATUS_NAMES.done);
    expect(await screen.findByText(`A-1 moved from ${STATUS_NAMES.started} to ${STATUS_NAMES.done}.`)).toBeInTheDocument();
    expect(calls("set_task_status")).toEqual([change()]);
    fireEvent.click(button("Dismiss"));
    // The change can still be undone from the task itself.
    if (layout === "table") {
      fireEvent.change(screen.getByRole("searchbox", { name: "Find a task" }), { target: { value: "A-1" } });
      expect(screen.queryByRole("complementary")).toBeNull();
      fireEvent.click(screen.getByText("Fix the cart"));
    }
    fireEvent.click(await screen.findByRole("button", { name: "Undo the change of A-1" }));
    expect(await screen.findByText(`A-1 is back in ${STATUS_NAMES.started}.`)).toBeInTheDocument();
    expect(calls("set_task_status")[1]).toEqual(change("s-started", "s-done"));
  });

  it("says when somebody changed the status meanwhile", async () => {
    show("table", { set_task_status: { outcome: "unchanged", reason: "statusChanged", now: teamStatus("to_do") } });
    await choose(STATUS_NAMES.done);
    expect(await screen.findByRole("alert")).toHaveTextContent(`A-1 is now ${STATUS_NAMES.to_do} in Linear, so it was not changed.`);
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });

  it.each([
    ["a failed read", taskError("unreachable", "Linear cannot be reached.")],
    ["a keychain failure", taskError("secret_store", "The keychain said no.")],
  ])("keeps the tasks on screen after %s of the statuses, and says why none can be changed", async (_, error) => {
    for (const layout of ["table", "board"] as const) {
      const { unmount } = show(layout, { project_task_statuses: fail(error) });
      expect(await screen.findByText("Fix the cart")).toBeInTheDocument();
      expect(await screen.findByText(new RegExp(`no status can be changed here. ${error.message}`))).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Status of A-1" })).toBeNull();
      if (layout === "board") expect(screen.getByText(/These cards cannot be moved/)).toHaveTextContent(error.message);
      unmount();
      clearTasks();
    }
  });

  it("shows status names as plain text", async () => {
    const evil = "<img src=x onerror=alert(1)>";
    const named = team();
    named.statuses = named.statuses.map((status) => (status.id === "s-done" ? { ...status, name: evil } : status));
    const { container } = show("board", { project_task_statuses: projectStatuses([named]) });
    expect(await screen.findByRole("region", { name: evil })).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
  });
});

describe("the Board", () => {
  const column = (name: string) => screen.findByRole("region", { name });
  const card = (key: string) => screen.getByRole("article", { name: key });

  /** Give each column a place of its own, 100 px wide, in the order on screen. The board shows from `visibleFrom` on. */
  function layOut(visibleFrom = 0) {
    const columns = screen.getAllByRole("region").filter((region) => within(region).queryAllByRole("heading", { level: 3 }).length > 0);
    columns.forEach((region, at) => {
      region.getBoundingClientRect = () => ({ left: at * 100, right: at * 100 + 100, top: 0, bottom: 500, width: 100, height: 500, x: at * 100, y: 0, toJSON: () => ({}) });
    });
    columns[0]!.closest("[data-drop-area]")!.getBoundingClientRect = () => ({ left: visibleFrom, right: 1000, top: 0, bottom: 500, width: 1000, height: 500, x: visibleFrom, y: 0, toJSON: () => ({}) });
    return (name: string) => columns.indexOf(screen.getByRole("region", { name })) * 100 + 50;
  }
  const pointer = (type: string, x: number, target: EventTarget = window) => {
    const event = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: 50, button: 0 });
    Object.defineProperty(event, "pointerId", { value: 1 });
    act(() => void target.dispatchEvent(event));
  };
  /** Take the card of `key` to `name`, and drop it unless `end` says otherwise. */
  const drag = (key: string, name: string, end: () => void = () => {}) => {
    const at = layOut();
    pointer("pointerdown", 0, screen.getByText(key));
    pointer("pointermove", at(name));
    end();
    pointer("pointerup", at(name));
  };

  it("has the team's columns in its order, without an empty backlog or canceled one", async () => {
    show("board");
    await column("Tasting");
    const names = screen.getAllByRole("heading", { level: 3 }).map((heading) => heading.textContent);
    expect(names).toEqual([`${STATUS_NAMES.to_do}0`, `${STATUS_NAMES.started}1`, "Tasting0", `${STATUS_NAMES.done}1`]);
    expect(loadTaskLayout()).toBe("board");
  });

  it("moves a dropped card, and offers Undo", async () => {
    show("board");
    await column("Tasting");
    drag("A-1", "Tasting");
    expect(within(await column("Tasting")).getByText("Fix the cart")).toBeInTheDocument();
    await waitFor(() => expect(calls("set_task_status")).toEqual([change("s-review")]));
    fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(async () => expect(within(await column(STATUS_NAMES.started)).getByText("Fix the cart")).toBeInTheDocument());
  });

  it("puts the card back when the change fails", async () => {
    show("board", { set_task_status: fail(taskError("no_access", "The key may not change this.")) });
    await column("Tasting");
    drag("A-1", "Tasting");
    expect(await screen.findByRole("alert")).toHaveTextContent("A-1 was not updated: The key may not change this.");
    expect(within(await column(STATUS_NAMES.started)).getByText("Fix the cart")).toBeInTheDocument();
  });

  it.each([
    ["Escape", () => void fireEvent.keyDown(window, { key: "Escape" })],
    ["a cancelled pointer", () => pointer("pointercancel", 0)],
    ["a window that loses focus", () => void fireEvent.blur(window)],
  ])("changes nothing when %s ends the drag", async (_, end) => {
    show("board");
    await column("Tasting");
    drag("A-1", "Tasting", end);
    expect(calls("set_task_status")).toEqual([]);
  });

  it("changes nothing when the card is dropped where a column is cut off", async () => {
    show("board");
    await column("Tasting");
    const at = layOut(100);
    pointer("pointerdown", 150, screen.getByText("A-1"));
    pointer("pointermove", at(STATUS_NAMES.to_do));
    pointer("pointerup", at(STATUS_NAMES.to_do));
    expect(calls("set_task_status")).toEqual([]);
  });

  it("changes nothing when another column came under the pointer than the marked one", async () => {
    show("board");
    await column("Tasting");
    const at = layOut();
    pointer("pointerdown", 150, screen.getByText("A-1"));
    pointer("pointermove", at("Tasting"));
    pointer("pointerup", at(STATUS_NAMES.done));
    expect(calls("set_task_status")).toEqual([]);
  });

  it("does not open the task when the button goes up after Escape", async () => {
    show("board");
    await column("Tasting");
    const title = screen.getByText("Fix the cart");
    drag("A-1", "Tasting", () => void fireEvent.keyDown(window, { key: "Escape" }));
    fireEvent.click(title);
    expect(screen.queryByRole("complementary")).toBeNull();
    await act(() => new Promise((resolve) => setTimeout(resolve, 5)));
    fireEvent.click(title);
    expect(screen.getByRole("complementary", { name: "Fix the cart" })).toBeInTheDocument();
  });

  it("opens a card on a press, and takes a small move for one", async () => {
    show("board");
    await column("Tasting");
    layOut();
    pointer("pointerdown", 0, screen.getByText("Fix the cart"));
    pointer("pointermove", 2);
    pointer("pointerup", 2);
    fireEvent.click(screen.getByText("Fix the cart"));
    expect(screen.getByRole("complementary", { name: "Fix the cart" })).toBeInTheDocument();
    expect(calls("set_task_status")).toEqual([]);
  });

  it("does not drag a card by a button on it", async () => {
    const result = taskSessions({
      outOfStep: [{ taskId: A1.id, reason: "merged", sessionIds: ["s1"], mergedAt: null }],
      links: [{ sessionId: "s1", link: link("A-1"), archived: false, work: "merged", mergedAt: null }],
    });
    show("board", { project_task_sessions: result }, TASKS, { list: [sessionFixture("s1", "key-a", { taskLink: link("A-1") })] });
    const move = await screen.findByRole("button", { name: `Move A-1 to ${STATUS_NAMES.done}` });
    const at = layOut();
    pointer("pointerdown", 150, move);
    pointer("pointermove", at("Tasting"));
    pointer("pointerup", at("Tasting"));
    expect(calls("set_task_status")).toEqual([]);
  });

  it("sends nothing when a read changed the card's status during the drag, and says so", async () => {
    let tasks = TASKS;
    show("board", { list_project_tasks: () => taskList(tasks) });
    await column("Tasting");
    const at = layOut();
    pointer("pointerdown", 150, screen.getByText("A-1"));
    pointer("pointermove", at("Tasting"));
    tasks = [{ ...A1, status: teamStatus("to_do") }, TASKS[1]!];
    fireEvent.focus(window);
    await waitFor(async () => expect(within(await column(STATUS_NAMES.to_do)).getByText("Fix the cart")).toBeInTheDocument());
    pointer("pointerup", at("Tasting"));
    expect(await screen.findByRole("alert")).toHaveTextContent(`A-1 is now ${STATUS_NAMES.to_do} in Linear, so it was not changed.`);
    expect(calls("set_task_status")).toEqual([]);
  });

  it("gives each team its own row, and refuses the statuses of another team", async () => {
    const other = { ...task("B-1", "to_do", { title: "Rotate logs" }), status: OPS.statuses[0]! };
    show("board", { project_task_statuses: projectStatuses([team(), OPS]) }, [...TASKS, other]);
    await column("Ops, Shipped");
    drag("A-1", "Ops, Shipped");
    expect(calls("set_task_status")).toEqual([]);
    drag("B-1", "Ops, Shipped");
    await waitFor(() => expect(calls("set_task_status")).toEqual([{ project: "key-a", taskId: other.id, statusId: "o-done", shownStatusId: "o-todo" }]));
  });

  it("says what is out of step on a card, and lists the sessions with no task", async () => {
    const sessions = [sessionFixture("s1", "key-a", { title: "Cart session", taskLink: link("A-1") }), sessionFixture("s5", "key-a", { title: "Loose session" })];
    const result = taskSessions({
      outOfStep: [{ taskId: A1.id, reason: "merged", sessionIds: ["s1"], mergedAt: null }],
      links: [{ sessionId: "s1", link: link("A-1"), archived: false, work: "merged", mergedAt: null }],
      withoutTask: ["s5"],
    });
    show("board", { project_task_sessions: result }, TASKS, { list: sessions });
    expect(within(await column("No task yet")).getByText("Loose session")).toBeInTheDocument();
    expect(within(card("A-1")).getByText("Merged")).toBeInTheDocument();
    fireEvent.click(within(card("A-1")).getByRole("button", { name: `Move A-1 to ${STATUS_NAMES.done}` }));
    await waitFor(() => expect(calls("set_task_status")).toEqual([change()]));
  });
});

describe("the task settings", () => {
  const open = async (over: Record<string, InvokeRoute> = {}, sessions?: Partial<AreaSessions>) => {
    show("table", over, TASKS, sessions);
    await screen.findByText("Fix the cart");
    fireEvent.click(button("Task settings"));
    return within(await screen.findByRole("region", { name: "Status updates" }));
  };
  const pick = async (label: string, option: string) => {
    await waitFor(() => expect(button(label)).toBeEnabled());
    fireEvent.click(button(label));
    fireEvent.click(screen.getByRole("option", { name: new RegExp(`^${option}`) }));
  };
  const saved = () => calls("save_task_status_settings").map((args) => (args as { settings: StatusUpdates }).settings);

  it("names the default of each event, and saves each pick", async () => {
    await open();
    expect(await screen.findByRole("button", { name: "When a session starts" })).toHaveTextContent(`Default: ${STATUS_NAMES.started}`);
    expect(button("When its pull request opens")).toHaveTextContent("Default: Tasting");
    expect(button("When its work is merged")).toHaveTextContent(`Default: ${STATUS_NAMES.done}`);
    await pick("Change a task's status", "Always");
    await pick("When a session starts", "No change");
    await pick("When its work is merged", "Tasting");
    await pick("Change a task's status", "Never");
    await waitFor(() => expect(saved()).toHaveLength(4));
    expect(saved()[2]).toEqual(statusUpdates({ mode: "always", on_start: { to: "no_change" }, on_merge: { to: "statuses", by_team: { "team-1": "s-review" } } }));
    expect(saved()[3]!.mode).toBe("never");
    expect(screen.queryByRole("button", { name: "When a session starts" })).toBeNull();
  });

  it("shows what was saved, and keeps the choice of a team it does not show", async () => {
    const before = statusUpdates({ on_merge: { to: "statuses", by_team: { "team-1": "s-done", elsewhere: "x" } } });
    await open({ project_task_statuses: projectStatuses([team(), OPS]), read_task_status_settings: before });
    expect(await screen.findByRole("button", { name: "When its work is merged, Shop" })).toHaveTextContent(STATUS_NAMES.done);
    expect(button("When its work is merged, Ops")).toHaveTextContent("No change");
    await pick("When its work is merged, Ops", "Shipped");
    await waitFor(() => expect(saved()).toHaveLength(1));
    expect(saved()[0]!.on_merge).toEqual({ to: "statuses", by_team: { "team-1": "s-done", elsewhere: "x", "team-2": "o-done" } });
  });

  it("says when the saved settings cannot be read, and replaces them only after the user chose to", async () => {
    await open({ read_task_status_settings: fail(taskError("unreadable_settings")) });
    expect(await screen.findByRole("alert")).toHaveTextContent("cannot read the saved status settings");
    expect(screen.queryByRole("button", { name: "Change a task's status" })).toBeNull();
    fireEvent.click(button("Choose again"));
    expect(saved()).toEqual([]);
    await pick("Change a task's status", "Never");
    await waitFor(() => expect(saved()).toEqual([statusUpdates({ mode: "never" })]));
  });

  it("saves what is already shown when the user picks it over unreadable settings", async () => {
    await open({ read_task_status_settings: fail(taskError("unreadable_settings")) });
    fireEvent.click(await screen.findByRole("button", { name: "Choose again" }));
    expect(screen.getByText(/Nothing is saved yet/)).toBeInTheDocument();
    await pick("Change a task's status", "Ask each time");
    await waitFor(() => expect(saved()).toEqual([statusUpdates()]));
    await waitFor(() => expect(screen.queryByText(/Nothing is saved yet/)).toBeNull());
  });

  it("keeps the choice of a hidden team when the only shown one gets No change", async () => {
    await open({ read_task_status_settings: statusUpdates({ on_merge: { to: "statuses", by_team: { "team-1": "s-done", elsewhere: "x" } } }) });
    expect(await screen.findByText(/A team that is not shown here has its own choice/)).toBeInTheDocument();
    await pick("When its work is merged", "No change");
    await waitFor(() => expect(saved()).toHaveLength(1));
    expect(saved()[0]!.on_merge).toEqual({ to: "statuses", by_team: { elsewhere: "x" } });
  });

  it("says why there are no statuses to choose when the tasks could not be read", async () => {
    show("table", { list_project_tasks: fail(taskError("source_missing", "The project is gone.")) });
    await screen.findByText(/The project is gone/);
    fireEvent.click(button("Task settings"));
    const region = within(await screen.findByRole("region", { name: "Status updates" }));
    expect(await region.findByText(/no status can be chosen now. The project is gone/)).toBeInTheDocument();
    expect(region.getByRole("button", { name: "Try again" })).toBeEnabled();
  });

  it("reads the tasks and their statuses once a rate limit ends", async () => {
    let limited = true;
    const limit = () => Promise.reject(taskError("rate_limited", "Linear asks to wait.", new Date(Date.now() + 200).toISOString()));
    show("table", { list_project_tasks: () => (limited ? limit() : taskList(TASKS)) });
    await screen.findByText(/Linear asks to wait/);
    fireEvent.click(button("Task settings"));
    const region = within(await screen.findByRole("region", { name: "Status updates" }));
    expect(await region.findByText(/Linear asks to wait/)).toBeInTheDocument();
    limited = false;
    expect(await region.findByRole("button", { name: "When a session starts" }, { timeout: 4000 })).toBeInTheDocument();
  });

  it("keeps the newest answer of a session whose changes come fast", async () => {
    const answers: ((moves: unknown) => void)[] = [];
    const sessions = [sessionFixture("s1", "key-a", { title: "One", taskLink: link("A-1") })];
    await open({ session_task_moves: () => new Promise((resolve) => answers.push(resolve)) }, { list: sessions });
    await waitFor(() => expect(answers).toHaveLength(1));
    const handlers = vi.mocked(listen).mock.calls.filter(([name]) => name === AGENT_SESSION_EVENT).map(([, handler]) => handler);
    const event = (sessionId: string) => ({ event: AGENT_SESSION_EVENT, id: 1, payload: { sessionId, seq: 1, event: { type: "taskStatusUpdated", ...shownMove() } } });
    await act(async () => handlers.forEach((handler) => [event("s1"), event("elsewhere")].forEach(handler)));
    expect(answers).toHaveLength(2);
    await act(async () => answers[1]!([shownMove({ link: link("A-1") })]));
    await act(async () => answers[0]!([shownMove({ link: link("A-1"), step: "sending" })]));
    const region = within(screen.getByRole("region", { name: "Changes Automatic made" }));
    expect(region.getAllByRole("listitem")).toHaveLength(1);
  });

  it("ignores a failure that is older than the newest answer", async () => {
    const reads: { resolve: (moves: unknown) => void; reject: (error: unknown) => void }[] = [];
    const sessions = [sessionFixture("s1", "key-a", { title: "One", taskLink: link("A-1") })];
    await open({ session_task_moves: () => new Promise((resolve, reject) => reads.push({ resolve, reject })) }, { list: sessions });
    await waitFor(() => expect(reads).toHaveLength(1));
    const handlers = vi.mocked(listen).mock.calls.filter(([name]) => name === AGENT_SESSION_EVENT).map(([, handler]) => handler);
    const payload = { sessionId: "s1", seq: 1, event: { type: "taskStatusUpdated", ...shownMove() } };
    await act(async () => handlers.forEach((handler) => handler({ event: AGENT_SESSION_EVENT, id: 1, payload })));
    await act(async () => reads[1]!.resolve([shownMove({ link: link("A-1") })]));
    await act(async () => reads[0]!.reject("gone"));
    const region = within(screen.getByRole("region", { name: "Changes Automatic made" }));
    expect(region.getAllByRole("listitem")).toHaveLength(1);
    expect(region.queryByText(/could not be read/)).toBeNull();
  });

  it("says when the statuses could not be read again after a save", async () => {
    let reads = 0;
    await open({ project_task_statuses: () => (reads++ === 0 ? projectStatuses() : Promise.reject(taskError("unreachable", "Linear cannot be reached."))) });
    await pick("When its work is merged", "Tasting");
    expect(await screen.findByText(/could not be read again.*Linear cannot be reached/)).toBeInTheDocument();
  });

  it("lists the changes Automatic made, newest first, with Undo", async () => {
    const sessions = [sessionFixture("s1", "key-a", { title: "One", taskLink: link("A-1") }), sessionFixture("s2", "key-a", { title: "Two", taskLink: link("A-4") }), sessionFixture("s3", "key-a")];
    const found: Record<string, unknown[]> = {
      s1: [shownMove({ id: "m1", link: link("A-1"), atMs: 1, canUndo: true }), shownMove({ id: "m0", link: link("A-1"), step: "skipped", reason: "never" })],
      s2: [shownMove({ id: "m2", link: link("A-4"), atMs: 2 })],
    };
    await open({ session_task_moves: (args: InvokeArgs) => found[String(args?.sessionId)], undo_task_move: null }, { list: sessions });
    const region = within(screen.getByRole("region", { name: "Changes Automatic made" }));
    await waitFor(() => expect(region.getAllByRole("listitem")).toHaveLength(2));
    expect(region.getAllByRole("listitem")[0]).toHaveTextContent("A-4 moved from");
    expect(calls("session_task_moves")).toEqual([{ sessionId: "s1" }, { sessionId: "s2" }]);
    fireEvent.click(region.getByRole("button", { name: "Undo the change of A-1" }));
    await waitFor(() => expect(calls("undo_task_move")).toEqual([{ sessionId: "s1", moveId: "m1" }]));
  });
});
