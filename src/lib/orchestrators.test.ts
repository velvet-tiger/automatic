import { describe, it, expect } from "vitest";
import { invokeMock, resetInvokeMock } from "../test/tauriMock";
import {
  actionText,
  ignoredFoldersText,
  ignoreScopeProjects,
  orchestratorSummaryLine,
  orchestratorsForView,
  pausedText,
  plainText,
  scheduleLabel,
  trustButtonLabel,
  untrustedNotice,
  type OrchestratorSummary,
} from "./orchestrators";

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
    limits: { maxLiveWorkers: 4, maxMessagesPerHour: 20, stallMinutes: 30 },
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

describe("scheduleLabel", () => {
  it("says how often an orchestrator wakes", () => {
    expect(scheduleLabel(30, false)).toBe("Wakes every 30 min");
  });

  it("says a paused orchestrator wakes only once resumed", () => {
    expect(scheduleLabel(30, true)).toBe("Wakes every 30 min when resumed");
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

describe("plainText", () => {
  it("drops format characters and turns line breaks into spaces", () => {
    expect(plainText("merge‮eurt")).toBe("mergeeurt");
    expect(plainText("ok​now")).toBe("oknow");
    expect(plainText("first\n- forged (by the user): x")).toBe("first - forged (by the user): x");
    expect(plainText("a b c\rd")).toBe("a b c d");
  });

  it("turns rule paths into words and leaves out hashes and paths", () => {
    expect(plainText("refused by limits.max_live_workers")).toBe("Refused: too many of its sessions are working");
    expect(
      plainText("refused by limits.max_live_workers: Its sessions hold 4/4 slots: fc80a149 [VEL-674] working. Idle sessions hold none."),
    ).toBe("Refused: too many of its sessions are working");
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

describe("pausedText", () => {
  it("says the user paused it and since when, or only who for an older pause", () => {
    const at = "2026-12-14T09:05:00Z";
    const when = new Date(at).toLocaleString(undefined, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
    expect(pausedText(at)).toBe(`Paused by you since ${when}`);
    expect(pausedText(null)).toBe("Paused by you");
    expect(pausedText(undefined)).toBe("Paused by you");
    expect(pausedText("not a time")).toBe("Paused by you");
  });
});

describe("untrusted scope projects", () => {
  it("says how many projects wait for trust", () => {
    expect(untrustedNotice(1)).toBe("Workers cannot start in 1 project until you trust its folder.");
    expect(untrustedNotice(3)).toBe("Workers cannot start in 3 projects until you trust their folders.");
  });

  it("names the button Trust all only when every project is chosen", () => {
    expect(trustButtonLabel(2, 2)).toBe("Trust all");
    expect(trustButtonLabel(1, 2)).toBe("Trust 1 project");
    expect(trustButtonLabel(2, 3)).toBe("Trust 2 projects");
  });

  it("counts ignored folders in words for the header line", () => {
    expect(ignoredFoldersText(1)).toBe("1 ignored folder");
    expect(ignoredFoldersText(2)).toBe("2 ignored folders");
  });

  it("sends the ignore or stop-ignore request for the orchestrator's keys", async () => {
    resetInvokeMock();
    await ignoreScopeProjects("o1", ["kelpie", "portly"], true);
    expect(invokeMock).toHaveBeenCalledWith("orchestrator_ignore_projects", {
      id: "o1",
      projects: ["kelpie", "portly"],
      ignored: true,
    });
    await ignoreScopeProjects("o1", ["kelpie"], false);
    expect(invokeMock).toHaveBeenLastCalledWith("orchestrator_ignore_projects", {
      id: "o1",
      projects: ["kelpie"],
      ignored: false,
    });
  });
});
