// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { deferred } from "../../test/integrationFixtures";
import { detailOf, keyAccount, task, taskError, taskList, taskSessions, TRACKER } from "./fixtures";
import {
  chooseTracker,
  clearTasks,
  compareSessions,
  loadTracker,
  projectTasks,
  readLinkedTask,
  readTasksToLink,
  refreshTasks,
  replaceAccountKey,
} from "./tasksStore";
import type { TaskList, TaskSessions } from "./types";

const KEY = "key-a";
const ID = "id-A-1";
const AUTO = { asked: false };
const count = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).length;
const fail = (error: unknown) => () => Promise.reject(error);
const RESULT = taskSessions({ withoutTask: ["s1"] });

function routes(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({
    read_project_task_tracker: TRACKER,
    list_project_tasks: taskList([task("A-1")]),
    read_project_task: detailOf(task("A-1")),
    save_project_task_tracker: null,
    project_task_sessions: RESULT,
    ...over,
  });
}
async function loaded(over: Record<string, InvokeRoute> = {}, key = KEY) {
  routes(over);
  await loadTracker(key);
  await refreshTasks(key, AUTO);
}

beforeEach(() => {
  vi.useFakeTimers();
  resetInvokeMock();
  clearTasks();
});
afterEach(() => void vi.useRealTimers());

describe("comparing", () => {
  it("sends facts only, and no text of a task", async () => {
    await loaded();
    await compareSessions(KEY);
    expect(invokeMock).toHaveBeenLastCalledWith("project_task_sessions", {
      project: KEY,
      account: "acc-1",
      tasks: [{ id: ID, kind: "started", recognized: true, assignedToMe: true }],
    });
    expect(projectTasks(KEY).comparison).toMatchObject({ result: RESULT, loading: false, error: null });
  });

  it("keeps the last result when a later one fails, and has none when the first fails", async () => {
    await loaded({ project_task_sessions: fail(taskError("failed")) });
    await compareSessions(KEY);
    expect(projectTasks(KEY).comparison).toMatchObject({ result: null, loading: false, error: taskError("failed") });
    routes();
    await compareSessions(KEY);
    routes({ project_task_sessions: fail(taskError("failed")) });
    await compareSessions(KEY);
    expect(projectTasks(KEY).comparison).toMatchObject({ result: RESULT, error: taskError("failed") });
  });

  it("runs one at a time, and once more for any calls meanwhile", async () => {
    const first = deferred<TaskSessions>();
    let runs = 0;
    await loaded({ project_task_sessions: () => (++runs === 1 ? first.promise : RESULT) });
    const all = [compareSessions(KEY), compareSessions(KEY), compareSessions(KEY)];
    expect(count("project_task_sessions")).toBe(1);
    first.resolve(taskSessions());
    await Promise.all(all);
    expect(count("project_task_sessions")).toBe(2);
    expect(projectTasks(KEY).comparison.result).toBe(RESULT);
  });

  it("drops an answer about a list that is no longer on screen", async () => {
    const late = deferred<TaskSessions>();
    let runs = 0;
    await loaded({ project_task_sessions: () => (++runs === 1 ? late.promise : RESULT) });
    const run = compareSessions(KEY);
    routes({ list_project_tasks: taskList([task("A-1", "done")]) });
    await refreshTasks(KEY, AUTO);
    late.resolve(taskSessions({ withoutTask: ["old"] }));
    await run;
    expect(projectTasks(KEY).comparison).toMatchObject({ result: RESULT, facts: [{ id: ID, kind: "done" }] });
  });

  it("lists a task once when the answer holds it twice, and compares it once", async () => {
    const [old, moved] = [task("A-1", "started", { updated_at: "2026-12-01T00:00:00Z" }), task("A-1", "done", { updated_at: "2026-12-02T00:00:00Z" })];
    await loaded({ list_project_tasks: taskList([moved, old]) });
    expect(projectTasks(KEY).list?.tasks).toEqual([moved]);
    await compareSessions(KEY);
    expect(count("project_task_sessions")).toBe(1);
    expect(projectTasks(KEY).comparison).toMatchObject({ result: RESULT, loading: false, facts: [{ kind: "done" }] });
  });

  it("drops an answer for a tracker the project left, and starts anew for the next", async () => {
    const late = deferred<TaskSessions>();
    await loaded({ project_task_sessions: () => late.promise });
    const run = compareSessions(KEY);
    await chooseTracker(KEY, { ...TRACKER, account: "acc-2" });
    late.resolve(RESULT);
    await run;
    expect(projectTasks(KEY).comparison).toMatchObject({ result: null, loading: false });
    routes();
    await refreshTasks(KEY, AUTO);
    await compareSessions(KEY);
    expect(projectTasks(KEY).comparison.result).toBe(RESULT);
  });

  it("forgets what another user's key read", async () => {
    await loaded({ replace_linear_api_key: keyAccount("acc-1", "Acme", { user: { id: "ana", name: "Ana" } }) });
    await compareSessions(KEY);
    await readLinkedTask(KEY, ID, AUTO);
    await replaceAccountKey(keyAccount("acc-1"), "x");
    expect(projectTasks(KEY)).toMatchObject({ linked: {}, comparison: { result: null } });
  });
});

