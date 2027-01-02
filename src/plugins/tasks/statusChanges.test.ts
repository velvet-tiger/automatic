/** Changes by hand against reads, limits and each other. */
import { invokeMock, mockInvoke, resetInvokeMock, type InvokeRoute } from "../../test/tauriMock";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderHook } from "@testing-library/react";
import { deferred } from "../../test/integrationFixtures";
import { detailOf, keyAccount, projectStatuses, task, taskError, taskList, teamStatus, TRACKER } from "./fixtures";
import { changeStatus, forgetStatusChanges, undoChange, useLastStatusChange, useStatusMessages } from "./statusChanges";
import { chooseTracker, clearTasks, isChanging, loadTracker, noteFailure, openTask, projectTasks, readLinkedTask, readStatuses, refreshTasks, replaceAccountKey } from "./tasksStore";
import type { PickedStatus, TaskDetail, TaskList } from "./types";

const A1 = task("A-1", "started");
const DONE = teamStatus("done");
const TODO = teamStatus("to_do");
const changed: PickedStatus = { outcome: "changed", from: A1.status, to: DONE };
const calls = (command: string) => invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const shown = (key = "p") => projectTasks(key).list?.tasks[0]?.status.id;
const messages = () => renderHook(() => useStatusMessages()).result.current;
/** The newest message, without the task it is about. */
const message = () => {
  const newest = [...messages()].pop();
  return newest === undefined ? null : { text: newest.text, failed: newest.failed, undo: newest.undo };
};
const last = () => renderHook(() => useLastStatusChange(A1.id)).result.current;
const fail = (error: unknown) => () => Promise.reject(error);

async function start(over: Record<string, InvokeRoute> = {}) {
  mockInvoke({ read_project_task_tracker: TRACKER, list_project_tasks: taskList([A1]), project_task_statuses: projectStatuses(), set_task_status: changed, ...over });
  await loadTracker("p");
  await refreshTasks("p", { asked: true });
}

