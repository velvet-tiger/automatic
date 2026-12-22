import { describe, it, expect } from "vitest";
import { invokeMock, resetInvokeMock } from "../test/tauriMock";
import {
  actionText,
  ignoredFoldersText,
  ignoreScopeProjects,
  minutesOfTime,
  ordinalDay,
  orchestratorSummaryLine,
  orchestratorsForView,
  pausedText,
  plainText,
  scheduleDraftFields,
  scheduleFormOf,
  scheduleLabel,
  timeOfDay,
  trustButtonLabel,
  untrustedNotice,
  type OrchestratorSummary,
  type ScheduleForm,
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

  it("leaves out what needs the user when the row shows that count", () => {
    const busy = { ...base, workers: { ...base.workers, working: 3, held: 1 }, needsYou: 2 };
    expect(orchestratorSummaryLine(busy, true)).toBe("3 working, 1 on hold");
    expect(orchestratorSummaryLine({ ...base, needsYou: 2 }, true)).toBe("");
    expect(orchestratorSummaryLine(base, true)).toBe("Watching");
  });

  it("says Paused, Watching or Thinking when there is nothing to count", () => {
    expect(orchestratorSummaryLine({ ...base, paused: true, needsYou: 2 })).toBe("Paused");
    expect(orchestratorSummaryLine(base)).toBe("Watching");
  });
});

describe("scheduleLabel", () => {
  it("says how often an orchestrator wakes", () => {
    expect(scheduleLabel({ scheduleMinutes: 30 }, false)).toBe("Wakes every 30 min");
  });

  it("says a paused orchestrator wakes only once resumed", () => {
    expect(scheduleLabel({ scheduleMinutes: 30 }, true)).toBe("Wakes every 30 min when resumed");
  });

  it("names an hourly, weekly or monthly schedule", () => {
    expect(scheduleLabel({ scheduleMinutes: 60 }, false)).toBe("Wakes every hour");
    expect(scheduleLabel({ scheduleMinutes: 10080 }, false)).toBe("Wakes every week");
    expect(scheduleLabel({ scheduleMinutes: null, scheduleMonthlyDay: 19 }, false)).toBe("Wakes on the 19th of each month");
    expect(scheduleLabel({ scheduleMinutes: null, scheduleMonthlyDay: 21 }, true)).toBe("Wakes on the 21st of each month when resumed");
  });

  it("has no label without a schedule", () => {
    expect(scheduleLabel({ scheduleMinutes: null, scheduleMonthlyDay: null }, false)).toBeNull();
    expect(scheduleLabel({ scheduleMinutes: 1440 }, false)).toBe("Wakes every day");
    expect(scheduleLabel({ scheduleMinutes: null, scheduleTime: 540 }, false)).toBe("Wakes every day at 09:00");
    expect(scheduleLabel({ scheduleMinutes: null, scheduleWeekday: 0 }, false)).toBe("Wakes every Monday");
    expect(scheduleLabel({ scheduleMinutes: null, scheduleWeekday: 6, scheduleTime: 1110 }, true)).toBe("Wakes every Sunday at 18:30 when resumed");
    expect(scheduleLabel({ scheduleMinutes: null, scheduleMonthlyDay: 1, scheduleTime: 0 }, false)).toBe("Wakes on the 1st of each month at 00:00");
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

describe("schedule form", () => {
  // 3 December 2026 is a Thursday: weekday 3.
  const today = new Date(2026, 11, 3);
  const none = { scheduleMinutes: null, scheduleMonthlyDay: null, scheduleWeekday: null, scheduleTime: null };
  const form = (over: Partial<ScheduleForm>): ScheduleForm => ({ unit: "minutes", minutes: 15, monthlyDay: 3, weekday: 3, time: "", ...over });

  it("reads a saved schedule into the form's unit", () => {
    expect(scheduleFormOf({ ...none, scheduleMinutes: 45 }, today)).toEqual(form({ minutes: 45 }));
    expect(scheduleFormOf({ ...none, scheduleMinutes: 60 }, today)?.unit).toBe("hour");
    expect(scheduleFormOf({ ...none, scheduleMinutes: 1440 }, today)?.unit).toBe("day");
    expect(scheduleFormOf({ ...none, scheduleTime: 540 }, today)).toEqual(form({ unit: "day", minutes: 30, time: "09:00" }));
    expect(scheduleFormOf({ ...none, scheduleMinutes: 10080 }, today)).toEqual(form({ unit: "week", minutes: 30 }));
    expect(scheduleFormOf({ ...none, scheduleWeekday: 0, scheduleTime: 545 }, today)).toEqual(
      form({ unit: "week", minutes: 30, weekday: 0, time: "09:05" }),
    );
    expect(scheduleFormOf({ ...none, scheduleMonthlyDay: 19 }, today)).toEqual(form({ unit: "month", minutes: 30, monthlyDay: 19 }));
    expect(scheduleFormOf(none, today)).toBeNull();
  });

  it("sends the fields for the form's schedule, and none for no schedule", () => {
    expect(scheduleDraftFields(null)).toEqual(none);
    expect(scheduleDraftFields(form({}))).toEqual({ ...none, scheduleMinutes: 15 });
    expect(scheduleDraftFields(form({ unit: "hour", time: "09:00" }))).toEqual({ ...none, scheduleMinutes: 60 });
    expect(scheduleDraftFields(form({ unit: "day" }))).toEqual({ ...none, scheduleMinutes: 1440 });
    expect(scheduleDraftFields(form({ unit: "day", time: "18:30" }))).toEqual({ ...none, scheduleTime: 1110 });
    expect(scheduleDraftFields(form({ unit: "week", weekday: 4 }))).toEqual({ ...none, scheduleWeekday: 4 });
    expect(scheduleDraftFields(form({ unit: "week", weekday: 0, time: "00:00" }))).toEqual({ ...none, scheduleWeekday: 0, scheduleTime: 0 });
    expect(scheduleDraftFields(form({ unit: "month", monthlyDay: 19, time: "23:59" }))).toEqual({ ...none, scheduleMonthlyDay: 19, scheduleTime: 1439 });
  });

  it("keeps each saved schedule when it is read and sent again", () => {
    const saved = [
      { ...none, scheduleMinutes: 30 },
      { ...none, scheduleMinutes: 60 },
      { ...none, scheduleMinutes: 1440 },
      { ...none, scheduleTime: 540 },
      { ...none, scheduleWeekday: 6 },
      { ...none, scheduleWeekday: 2, scheduleTime: 75 },
      { ...none, scheduleMonthlyDay: 31 },
      { ...none, scheduleMonthlyDay: 1, scheduleTime: 600 },
    ];
    for (const fields of saved) {
      expect(scheduleDraftFields(scheduleFormOf(fields, today))).toEqual(fields);
    }
  });

  it("reads an HH:MM time and refuses a malformed one", () => {
    expect(minutesOfTime("09:05")).toBe(545);
    expect(timeOfDay(545)).toBe("09:05");
    for (const bad of ["", "9:05", "24:00", "12:60", "noon"]) expect(minutesOfTime(bad)).toBeNull();
  });
});

describe("ordinalDay", () => {
  it("adds the suffix, including for the teens", () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 31].map(ordinalDay)).toEqual([
      "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "31st",
    ]);
  });
});
