import { describe, it, expect } from "vitest";
import { orchestratorSummaryLine, orchestratorsForView, type OrchestratorSummary } from "./orchestrators";

const base = {
  id: "o",
  name: "Helper",
  scope: { kind: "project", key: "a" },
  playbook: "p",
  preset: "triage",
  agent: "claude",
  model: null,
  effort: null,
  policy: {
    limits: { maxLiveWorkers: 4, maxStartsPerHour: 6 },
    startSession: { allow: false, projects: [] },
    answerQuestion: { allow: true },
  },
  paused: false,
  createdAt: "t",
  projects: ["a"],
  scopeName: "A",
  workers: { working: 0, waiting: 0, question: 0, held: 0 },
  needsYou: 0,
  run: null,
} satisfies OrchestratorSummary;

describe("orchestratorSummaryLine", () => {
  it("counts the work and what needs the user", () => {
    expect(orchestratorSummaryLine({ ...base, workers: { ...base.workers, working: 3 }, needsYou: 1 })).toBe(
      "3 working, 1 needs you",
    );
    expect(orchestratorSummaryLine({ ...base, workers: { ...base.workers, question: 2, held: 1 } })).toBe(
      "2 asking, 1 on hold",
    );
  });

  it("says Paused, Watching or Thinking when there is nothing to count", () => {
    expect(orchestratorSummaryLine({ ...base, paused: true, needsYou: 2 })).toBe("Paused");
    expect(orchestratorSummaryLine(base)).toBe("Watching");
  });
});

describe("orchestratorsForView", () => {
  const list: OrchestratorSummary[] = [base, { ...base, id: "g", projects: ["a", "b"] }, { ...base, id: "c", projects: ["c"] }];

  it("filters by the open project, then by a group's projects", () => {
    expect(orchestratorsForView(list, "b", null).map((o) => o.id)).toEqual(["g"]);
    expect(orchestratorsForView(list, null, new Set(["c"])).map((o) => o.id)).toEqual(["c"]);
    expect(orchestratorsForView(list, null, null)).toHaveLength(3);
  });
});