describe("a change of a status by hand", () => {
  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
    forgetStatusChanges();
  });

  it("sends the status on screen, shows the new one at once, and can be undone after the message closed", async () => {
    const answer = deferred<PickedStatus>();
    await start({ set_task_status: () => answer.promise });
    const run = changeStatus("p", A1, DONE);
    expect(shown()).toBe(DONE.id);
    answer.resolve(changed);
    await run;
    expect(calls("set_task_status")).toEqual([{ project: "p", taskId: A1.id, statusId: DONE.id, shownStatusId: A1.status.id }]);
    const change = last()!;
    expect(message()).toMatchObject({ failed: false, undo: change });
    mockInvoke({ set_task_status: { outcome: "changed", from: DONE, to: A1.status } });
    await undoChange(change);
    expect(calls("set_task_status")[1]).toEqual({ project: "p", taskId: A1.id, statusId: A1.status.id, shownStatusId: DONE.id });
    expect(shown()).toBe(A1.status.id);
    expect(last()).toBeNull();
  });

  it("sends one change for two presses", async () => {
    const answer = deferred<PickedStatus>();
    await start({ set_task_status: () => answer.promise });
    const first = changeStatus("p", A1, DONE);
    expect(isChanging(A1.id)).toBe(true);
    await changeStatus("p", { ...A1, status: DONE }, TODO);
    answer.resolve(changed);
    await first;
    expect(calls("set_task_status")).toHaveLength(1);
  });

  it("keeps the new status over a read that started before it", async () => {
    await start();
    const old = deferred<TaskList>();
    mockInvoke({ list_project_tasks: () => old.promise, set_task_status: changed });
    const read = refreshTasks("p", { asked: true });
    await changeStatus("p", A1, DONE);
    old.resolve(taskList([A1]));
    await read;
    expect(shown()).toBe(DONE.id);
    // A read that started after it is the truth again.
    mockInvoke({ list_project_tasks: taskList([{ ...A1, status: TODO }]) });
    await refreshTasks("p", { asked: true });
    expect(shown()).toBe(TODO.id);
  });

  it("says that the status changed meanwhile, shows the real one and offers no Undo", async () => {
    await start({ set_task_status: { outcome: "unchanged", reason: "statusChanged", now: TODO } });
    await changeStatus("p", A1, DONE);
    expect(shown()).toBe(TODO.id);
    expect(message()).toEqual({ text: `A-1 is now ${TODO.name} in Linear, so it was not changed.`, failed: true, undo: null });
    expect(last()).toBeNull();
  });

  it("puts the old status back after a failure and after an unclear answer, and never sends again by itself", async () => {
    await start({ set_task_status: fail(taskError("unreachable", "Linear cannot be reached.")) });
    await changeStatus("p", A1, DONE);
    expect(shown()).toBe(A1.status.id);
    expect(message()).toMatchObject({ text: "A-1 was not updated: Linear cannot be reached.", failed: true });
    mockInvoke({ list_project_tasks: taskList([A1]), set_task_status: { outcome: "unconfirmed", from: A1.status, to: DONE } });
    await changeStatus("p", A1, DONE);
    expect(shown()).toBe(A1.status.id);
    expect(message()?.text).toMatch(/could not confirm/);
    expect(calls("set_task_status")).toHaveLength(2);
  });

  it("keeps a change whose Undo failed, and says when it can no longer be undone", async () => {
    await start();
    await changeStatus("p", A1, DONE);
    const change = last()!;
    mockInvoke({ set_task_status: fail(taskError("timed_out", "Linear took too long.")) });
    await undoChange(change);
    expect(message()).toEqual({ text: "Could not undo: Linear took too long.", failed: true, undo: change });
    expect(shown()).toBe(DONE.id);
    mockInvoke({ set_task_status: { outcome: "unchanged", reason: "statusChanged", now: TODO } });
    await undoChange(change);
    expect(message()).toEqual({ text: `A-1 is now ${TODO.name} in Linear, so the change cannot be undone.`, failed: true, undo: null });
    expect(last()).toBeNull();
  });

  it("keeps the newest status whatever order the reads end in", async () => {
    await start();
    const old = deferred<TaskDetail>();
    mockInvoke({ read_project_task: () => old.promise, set_task_status: changed, list_project_tasks: taskList([{ ...A1, status: TODO }]) });
    openTask("p", A1.id);
    await changeStatus("p", A1, DONE);
    await refreshTasks("p", { asked: true });
    old.resolve(detailOf(A1));
    await vi.waitFor(() => expect(projectTasks("p").open?.detail).not.toBeNull());
    expect(projectTasks("p").open?.detail?.task.status.id).toBe(TODO.id);
  });

  it("goes back to the confirmed status when a second change fails, not to one of an older read", async () => {
    await start();
    const old = deferred<TaskList>();
    const second = deferred<PickedStatus>();
    mockInvoke({ list_project_tasks: () => old.promise, set_task_status: changed });
    const read = refreshTasks("p", { asked: true });
    await changeStatus("p", A1, DONE);
    mockInvoke({ set_task_status: () => second.promise });
    const run = changeStatus("p", { ...A1, status: DONE }, TODO);
    old.resolve(taskList([A1]));
    await read;
    second.reject(taskError("unreachable"));
    await run;
    expect(shown()).toBe(DONE.id);
  });

  it("reads the session's task again too after an unclear answer", async () => {
    await start({ read_project_task: detailOf(A1) });
    await readLinkedTask("p", A1.id, { asked: false });
    mockInvoke({
      list_project_tasks: taskList([{ ...A1, status: DONE }]),
      read_project_task: detailOf({ ...A1, status: DONE }),
      set_task_status: { outcome: "unconfirmed", from: A1.status, to: DONE },
    });
    await changeStatus("p", A1, DONE);
    await vi.waitFor(() => expect(projectTasks("p").linked[A1.id]?.detail?.task.status.id).toBe(DONE.id));
    expect(shown()).toBe(DONE.id);
  });

  it("keeps a failure on screen when another task moves", async () => {
    await start({ set_task_status: fail(taskError("unreachable", "Linear cannot be reached.")) });
    await changeStatus("p", A1, DONE);
    mockInvoke({ set_task_status: changed });
    await changeStatus("p", task("A-2", "started"), DONE);
    expect(messages().map(({ text }) => text)).toEqual(["A-1 was not updated: Linear cannot be reached.", expect.stringContaining("A-2 moved")]);
  });

  it.each([
    ["another Linear project", () => chooseTracker("p", { ...TRACKER, project: { ...TRACKER.project, id: "other" } })],
    ["the key of another user", () => replaceAccountKey(keyAccount(TRACKER.account), "new").then(() => {})],
  ])("does not undo with %s", async (_, change) => {
    const other = keyAccount(TRACKER.account);
    await start({ save_project_task_tracker: null, replace_linear_api_key: { ...other, user: { ...other.user, id: "someone-else" } } });
    await changeStatus("p", A1, DONE);
    const made = last()!;
    await change();
    await undoChange(made);
    expect(calls("set_task_status")).toHaveLength(1);
    expect(message()).toMatchObject({ text: expect.stringContaining("cannot be undone here"), failed: true, undo: null });
  });

  it("sends nothing during a rate limit", async () => {
    await start();
    noteFailure("p", taskError("rate_limited", "Linear asks to wait.", new Date(Date.now() + 60_000).toISOString()));
    await changeStatus("p", A1, DONE);
    expect(calls("set_task_status")).toEqual([]);
    expect(message()?.text).toBe("A-1 was not updated: Linear asks to wait.");
    expect(shown()).toBe(A1.status.id);
  });

  it("ignores an answer that comes after the plugin was turned off", async () => {
    const answer = deferred<PickedStatus>();
    await start({ set_task_status: () => answer.promise });
    const run = changeStatus("p", A1, DONE);
    clearTasks();
    forgetStatusChanges();
    answer.resolve(changed);
    await run;
    expect(message()).toBeNull();
    expect(last()).toBeNull();
    expect(projectTasks("p").list).toBeNull();
  });
});

