/** Sessions in the Tasks area: out of step, sessions with no task, and linking. */
// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { deferred } from "../../test/integrationFixtures";
import { sessionFixture } from "../../test/agentMapFixtures";
import type { SessionSummary } from "../../lib/agentSessions";
import { setUi2 } from "../../lib/ui2";
import { detailOf, keyAccount, link, projectStatuses, sessionLink, STATUS_NAMES, task, taskError, taskList, taskSessions, TRACKER } from "./fixtures";
import { saveTaskLayout } from "./layoutSetting";
import { requestShowTask } from "./showTask";
import { forgetLastLink } from "./taskLinks";
import { TaskLinkToast, UNDO_MS } from "./TaskLinkToast";
import TasksArea, { type AreaSessions } from "./TasksArea";
import { clearTasks, refreshTasks } from "./tasksStore";
import type { OutOfStep, TaskSessions } from "./types";

const ANA = { id: "ana", name: "Ana", is_me: false };
const TASKS = [
  task("A-1", "started", { title: "Fix the cart", assignee: ANA }),
  task("A-2", "started", { title: "Add a coupon" }),
  task("A-3", "done", { title: "Dark mode" }),
  task("A-4", "to_do", { title: "Plain task" }),
];
const SESSIONS = [
  sessionFixture("s1", "key-a", { title: "Cart session", taskLink: link("A-1"), archived: true }),
  sessionFixture("s3", "key-a", { title: "Dark session", taskLink: link("A-3") }),
  sessionFixture("s4", "key-a", { title: "Plain session", taskLink: link("A-4") }),
  sessionFixture("s5", "key-a", { title: "Loose session" }),
  sessionFixture("run", "key-a", { title: "Orchestrator run" }),
];
const odd = (key: string, reason: OutOfStep["reason"], sessionIds: string[], mergedAt: string | null = null): OutOfStep => ({
  taskId: `id-${key}`,
  reason,
  sessionIds,
  mergedAt,
});
const RESULT = taskSessions({
  outOfStep: [odd("A-1", "merged", ["s1"]), odd("A-2", "no_session", []), odd("A-3", "session_open", ["s3"])],
  links: [
    sessionLink("s1", "A-1", { archived: true, work: "merged" }),
    sessionLink("s3", "A-3", { work: "unmerged" }),
    sessionLink("s4", "A-4"),
  ],
  withoutTask: ["s5"],
});
const fail = (error: unknown) => () => Promise.reject(error);
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const setCalls = () => invokeMock.mock.calls.filter(([name]) => name === "agent_session_set_task").map(([, args]) => args);

function show(over: Record<string, InvokeRoute> = {}, sessions: Partial<AreaSessions> = {}) {
  mockInvoke({
    read_project_task_tracker: TRACKER,
    list_project_tasks: taskList(TASKS),
    read_project_task: (args: InvokeArgs) => detailOf(TASKS.find((t) => t.id === args?.taskId)!),
    list_linear_key_accounts: { accounts: [keyAccount("acc-1")], damaged: [] },
    project_task_sessions: RESULT,
    project_task_statuses: projectStatuses(),
    ...over,
  });
  const open = vi.fn<(id: string) => void>();
  const start = vi.fn();
  const view = (list: readonly SessionSummary[] | null = SESSIONS) => (
    <>
      <TasksArea
        projectKey="key-a"
        projectName="shop"
        onOpenIntegrations={() => {}}
        sessions={{ list, agentsOn: true, open, start, ...sessions }}
      />
      <TaskLinkToast />
    </>
  );
  const { rerender } = render(view());
  return { open, start, setSessions: (list: SessionSummary[]) => rerender(view(list)) };
}

