import { describe, expect, it } from "vitest";
import { comment, detailOf, task, taskList } from "./fixtures";
import { commentThreads, moreTasksNotices, newestTask, nextSort, nextStep, sortTasks, taskGroups, type TaskColumn } from "./logic";
import type { Task } from "./types";

const keys = (tasks: readonly Task[]) => tasks.map((t) => t.key);
const other = { id: "ana", name: "Ana", is_me: false };

describe("taskGroups", () => {
  const all = [
    task("A-1", "backlog"),
    task("A-2", "to_do", { assignee: other }),
    task("A-3", "started", { cycle: null }),
    task("A-4", "started", { priority: "urgent", cycle: { id: "c9", name: "Old", number: 9, is_current: false } }),
    task("A-5", "done"),
    task("A-6", "canceled", { assignee: null }),
  ];
  const shown = (view: "mine" | "cycle" | "open", search = "") =>
    taskGroups(all, view, search).map((group) => [group.title, keys(group.tasks)]);

  it("groups by the kind of status, whatever its name says, highest priority first", () => {
    expect(shown("open")).toEqual([
      ["In progress", ["A-4", "A-3"]],
      ["Up next", ["A-2"]],
      ["Backlog", ["A-1"]],
    ]);
  });

  it("filters to my tasks and to the current cycle, open ones only", () => {
    expect(shown("mine")).toEqual([
      ["In progress", ["A-4", "A-3"]],
      ["Backlog", ["A-1"]],
    ]);
    expect(shown("cycle")).toEqual([
      ["Up next", ["A-2"]],
      ["Backlog", ["A-1"]],
    ]);
  });

  it("finds by key and title inside the view, and finished tasks too", () => {
    expect(shown("open", " a-5 ")).toEqual([["Done", ["A-5"]]]);
    expect(shown("open", "title OF a-6")).toEqual([["Canceled", ["A-6"]]]);
    expect(shown("mine", "a-6")).toEqual([]);
    expect(shown("mine", "a-2")).toEqual([]);
  });
});

describe("moreTasksNotices", () => {
  it("counts the tasks that were read, whatever the caps are", () => {
    const list = taskList([task("A-1"), task("A-2"), task("A-3"), task("A-4", "done")], { more_open: true, more_closed: true });
    expect(moreTasksNotices(list, "")).toEqual(["Linear has more open tasks than the 3 read here, so some may be missing."]);
    expect(moreTasksNotices(list, "x")[1]).toBe("Only the 1 most recently updated finished tasks are searched.");
    expect(moreTasksNotices(taskList([]), "x")).toEqual([]);
  });
});

describe("sorting", () => {
  const low = task("SHOP-10", "started", { title: "beta", priority: "low", assignee: null, cycle: null });
  const high = task("SHOP-9", "started", { title: "Alpha", priority: "high" });
  const named = { ...low, status: { ...low.status, name: "Zed" } };

  it.each<TaskColumn>(["key", "title", "status", "priority", "assignee", "cycle"])("sorts by %s, both ways", (by) => {
    expect(keys(sortTasks([named, high], { by, down: false }))).toEqual(["SHOP-9", "SHOP-10"]);
    expect(keys(sortTasks([high, named], { by, down: true }))).toEqual(["SHOP-10", "SHOP-9"]);
  });

  it("goes up, down, then back to the first order", () => {
    const up = nextSort(null, "key");
    const down = nextSort(up, "key");
    expect([up, down, nextSort(down, "key")]).toEqual([{ by: "key", down: false }, { by: "key", down: true }, null]);
    expect(nextSort(down, "title")).toEqual({ by: "title", down: false });
  });
});

describe("the detail", () => {
  it("shows the newer of the row and the detail", () => {
    const row = task("A-1", "done");
    const old = detailOf(task("A-1"), { fetched_at: "2026-12-30T01:00:00Z" });
    expect(newestTask(row, taskList([row], { fetched_at: "2026-12-30T01:01:00Z" }), old)).toBe(row);
    expect(newestTask(row, taskList([row], { fetched_at: "2026-12-30T00:59:00Z" }), old)).toBe(old.task);
  });

  it("puts replies after their comment, and keeps one whose parent was not read", () => {
    const threads = commentThreads([comment("c1"), comment("lost", { parent_id: "gone" }), comment("r1", { parent_id: "c1" })]);
    expect(threads.map((t) => [t.comment.id, t.replies.map((r) => r.id)])).toEqual([["c1", ["r1"]], ["lost", []]]);
  });
});

describe("nextStep", () => {
  it("leads key problems to Integrations and choices to the settings", () => {
    for (const kind of ["key_refused", "no_access", "account_damaged"] as const) {
      expect(nextStep(kind, true)?.step).toBe("integrations");
    }
    expect(nextStep("account_missing", false)?.step).toBe("integrations");
    expect(nextStep("account_missing", true)).toEqual({ step: "settings", label: "Choose account" });
    expect(nextStep("source_missing", false)).toEqual({ step: "settings", label: "Choose project" });
    expect(nextStep("rate_limited", true)).toBeNull();
    for (const kind of ["secret_store", "unreachable", "timed_out", "bad_reply", "failed", "not_found"] as const) {
      expect(nextStep(kind, true)?.step).toBe("retry");
    }
  });
});
