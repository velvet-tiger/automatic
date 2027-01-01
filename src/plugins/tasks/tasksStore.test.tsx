// Loads first, so the imports below get the mocked Tauri modules.
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeArgs, type InvokeRoute } from "../../test/tauriMock";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { deferred } from "../../test/integrationFixtures";
import { detailOf, keyAccount, task, taskError, taskList, TRACKER } from "./fixtures";
import {
  chooseTracker,
  clearTasks,
  loadTracker,
  openTask,
  projectTasks,
  refreshTasks,
  removeAccount,
  replaceAccountKey,
  retryOpenTask,
} from "./tasksStore";
import type { TaskDetail, TaskList } from "./types";
import { REFRESH_INTERVAL_MS, useForgetTasksWhenOff, useTasksRefresh } from "./useTasksRefresh";

const KEY = "key-a";
const count = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).length;
const fail = (error: unknown) => () => Promise.reject(error);
const LIST = taskList([task("A-1")]);
const OTHER = { ...TRACKER, project: { id: "p2", name: "Billing" } };
const settle = () => act(async () => void (await vi.advanceTimersByTimeAsync(0)));

function routes(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({ read_project_task_tracker: TRACKER, list_project_tasks: LIST, save_project_task_tracker: null, ...over });
}

/** A project whose tracker and list are read. */
async function loaded(over: Record<string, InvokeRoute> = {}) {
  routes(over);
  await loadTracker(KEY);
  await refreshTasks(KEY, { asked: true });
}

function setVisible(state: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
}

beforeEach(() => {
  vi.useFakeTimers();
  resetInvokeMock();
  clearTasks();
  setVisible("visible");
});
afterEach(() => {
  vi.useRealTimers();
  setVisible("visible");
});

describe("reading the list", () => {
  it("keeps the last list when a later read fails, and says why", async () => {
    await loaded();
    routes({ list_project_tasks: fail(taskError("unreachable")) });
    await refreshTasks(KEY, { asked: false });
    expect(projectTasks(KEY)).toMatchObject({ list: LIST, loading: false, error: taskError("unreachable") });
    routes();
    await refreshTasks(KEY, { asked: false });
    expect(projectTasks(KEY).error).toBeNull();
  });

  it("has no list, and not an empty one, when the first read fails", async () => {
    await loaded({ list_project_tasks: fail(taskError("timed_out")) });
    expect(projectTasks(KEY)).toMatchObject({ list: null, error: taskError("timed_out") });
  });

  it("shares a running read instead of starting a second one", async () => {
    const answer = deferred<TaskList>();
    routes({ list_project_tasks: () => answer.promise });
    const reads = [refreshTasks(KEY, { asked: true }), refreshTasks(KEY, { asked: true }), refreshTasks(KEY, { asked: false })];
    expect(count("list_project_tasks")).toBe(1);
    answer.resolve(LIST);
    await Promise.all(reads);
    expect(projectTasks(KEY).list).toBe(LIST);
  });

  it("puts a fixed sentence in place of an error it does not know, which could repeat a key", async () => {
    const logged = vi.spyOn(console, "error");
    await loaded({ list_project_tasks: fail("invalid args: lin_api_MARKER") });
    expect(projectTasks(KEY).error).toEqual(taskError("failed", "Something went wrong. Try again."));
    expect(logged).not.toHaveBeenCalled();
  });
});

