import { describe, expect, it } from "vitest";
import {
  NEW_QUEUE,
  cleanSettings,
  deleteQueueText,
  isQueueInUse,
  queueFacts,
  queuePlaceLabel,
  settingsProblem,
  withAlone,
  withHeavy,
  type QueueSettings,
} from "./queues";
import { queueFixture, requestFixture } from "../test/queueFixtures";

const READY: QueueSettings = { ...NEW_QUEUE, name: "Builds", useFor: "Full builds" };

describe("queue settings", () => {
  it("allows Runs alone only with Heavy work, and fixes the count to 1", () => {
    const three = { ...READY, maxRunning: 3 };
    expect(withAlone(three, true)).toEqual(three);
    const alone = withAlone(withHeavy(three, true), true);
    expect(alone).toMatchObject({ heavy: true, alone: true, maxRunning: 1 });
    expect(withHeavy(alone, false)).toMatchObject({ heavy: false, alone: false });
    expect(withAlone(alone, false)).toMatchObject({ heavy: true, alone: false });
  });

  it("says what is missing, and accepts settings that are complete", () => {
    expect(settingsProblem(READY, ["Tests"])).toBeNull();
    expect(settingsProblem({ ...READY, name: "  " }, [])).toBe("Give the queue a name.");
    expect(settingsProblem({ ...READY, name: " builds " }, ["Builds"])).toBe("There is already a queue named builds.");
    expect(settingsProblem({ ...READY, useFor: " " }, [])).toBe("Say when agents should use the queue.");
    expect(settingsProblem({ ...READY, scope: { kind: "many", projects: [], groups: [] } }, [])).toContain("at least one project or group");
    expect(settingsProblem({ ...READY, scope: { kind: "many", projects: [], groups: ["Core"] } }, [])).toBeNull();
  });

  it("saves the name on one line, without spaces around the texts", () => {
    expect(cleanSettings({ ...READY, name: " Tests \n and  builds ", useFor: " Suites. \n" })).toMatchObject({ name: "Tests and builds", useFor: "Suites." });
  });
});

describe("queue words", () => {
  it("names a place in the queue", () => {
    expect([1, 2, 10, 11, null].map((place) => queuePlaceLabel("Builds", place))).toEqual([
      "First in Builds",
      "Second in Builds",
      "Tenth in Builds",
      "Number 11 in Builds",
      "Waiting in Builds",
    ]);
  });

  it("lists the rules that are on", () => {
    expect(queueFacts(queueFixture("q"))).toBe("All projects");
    expect(queueFacts(queueFixture("q", { settings: { ...READY, heavy: true, alone: true } }))).toBe("All projects · Heavy work · Runs alone");
  });

  it("says what deleting a queue in use does", () => {
    expect(isQueueInUse(queueFixture("q"))).toBe(false);
    const inUse = queueFixture("q", { running: [requestFixture("a")], waiting: [requestFixture("b"), requestFixture("c")] });
    expect(isQueueInUse(inUse)).toBe(true);
    expect(deleteQueueText(inUse)).toBe(
      "1 session has a turn now. Deleting the queue does not stop its run, which keeps its slot until it ends. 2 sessions wait. Automatic tells them that the queue is gone.",
    );
  });
});
