import { describe, it, expect } from "vitest";
import { actionText, orchestratorNeeds, orchestratorSummaryLine, orchestratorsForView, plainText, type OrchestratorSummary } from "./orchestrators";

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
    limits: { maxLiveWorkers: 4, maxStartsPerHour: 6, maxMessagesPerHour: 20 },
    startSession: { allow: false, projects: [] },
    answerQuestion: { allow: true },
    sendMessage: { allow: false },
    actOnUserSessions: { allow: true },
    workerPermissionMode: "ask",
    merge: { allow: false, targets: ["main"] },
    handOffTo: [],
    messageOrchestrators: [],
    runChecksWithoutApproval: { allow: false },
    workersInMainCheckout: { allow: false },
  },
  paused: false,
  createdAt: "t",
  projects: ["a"],
  scopeName: "A",
  workers: { working: 0, waiting: 0, question: 0, held: 0 },
  needsYou: 0,
  approvals: [],
  mcpServers: [],
  scheduleMinutes: null,
  checkCommands: {},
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

describe("orchestratorNeeds", () => {
  it("lists each waiting item with its orchestrator, paused ones marked", () => {
    const approval = { key: "k", summary: "A deploy needs you", detail: null, sessionId: null, since: "t", updatedAt: "t" };
    const needs = orchestratorNeeds([
      { ...base, approvals: [approval] },
      { ...base, id: "p", paused: true, approvals: [approval] },
    ]);
    expect(needs).toEqual([
      { orchestratorId: "o", orchestratorName: "Helper", paused: false, approval },
      { orchestratorId: "p", orchestratorName: "Helper", paused: true, approval },
    ]);
  });
});

describe("plainText", () => {
  it("turns rule paths into words and leaves out hashes and paths", () => {
    expect(plainText("refused by limits.max_live_workers")).toBe("Refused: too many of its sessions are running");
    expect(plainText("Refused by policy rule `merge.allow`: This orchestrator may not merge.")).toBe(
      "Refused (merging is not allowed): This orchestrator may not merge.",
    );
    expect(plainText("Merged into main as 3f9c2a1b0d.")).toBe("Merged into main as .");
    expect(plainText("Could not read /Users/me/.automatic/x.json: denied")).toBe("Could not read denied");
  });
});

describe("actionText", () => {
  it("words an approval from its action", () => {
    expect(actionText({ kind: "runChecks", sessionId: "s" })).toContain("check command");
  });
});