describe("reading the tracker again", () => {
  it("keeps the tracker and its list when that fails, and after a retry that works", async () => {
    await loaded();
    routes({ read_project_task_tracker: fail(taskError("failed")) });
    await loadTracker(KEY);
    const kept = { tracker: { status: "chosen", tracker: TRACKER }, list: LIST };
    expect(projectTasks(KEY)).toMatchObject({ ...kept, trackerError: taskError("failed") });

    routes({ list_project_tasks: fail(taskError("unreachable")) });
    await refreshTasks(KEY, { asked: true });
    expect(projectTasks(KEY)).toMatchObject({ ...kept, trackerError: null, error: taskError("unreachable") });
    const reads = count("read_project_task_tracker");
    await refreshTasks(KEY, { asked: true });
    expect(count("read_project_task_tracker")).toBe(reads);
  });

  it("clears the list when the retry finds another tracker", async () => {
    await loaded();
    routes({ read_project_task_tracker: fail(taskError("failed")) });
    await loadTracker(KEY);
    routes({ read_project_task_tracker: OTHER });
    await loadTracker(KEY);
    expect(projectTasks(KEY)).toMatchObject({ tracker: { status: "chosen", tracker: OTHER }, trackerError: null, list: null });
  });

  it("asks for a new choice when the saved settings are damaged", async () => {
    await loaded();
    routes({ read_project_task_tracker: fail(taskError("unreadable_settings")) });
    await loadTracker(KEY);
    expect(projectTasks(KEY).tracker).toEqual({ status: "failed", error: taskError("unreadable_settings") });
  });
});

describe("late answers", () => {
  it.each(["resolve", "reject"] as const)("ignores one for the tracker the project left (%s)", async (how) => {
    const late = deferred<TaskList>();
    await loaded();
    openTask(KEY, "id-A-1");
    routes({ list_project_tasks: () => late.promise });
    const read = refreshTasks(KEY, { asked: false });
    await chooseTracker(KEY, OTHER);
    expect(projectTasks(KEY)).toMatchObject({ list: null, open: null, loading: false, error: null });

    const next = taskList([task("B-1")]);
    routes({ list_project_tasks: next });
    // The new choice does not wait for the old read.
    await refreshTasks(KEY, { asked: false });
    if (how === "resolve") late.resolve(LIST);
    else late.reject(taskError("rate_limited"));
    await read;
    expect(projectTasks(KEY)).toMatchObject({ list: next, error: null, hold: null });
  });

  it.each([
    ["the key is another user's", () => replaceAccountKey(keyAccount("acc-1"), "k"), null],
    ["the account is removed", () => removeAccount("acc-1"), LIST],
  ])("ignores one asked for before %s", async (_name, change, kept) => {
    const late = deferred<TaskList>();
    await loaded();
    routes({
      list_project_tasks: () => late.promise,
      replace_linear_api_key: keyAccount("acc-1", "Acme", { user: { id: "ana", name: "Ana" } }),
      remove_linear_api_key: { projects: [], warning: null },
    });
    const read = refreshTasks(KEY, { asked: false });
    await change();
    late.resolve(taskList([task("OLD-1")]));
    await read;
    expect(projectTasks(KEY).list).toBe(kept);
  });

  it("gives an answer only to the project it was asked for", async () => {
    const late = deferred<TaskList>();
    const other = taskList([task("B-1")]);
    routes({ list_project_tasks: (args: InvokeArgs) => (args?.project === KEY ? late.promise : other) });
    const read = refreshTasks(KEY, { asked: true });
    await refreshTasks("key-b", { asked: true });
    late.resolve(LIST);
    await read;
    expect(projectTasks("key-b").list).toBe(other);
    expect(projectTasks(KEY).list).toBe(LIST);
  });

  it("ignores the detail of a task the user left", async () => {
    await loaded();
    const first = deferred<TaskDetail>();
    const second = detailOf(task("A-2"));
    routes({ read_project_task: (args: InvokeArgs) => (args?.taskId === "id-A-1" ? first.promise : second) });
    openTask(KEY, "id-A-1");
    openTask(KEY, "id-A-2");
    await settle();
    first.resolve(detailOf(task("A-1")));
    await settle();
    expect(projectTasks(KEY).open).toMatchObject({ id: "id-A-2", detail: second });
  });

  it("ignores one that comes after the plugin is off", async () => {
    const late = deferred<TaskList>();
    routes({ list_project_tasks: () => late.promise });
    const read = refreshTasks(KEY, { asked: true });
    clearTasks();
    late.resolve(LIST);
    await read;
    expect(projectTasks(KEY).list).toBeNull();
  });
});