describe("the teams' statuses", () => {
  beforeEach(() => {
    resetInvokeMock();
    clearTasks();
  });

  it("are read once, and keep the last ones after a failed read", async () => {
    await start();
    await Promise.all([readStatuses("p"), readStatuses("p")]);
    await readStatuses("p");
    expect(calls("project_task_statuses")).toHaveLength(1);
    mockInvoke({ project_task_statuses: fail(taskError("unreachable")) });
    await readStatuses("p", { again: true });
    expect(projectTasks("p").statuses).toMatchObject({ result: projectStatuses(), error: { kind: "unreachable" } });
    // The next automatic read tries once more, and a good one is the last.
    mockInvoke({ project_task_statuses: projectStatuses() });
    await readStatuses("p");
    await readStatuses("p");
    expect(calls("project_task_statuses")).toHaveLength(3);
    expect(projectTasks("p").statuses.error).toBeNull();
  });

  it("forget where merged tasks go as soon as the settings changed, until a read after that", async () => {
    await start();
    await readStatuses("p");
    const merged = () => projectTasks("p").statuses.result?.teams[0]?.targets.merged;
    expect(merged()).toBe(DONE.id);
    const old = deferred<unknown>();
    mockInvoke({ project_task_statuses: () => old.promise });
    const refresh = readStatuses("p", { again: true });
    const saved = readStatuses("p", { settingsChanged: true });
    expect(merged()).toBeNull();
    // The read that ran during the save can have the old settings, and the one after it fails.
    mockInvoke({ project_task_statuses: fail(taskError("unreachable")) });
    old.resolve(projectStatuses());
    await Promise.all([refresh, saved]);
    expect(merged()).toBeNull();
    mockInvoke({ project_task_statuses: projectStatuses() });
    await readStatuses("p");
    expect(merged()).toBe(DONE.id);
  });

  it("end a keychain hold also when the user's read fails after the key was read", async () => {
    await start({ read_project_task: fail(taskError("unreachable")) });
    noteFailure("p", taskError("secret_store"));
    await readLinkedTask("p", A1.id, { asked: true });
    expect(projectTasks("p").hold).toBeNull();
    noteFailure("p", taskError("secret_store"));
    mockInvoke({ read_project_task: fail(taskError("secret_store")) });
    await readLinkedTask("p", A1.id, { asked: true });
    expect(projectTasks("p").hold?.kind).toBe("keychain");
  });

  it("are not read during a hold, and only the user ends a keychain one", async () => {
    await start();
    noteFailure("p", taskError("secret_store", "The keychain said no."));
    await readStatuses("p");
    expect(calls("project_task_statuses")).toEqual([]);
    expect(projectTasks("p").statuses).toMatchObject({ result: null, error: { message: "The keychain said no." } });
    await readStatuses("p", { asked: true });
    expect(projectTasks("p").statuses.error).toBeNull();
    expect(projectTasks("p").hold).toBeNull();
  });
});
