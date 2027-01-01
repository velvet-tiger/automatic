import { describe, expect, it } from "vitest";
import { sessionFixture } from "../../test/agentMapFixtures";
import { link, sessionLink, task, taskSessions, TRACKER } from "./fixtures";
import { taskGroups, tasksToLink } from "./logic";
import { factsOf, firstMessage, outOfStepNow, outOfStepWords, sameFacts, sessionsWithoutTask, sessionWords } from "./sessionLogic";
import type { OutOfStep, WorkState } from "./types";

const NOW = new Date(2027, 0, 2, 9, 0);
const A1 = task("A-1");
const found = (over: Partial<OutOfStep> = {}): OutOfStep => ({ taskId: "id-A-1", reason: "merged", sessionIds: ["s1"], mergedAt: null, ...over });
const linked = (id: string, over = {}) => sessionFixture(id, "key-a", { taskLink: link("A-1"), ...over });

describe("words", () => {
  it.each([
    [new Date(2027, 0, 2, 0, 5), /^Merged today$/],
    [new Date(2027, 0, 1, 23, 55), /^Merged yesterday$/],
    [new Date(2026, 11, 28, 12), /^Merged on .*28.*2026|^Merged on .*2026.*28/],
  ])("names the day of a merge", (at, words) => {
    expect(outOfStepWords(found({ mergedAt: at.toISOString() }), A1, NOW).short).toMatch(words);
  });

  it("says only Merged when the day is not known", () => {
    for (const mergedAt of [null, "not a date"]) {
      expect(outOfStepWords(found({ mergedAt }), A1, NOW)).toEqual({ short: "Merged", long: "Merged. Linear still says Cooking." });
    }
  });

  it("has words for the other reasons", () => {
    expect(outOfStepWords(found({ reason: "no_session" }), A1).short).toBe("No session");
    expect(outOfStepWords(found({ reason: "session_open" }), task("A-1", "done")).short).toBe("Session still open");
  });

  it("never calls unknown or unread work merged", () => {
    const words = (work: WorkState | null) => sessionWords(linked("s1"), { result: taskSessions({ links: [sessionLink("s1", "A-1", { work })] }) });
    expect(words("merged")).toBe("Working · merged");
    expect(words("unmerged")).toBe("Working · not merged");
    for (const work of ["unknown", null] as const) expect(words(work)).toBe("Working");
  });

  it("puts only the key in the first message", () => {
    expect(firstMessage("SHOP-142")).toBe("Work on SHOP-142. Read the task and its comments first, then make the change and test it.");
  });
});

describe("outOfStepNow", () => {
  const at = (result: OutOfStep, sessions = [linked("s1")], now = A1, agentsOn = true) =>
    outOfStepNow(
      { result: taskSessions({ outOfStep: [result], links: [sessionLink("s1", "A-1")] }), facts: [factsOf(A1)] },
      [now],
      sessions,
      TRACKER,
      agentsOn,
    ).get("id-A-1");

  it("drops a result whose task changed since", () => {
    expect(at(found())).toEqual(found());
    expect(at(found(), undefined, task("A-1", "done"))).toBeUndefined();
  });

  it("drops a merge when the links changed since", () => {
    expect(at(found(), [])).toBeUndefined();
    expect(at(found(), [linked("s1"), linked("s2")])).toBeUndefined();
  });

  it("drops a missing session once there is one, and while agents are off", () => {
    const none = found({ reason: "no_session", sessionIds: [] });
    expect(at(none, [])).toEqual(none);
    expect(at(none, [linked("s2")])).toBeUndefined();
    expect(at(none, [], A1, false)).toBeUndefined();
  });

  it("drops an open session once it is archived or unlinked", () => {
    const open = found({ reason: "session_open", sessionIds: ["s1", "s2"] });
    expect(at(open)?.sessionIds).toEqual(["s1"]);
    expect(at(open, [linked("s1", { archived: true })])).toBeUndefined();
  });
});

it("lists the engine's sessions with no task, without one linked or archived since", () => {
  const sessions = [
    sessionFixture("s1", "key-a"),
    sessionFixture("s2", "key-a", { taskLink: link("A-1") }),
    sessionFixture("s3", "key-a", { archived: true }),
    sessionFixture("run", "key-a"),
  ];
  expect(sessionsWithoutTask({ result: taskSessions({ withoutTask: ["s1", "s2", "s3"] }) }, sessions).map((s) => s.id)).toEqual(["s1"]);
});

it("compares facts in any order", () => {
  const facts = [A1, task("A-2", "done")].map(factsOf);
  expect(sameFacts(facts, [...facts].reverse())).toBe(true);
  expect(sameFacts(facts, [facts[0]!])).toBe(false);
  expect(sameFacts(facts, [facts[0]!, factsOf(task("A-2", "started"))])).toBe(false);
});

it("applies the search to tasks out of step, and the view not", () => {
  const ana = { id: "ana", name: "Ana", is_me: false };
  const tasks = [A1, task("A-2", "done", { assignee: ana, title: "Cart" })];
  const groups = (search: string) => taskGroups(tasks, "mine", search, new Set(["id-A-2"])).map((g) => [g.title, g.tasks.map((t) => t.key)]);
  expect(groups("")).toEqual([["Out of step", ["A-2"]], ["In progress", ["A-1"]]]);
  expect(groups("cart")).toEqual([["Out of step", ["A-2"]]]);
  expect(groups("nothing")).toEqual([]);
});

it("offers open tasks to link to, the user's own first", () => {
  const ana = { id: "ana", name: "Ana", is_me: false };
  const tasks = [task("A-1", "to_do", { assignee: ana, priority: "urgent" }), task("A-2", "started", { priority: "low" }), task("A-3", "done")];
  expect(tasksToLink(tasks, "").map((t) => t.key)).toEqual(["A-2", "A-1"]);
});