describe("holds", () => {
  const limit = () => taskError("rate_limited", "Wait.", new Date(Date.now() + 5 * 60_000).toISOString());

  it("sends nothing before the end of a rate limit, even when asked", async () => {
    await loaded();
    routes({ list_project_tasks: fail(limit()) });
    await refreshTasks(KEY, { asked: true });
    expect(projectTasks(KEY)).toMatchObject({ list: LIST, hold: { kind: "rate" } });
    resetInvokeMock();
    routes();
    vi.advanceTimersByTime(4 * 60_000);
    await refreshTasks(KEY, { asked: true });
    openTask(KEY, "id-A-1");
    retryOpenTask(KEY);
    expect(invokeMock).not.toHaveBeenCalled();
    expect(projectTasks(KEY).open?.error?.message).toBe("Wait.");
    vi.advanceTimersByTime(61_000);
    await refreshTasks(KEY, { asked: false });
    expect(projectTasks(KEY)).toMatchObject({ error: null, hold: null });
  });

  it("stops reading on its own after a keychain failure, until the user asks", async () => {
    await loaded({ list_project_tasks: fail(taskError("secret_store")) });
    routes();
    await refreshTasks(KEY, { asked: false });
    expect(count("list_project_tasks")).toBe(1);
    await refreshTasks(KEY, { asked: true });
    expect(projectTasks(KEY)).toMatchObject({ list: LIST, hold: null });
  });

  it("holds the list too when a detail meets the keychain, also while the user tries again", async () => {
    await loaded();
    routes({ read_project_task: fail(taskError("secret_store")) });
    openTask(KEY, "id-A-1");
    await settle();
    const retry = deferred<TaskDetail>();
    routes({ read_project_task: () => retry.promise });
    retryOpenTask(KEY);
    // The dialog closes and the window gets the focus back.
    await refreshTasks(KEY, { asked: false });
    expect(count("list_project_tasks")).toBe(1);
    retry.resolve(detailOf(task("A-1")));
    await settle();
    expect(projectTasks(KEY)).toMatchObject({ hold: null, open: { error: null } });
  });

  it.each([limit, () => taskError("secret_store")])("ends with another tracker", async (error) => {
    await loaded({ list_project_tasks: fail(error()) });
    routes();
    await chooseTracker(KEY, OTHER);
    await refreshTasks(KEY, { asked: false });
    expect(projectTasks(KEY)).toMatchObject({ list: LIST, hold: null });
  });

  it.each([limit, () => taskError("secret_store")])("ends with another key", async (error) => {
    const account = keyAccount("acc-1");
    await loaded();
    routes({ list_project_tasks: fail(error()) });
    await refreshTasks(KEY, { asked: false });
    routes({ replace_linear_api_key: account });
    await replaceAccountKey(account, "k");
    // The same user sees the same tasks, so the list stays until the next one.
    expect(projectTasks(KEY)).toMatchObject({ list: LIST, hold: null, error: null });
    await refreshTasks(KEY, { asked: false });
    expect(count("list_project_tasks")).toBe(3);
  });
});

describe("changing the account", () => {
  const account = keyAccount("acc-1");

  it("clears the tasks when the new key is another user's", async () => {
    await loaded({ replace_linear_api_key: { ...account, user: { id: "ana", name: "Ana" } } });
    await replaceAccountKey(account, "k");
    expect(projectTasks(KEY)).toMatchObject({ list: null, open: null });
  });

  it("changes nothing when the new key is refused", async () => {
    await loaded();
    routes({ list_project_tasks: fail(taskError("secret_store")), replace_linear_api_key: fail(taskError("key_refused")) });
    await refreshTasks(KEY, { asked: false });
    const before = projectTasks(KEY);
    await expect(replaceAccountKey(account, "k")).rejects.toEqual(taskError("key_refused"));
    expect(projectTasks(KEY)).toBe(before);
  });

  it("leaves projects with another account alone", async () => {
    await loaded({ replace_linear_api_key: keyAccount("acc-2"), remove_linear_api_key: { projects: [], warning: null } });
    const before = projectTasks(KEY);
    await replaceAccountKey(keyAccount("acc-2"), "k");
    await removeAccount("acc-2");
    expect(projectTasks(KEY)).toBe(before);
  });

  it("changes nothing when the tracker cannot be saved", async () => {
    await loaded();
    routes({ save_project_task_tracker: fail(taskError("account_missing")) });
    const before = projectTasks(KEY);
    await expect(chooseTracker(KEY, OTHER)).rejects.toEqual(taskError("account_missing"));
    expect(projectTasks(KEY)).toBe(before);
  });

  it("clears the list when it finds another tracker saved, and keeps it for the same one", async () => {
    await loaded();
    await loadTracker(KEY);
    expect(projectTasks(KEY).list).toBe(LIST);
    routes({ read_project_task_tracker: { ...TRACKER, account: "acc-2" } });
    await loadTracker(KEY);
    expect(projectTasks(KEY).list).toBeNull();
  });
});