describe("a session's linked task", () => {
  const read = (key = KEY) => readLinkedTask(key, ID, AUTO);
  const linked = (key = KEY) => projectTasks(key).linked[ID];

  it("is read at most once a minute, also after a failed read, and leaves the open task alone", async () => {
    await loaded({ read_project_task: fail(taskError("unreachable")) });
    await read();
    await read();
    expect(count("read_project_task")).toBe(1);
    expect(linked()).toMatchObject({ detail: null, error: taskError("unreachable") });
    expect(projectTasks(KEY).open).toBeNull();
    routes();
    vi.advanceTimersByTime(60_001);
    await read();
    expect(linked()).toMatchObject({ detail: { task: { key: "A-1" } }, error: null });
    expect(count("read_project_task")).toBe(2);
  });

  it("waits out a rate limit met by another project with the same account, even when asked", async () => {
    const until = new Date(Date.now() + 5 * 60_000).toISOString();
    const limit = taskError("rate_limited", "Wait.", until);
    await loaded({ list_project_tasks: fail(limit) }, "key-b");
    routes();
    await loadTracker(KEY);
    await read();
    await readLinkedTask(KEY, ID, { asked: true });
    await readTasksToLink(KEY, { asked: true });
    expect(count("read_project_task")).toBe(0);
    expect(count("list_project_tasks")).toBe(1);
    expect(linked()?.error).toEqual(limit);
    vi.advanceTimersByTime(5 * 60_000 + 1);
    await read();
    expect(count("read_project_task")).toBe(1);
  });

  it("is not read after a keychain failure on the account until the user asks, which ends the hold for each project", async () => {
    await loaded({ list_project_tasks: fail(taskError("secret_store")) }, "key-b");
    routes();
    await loadTracker(KEY);
    await read();
    vi.advanceTimersByTime(60 * 60_000);
    await read();
    await readTasksToLink(KEY, AUTO);
    expect(count("read_project_task")).toBe(0);
    expect(count("list_project_tasks")).toBe(1);
    await readLinkedTask(KEY, ID, { asked: true });
    expect(linked()).toMatchObject({ error: null, detail: { task: { key: "A-1" } } });
    expect([projectTasks(KEY).hold, projectTasks("key-b").hold]).toEqual([null, null]);
  });

  it("waits for another session's read, and does not read after that one is refused the keychain", async () => {
    const dialog = deferred<never>();
    routes({ read_project_task: () => dialog.promise });
    await loadTracker(KEY);
    await loadTracker("key-b");
    const reads = [read(), read("key-b"), readTasksToLink("key-b", AUTO)];
    await vi.advanceTimersByTimeAsync(0);
    expect(count("read_project_task")).toBe(1);
    dialog.reject(taskError("secret_store"));
    await Promise.all(reads);
    expect(count("read_project_task")).toBe(1);
    expect(count("list_project_tasks")).toBe(0);
    expect(linked("key-b")?.error).toEqual(taskError("secret_store"));
  });

  it("leaves out a waiting read whose session closed", async () => {
    const slow = deferred<unknown>();
    routes({ read_project_task: () => slow.promise });
    await loadTracker(KEY);
    await loadTracker("key-b");
    let open = true;
    const reads = [read(), readLinkedTask("key-b", ID, { asked: false, wanted: () => open })];
    open = false;
    slow.resolve(detailOf(task("A-1")));
    await Promise.all(reads);
    expect(count("read_project_task")).toBe(1);
    await read("key-b");
    expect(count("read_project_task")).toBe(2);
  });

  it("does not wait for another account's hold", async () => {
    await loaded({ read_project_task_tracker: { ...TRACKER, account: "acc-2" }, list_project_tasks: fail(taskError("secret_store")) }, "key-b");
    routes();
    await loadTracker(KEY);
    await read();
    expect(count("read_project_task")).toBe(1);
  });

  it("reads the list to link to when there is none or it is over a minute old", async () => {
    const answer = deferred<TaskList>();
    await loaded();
    await readTasksToLink(KEY, AUTO);
    expect(count("list_project_tasks")).toBe(1);
    vi.advanceTimersByTime(60_001);
    routes({ list_project_tasks: () => answer.promise });
    const again = readTasksToLink(KEY, AUTO);
    expect(count("list_project_tasks")).toBe(2);
    answer.resolve(taskList([]));
    await again;
  });
});