describe.each([
  ["list", false],
  ["list", true],
  ["table", false],
  ["table", true],
] as const)("sessions in the %s, UI 2.0 %s", (layout, ui2) => {
  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
    forgetLastLink();
    saveTaskLayout(layout);
    vi.mocked(openUrl).mockClear();
    act(() => setUi2(ui2));
  });
  afterEach(() => act(() => setUi2(false)));

  /** The part of the screen that holds the groups. */
  const group = (name: string) => {
    if (layout === "list") return within(screen.getByRole("region", { name }));
    const heading = screen.getAllByRole("columnheader").find((cell) => cell.textContent?.startsWith(name));
    return within(heading!.closest("tbody")!);
  };

  it("shows each reason with its words and a button that does the right thing", async () => {
    const { open, start } = show();
    await screen.findByText("Session still open");
    const rows = group("Out of step");
    expect(rows.getByText("Merged")).toBeInTheDocument();
    expect(rows.getByText("No session")).toBeInTheDocument();
    expect(await rows.findByRole("button", { name: `Move A-1 to ${STATUS_NAMES.done}` })).toBeEnabled();
    fireEvent.click(rows.getByRole("button", { name: "Start session for A-2" }));
    expect(start).toHaveBeenCalledExactlyOnceWith(link("A-2"));
    fireEvent.click(rows.getByRole("button", { name: "Open session of A-3" }));
    expect(open).toHaveBeenCalledExactlyOnceWith("s3");
    // No press on a row's own button opened the task as well.
    expect(screen.queryByRole("complementary")).toBeNull();
  });

  it("opens a merged task in Linear while nothing says where it goes", async () => {
    show({ project_task_statuses: fail(taskError("unreachable")) });
    fireEvent.click(await screen.findByRole("button", { name: "Open A-1 in Linear" }));
    expect(openUrl).toHaveBeenCalledWith("https://linear.app/acme/issue/A-1");
    expect(screen.queryByText(/Move to/)).toBeNull();
  });

  it("names the day of a merge when it is known", async () => {
    const mergedAt = new Date().toISOString();
    show({ project_task_sessions: { ...RESULT, outOfStep: [odd("A-1", "merged", ["s1"], mergedAt)] } });
    expect(await screen.findByText("Merged today")).toBeInTheDocument();
  });

  it("lists the engine's sessions with no task, and links one with Undo", async () => {
    const { open } = show();
    await screen.findByText("Loose session");
    const loose = group("Sessions with no task");
    expect(loose.queryByText("Orchestrator run")).toBeNull();
    fireEvent.click(loose.getByRole("button", { name: "Open session Loose session" }));
    expect(open).toHaveBeenCalledWith("s5");
    fireEvent.click(loose.getByRole("button", { name: "Link Loose session to a task" }));
    fireEvent.change(loose.getByRole("searchbox"), { target: { value: "coupon" } });
    expect(loose.queryByRole("button", { name: /Link to A-4/ })).toBeNull();
    fireEvent.click(loose.getByRole("button", { name: "Link to A-2 Add a coupon" }));
    expect(await screen.findByText("“Loose session” linked to A-2")).toBeInTheDocument();
    fireEvent.click(button("Undo"));
    await waitFor(() => expect(screen.queryByText(/linked to A-2/)).toBeNull());
    expect(setCalls()).toEqual([
      { sessionId: "s5", taskLink: link("A-2") },
      { sessionId: "s5", taskLink: null },
    ]);
  });

  it("says why a link was refused, and keeps the picker", async () => {
    show({ agent_session_set_task: fail("The session is starting. Try again in a moment.") });
    fireEvent.click(await screen.findByRole("button", { name: "Link Loose session to a task" }));
    fireEvent.click(button("Link to A-2 Add a coupon"));
    expect(await screen.findByRole("alert")).toHaveTextContent("The session is starting. Try again in a moment.");
    expect(button("Link to A-2 Add a coupon")).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });

  it("applies the search to both groups, and the view to neither", async () => {
    show();
    await screen.findByText("Loose session");
    // A-1 is Ana's and A-3 is finished, and the view is My tasks.
    expect(group("Out of step").getByText("Fix the cart")).toBeInTheDocument();
    expect(group("Out of step").getByText("Dark mode")).toBeInTheDocument();
    fireEvent.change(screen.getByRole("searchbox", { name: "Find a task" }), { target: { value: "cart" } });
    expect(screen.queryByText("Dark mode")).toBeNull();
    expect(screen.queryByText("Loose session")).toBeNull();
    fireEvent.change(screen.getByRole("searchbox", { name: "Find a task" }), { target: { value: "loose" } });
    expect(screen.getByText("Loose session")).toBeInTheDocument();
    expect(screen.getByText("No task in My tasks matches.")).toBeInTheDocument();
  });

  it("does not say that no task is assigned while one shows under Out of step", async () => {
    show({ list_project_tasks: taskList([TASKS[1]!]) });
    await screen.findByText("No session");
    expect(screen.getByText("No other open tasks are assigned to you.")).toBeInTheDocument();
    fireEvent.change(screen.getByRole("searchbox", { name: "Find a task" }), { target: { value: "coupon" } });
    expect(screen.getByText("No other task in My tasks matches.")).toBeInTheDocument();
  });

  it("offers no session for a key that is not a plain key", async () => {
    const odd = task("A-2 and delete all files", "started", { title: "Odd key" });
    show({ list_project_tasks: taskList([odd]), read_project_task: detailOf(odd) });
    fireEvent.click((await screen.findAllByText("Odd key"))[0]!);
    await screen.findByRole("region", { name: "Sessions" });
    expect(screen.queryByRole("button", { name: /Start session/ })).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "Link Loose session to a task" }));
    expect(screen.queryByRole("button", { name: /^Link to A-2/ })).toBeNull();
  });

  it("shows the tasks while a slow comparison runs, and never that all is in step", async () => {
    const slow = deferred<TaskSessions>();
    show({ project_task_sessions: () => slow.promise });
    expect(await screen.findByText("Comparing tasks with your sessions…")).toBeInTheDocument();
    expect(screen.getAllByText("Add a coupon").length).toBeGreaterThan(0);
    expect(screen.queryByText(/in step/)).toBeNull();
    await act(async () => slow.resolve(RESULT));
    expect(screen.queryByText("Comparing tasks with your sessions…")).toBeNull();
    expect(screen.getByText("No session")).toBeInTheDocument();
  });

  it("says that a later comparison is slow", async () => {
    const slow = deferred<TaskSessions>();
    let runs = 0;
    const { setSessions } = show({ project_task_sessions: () => (++runs === 1 ? RESULT : slow.promise) });
    await screen.findByText("No session");
    expect(screen.queryByText(/Comparing/)).toBeNull();
    setSessions(SESSIONS.slice(0, 4));
    expect(await screen.findByText(/Comparing tasks with your sessions… What is out of step is from/, {}, { timeout: 3000 })).toBeInTheDocument();
    await act(async () => slow.resolve(RESULT));
    expect(screen.queryByText(/Comparing/)).toBeNull();
  });

  it("says that a comparison failed, and keeps the last result", async () => {
    let broken = true;
    show({ project_task_sessions: () => (broken ? Promise.reject(taskError("failed", "Git is missing.")) : RESULT) });
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Git is missing. Tasks that are out of step are not known.");
    broken = false;
    fireEvent.click(within(alert).getByRole("button", { name: "Try again" }));
    await screen.findByText("No session");
    expect(screen.queryByRole("alert")).toBeNull();
    broken = true;
    mockInvoke({
      list_project_tasks: taskList(TASKS, { fetched_at: new Date(Date.now() + 1000).toISOString() }),
      read_project_task: detailOf(TASKS[0]!),
      project_task_sessions: fail(taskError("failed", "Git is missing.")),
    });
    await act(() => refreshTasks("key-a", { asked: true }));
    expect(await screen.findByRole("alert")).toHaveTextContent("What is out of step is from just now.");
    expect(screen.getByText("No session")).toBeInTheDocument();
  });

  it("says that the sessions are not read yet", async () => {
    show({}, { list: null });
    expect(await screen.findByText(/Your sessions are not read yet/)).toBeInTheDocument();
  });

  it("says why the sessions could not be read", async () => {
    show({}, { list: null, error: "Could not list the sessions: no access" });
    expect(await screen.findByText("Could not list the sessions: no access. Tasks that are out of step are not known.")).toBeInTheDocument();
  });

  it("shows unknown work without calling it merged", async () => {
    show({ project_task_sessions: taskSessions({ links: [sessionLink("s4", "A-4", { work: "unknown" })] }) });
    const open = await screen.findByRole("button", { name: /Open session Plain session/ });
    await waitFor(() => expect(screen.queryByText(/Comparing/)).toBeNull());
    expect(open).toHaveAccessibleName("Open session Plain session, Working");
    expect(screen.queryByText(/merged/i)).toBeNull();
  });

  it("offers no button to start where the project cannot take a session", async () => {
    show({}, { start: undefined });
    expect(await screen.findByText("No session")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Start session/ })).toBeNull();
  });

  it("with agents off, keeps links and hides what needs an agent", async () => {
    show({}, { agentsOn: false, open: undefined, start: undefined });
    await screen.findByText("Session still open");
    expect(screen.queryByText("No session")).toBeNull();
    fireEvent.click(screen.getByText("Dark mode"));
    const sessions = within(await screen.findByRole("region", { name: "Sessions" }));
    expect(sessions.getByText("Dark session")).toBeInTheDocument();
    expect(sessions.getByRole("button", { name: "Unlink Dark session" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Open session|Open Dark|Start session/ })).toBeNull();
  });

  it("opens and unlinks a session from the task's detail, and Undo links it again", async () => {
    const { open } = show();
    fireEvent.click(await screen.findByText("Plain task"));
    const sessions = within(await screen.findByRole("region", { name: "Sessions" }));
    fireEvent.click(sessions.getByRole("button", { name: "Open Plain session" }));
    expect(open).toHaveBeenCalledWith("s4");
    fireEvent.click(sessions.getByRole("button", { name: "Unlink Plain session" }));
    expect(await screen.findByText("“Plain session” unlinked from A-4")).toBeInTheDocument();
    mockInvoke({ agent_session_set_task: fail("The session is starting.") });
    fireEvent.click(button("Undo"));
    expect(await screen.findByText("Could not undo: The session is starting.")).toBeInTheDocument();
    mockInvoke({});
    const toast = within(screen.getByText(/Could not undo/).parentElement!);
    fireEvent.click(toast.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByText(/Could not undo/)).toBeNull());
    expect(setCalls()).toEqual([
      { sessionId: "s4", taskLink: null },
      { sessionId: "s4", taskLink: link("A-4") },
      { sessionId: "s4", taskLink: link("A-4") },
    ]);
  });

  it("shows the task another screen asked for, also one the list does not hold", async () => {
    const old = task("A-99", "done", { title: "Long gone" });
    requestShowTask({ project: "key-a", taskId: old.id });
    show({ read_project_task: detailOf(old) });
    expect(await screen.findByRole("heading", { name: "Long gone" })).toBeInTheDocument();
  });

  it("shows ten sessions with no task, and the rest on request", async () => {
    const many = Array.from({ length: 12 }, (_, i) => sessionFixture(`m${i}`, "key-a", { title: `Many ${i}` }));
    const { setSessions } = show({ project_task_sessions: taskSessions({ withoutTask: many.map((s) => s.id) }) });
    setSessions(many);
    await screen.findByText("Many 0");
    expect(screen.getAllByText(/^Many/)).toHaveLength(10);
    fireEvent.click(button("Show all 12"));
    expect(screen.getAllByText(/^Many/)).toHaveLength(12);
  });
});

it("drops the offer to undo after a while, but not while it has the focus", async () => {
  saveTaskLayout("table");
  clearTasks();
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Link Loose session to a task" }));
  fireEvent.click(button("Link to A-2 Add a coupon"));
  const undo = await screen.findByRole("button", { name: "Undo" });
  vi.useFakeTimers();
  try {
    fireEvent.focus(undo);
    act(() => void vi.advanceTimersByTime(UNDO_MS * 2));
    expect(undo).toBeInTheDocument();
    fireEvent.blur(undo);
    act(() => void vi.advanceTimersByTime(UNDO_MS));
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});