describe("useTasksRefresh", () => {
  const focus = () => act(async () => void window.dispatchEvent(new Event("focus")));
  const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
  const start = async () => {
    const view = renderHook(() => useTasksRefresh(KEY));
    await settle();
    return view;
  };

  it("reads on opening, each minute and on focus, and stops when Tasks closes", async () => {
    routes();
    const { unmount } = await start();
    expect(count("list_project_tasks")).toBe(1);
    await wait(REFRESH_INTERVAL_MS);
    expect(count("list_project_tasks")).toBe(2);
    await focus();
    expect(count("list_project_tasks")).toBe(3);
    unmount();
    await wait(3 * REFRESH_INTERVAL_MS);
    await focus();
    expect(count("list_project_tasks")).toBe(3);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("reads nothing while the window is hidden, and at once when it is back", async () => {
    routes();
    await start();
    setVisible("hidden");
    await wait(2 * REFRESH_INTERVAL_MS);
    expect(count("list_project_tasks")).toBe(1);
    setVisible("visible");
    await act(async () => void document.dispatchEvent(new Event("visibilitychange")));
    expect(count("list_project_tasks")).toBe(2);
  });

  it("stays quiet on focus and on the timer after a keychain failure", async () => {
    routes({ list_project_tasks: fail(taskError("secret_store")) });
    await start();
    for (let i = 0; i < 3; i++) {
      await focus();
      await wait(REFRESH_INTERVAL_MS);
    }
    expect(count("list_project_tasks")).toBe(1);
    // Focus that comes back while the asked read is still running shares it.
    const dialog = deferred<TaskList>();
    routes({ list_project_tasks: () => dialog.promise });
    void refreshTasks(KEY, { asked: true });
    await focus();
    dialog.reject(taskError("secret_store"));
    await focus();
    await wait(REFRESH_INTERVAL_MS);
    expect(count("list_project_tasks")).toBe(2);
  });

  it("reads when a rate limit ends, and not before", async () => {
    const until = Date.now() + 150_000;
    routes({ list_project_tasks: fail(taskError("rate_limited", "Wait.", new Date(until).toISOString())) });
    await start();
    routes();
    await wait(149_000);
    await focus();
    expect(count("list_project_tasks")).toBe(1);
    await wait(2_500);
    expect(count("list_project_tasks")).toBe(2);
  });

  it("reads at once after another key", async () => {
    routes({ replace_linear_api_key: keyAccount("acc-1") });
    await loadTracker(KEY);
    await start();
    await act(async () => void (await replaceAccountKey(keyAccount("acc-1"), "k")));
    expect(count("list_project_tasks")).toBe(2);
  });
});

describe("useForgetTasksWhenOff", () => {
  it("drops the lists when the plugin is turned off", async () => {
    const { rerender } = renderHook(({ on }) => useForgetTasksWhenOff(on), { initialProps: { on: true } });
    await loaded();
    rerender({ on: true });
    expect(projectTasks(KEY).list).toBe(LIST);
    rerender({ on: false });
    expect(projectTasks(KEY).list).toBeNull();
  });
});
