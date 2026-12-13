import { describe, it, expect } from "vitest";
import {
  activityKind,
  clockLabel,
  decisionText,
  foldRepeats,
  groupRuns,
  isLiveWork,
  noteChanges,
  noteTitle,
  summaryText,
  targetLabel,
} from "./orchestratorActivity";
import type { Decision, WorkItem } from "./orchestrators";

function d(at: string, tool: string, outcome: string, target: string | null = null, reason = "r"): Decision {
  return { at: `2026-12-13T${at}:00Z`, tool, target, reason, outcome };
}

const work: WorkItem[] = [
  {
    sessionId: "11111111-aaaa",
    project: "key-app",
    externalRef: "VEL-671",
    title: "Lift the TypeScript pin",
    stage: "review",
    startedAt: "2026-12-13T04:00:00Z",
    updatedAt: "2026-12-13T04:35:00Z",
  },
  {
    sessionId: "22222222-bbbb",
    project: "key-app",
    externalRef: null,
    title: "Tidy the README",
    stage: "working",
    startedAt: "2026-12-13T04:00:00Z",
    updatedAt: "2026-12-13T04:35:00Z",
  },
];
const projectName = (key: string) => (key === "key-app" ? "automatic-app" : key);

describe("decisionText", () => {
  it("words unknown tools as they are, and names orch_resolve", () => {
    expect(decisionText({ at: "t", tool: "orch_future", target: null, reason: "r", outcome: "o" })).toBe("orch_future: r");
    expect(decisionText({ at: "t", tool: "orch_resolve", target: "deploy", reason: "done", outcome: "resolved" })).toBe(
      "Cleared a question: done",
    );
  });

  it("leaves hashes and paths out of the reason", () => {
    expect(decisionText(d("04:00", "orch_answer", "answered", "s1", "merged abc1234 in /tmp/x"))).toBe(
      "Answered a question: merged in",
    );
  });
});

describe("noteTitle", () => {
  it("turns a key into a title", () => {
    expect(noteTitle("merge-pipeline")).toBe("Merge pipeline");
    expect(noteTitle("worker_limit")).toBe("Worker limit");
    expect(noteTitle("db")).toBe("Db");
  });

  it("keeps a task ref prefix as a ref", () => {
    expect(noteTitle("vel-658-decision")).toBe("VEL-658 decision");
    expect(noteTitle("vel-658")).toBe("VEL-658");
  });
});

describe("noteChanges", () => {
  it("lists the note's own changes, newest first", () => {
    const decisions = [
      d("04:00", "orch_note", "noted", "plan", "first"),
      d("04:01", "orch_note", "noted", "other", "elsewhere"),
      d("04:02", "orch_merge", "merged", "plan"),
      d("04:03", "orch_note", "removed", "plan", "second"),
    ];
    expect(noteChanges(decisions, "plan").map((c) => c.reason)).toEqual(["second", "first"]);
    expect(noteChanges(decisions, "missing")).toEqual([]);
  });
});

describe("activityKind", () => {
  it("sorts decisions by what they mean to the user", () => {
    expect(activityKind(d("04:00", "orch_merge", "refused by merge.when.checks"))).toBe("refused");
    expect(activityKind(d("04:00", "orch_merge", "refused: conflicts"))).toBe("refused");
    expect(activityKind(d("04:00", "orch_escalate", "escalated"))).toBe("asked");
    expect(activityKind(d("04:00", "orch_run_checks", "asked the user to approve"))).toBe("asked");
    expect(activityKind(d("04:00", "orch_start_session", "started"))).toBe("done");
    expect(activityKind(d("04:00", "orch_merge", "Merged VEL-671 into main"))).toBe("done");
    expect(activityKind(d("04:00", "orch_archive", "archived"))).toBe("done");
    expect(activityKind(d("04:00", "orch_run_checks", "passed"))).toBe("done");
    expect(activityKind(d("04:00", "orch_run_checks", "failed"))).toBe("other");
    expect(activityKind(d("04:00", "orch_start_session", "failed: no worktree"))).toBe("other");
    expect(activityKind(d("04:00", "orch_note", "noted"))).toBe("note");
    expect(activityKind(d("04:00", "orch_send", "sent"))).toBe("other");
    for (const tool of ["run", "pause", "resume", "engine"]) {
      expect(activityKind(d("04:00", tool, "started a run"))).toBe("routine");
    }
  });
});

describe("targetLabel", () => {
  it("names sessions by task ref and title, never by id", () => {
    expect(targetLabel(d("04:00", "orch_merge", "merged", "11111111-aaaa"), work, projectName)).toBe(
      "VEL-671 Lift the TypeScript pin",
    );
    expect(targetLabel(d("04:00", "orch_send", "sent", "22222222-bbbb"), work, projectName)).toBe("Tidy the README");
    expect(targetLabel(d("04:00", "orch_answer", "answered", "11111111-aaaa req-1"), work, projectName)).toBe(
      "VEL-671 Lift the TypeScript pin",
    );
  });

  it("names projects, notes and free text", () => {
    expect(targetLabel(d("04:00", "orch_start_session", "refused by limits.max_live_workers", "key-app"), work, projectName)).toBe(
      "automatic-app",
    );
    expect(targetLabel(d("04:00", "orch_note", "noted", "merge-pipeline"), work, projectName)).toBe("Merge pipeline");
    expect(targetLabel(d("04:00", "orch_escalate", "escalated", "Set a check command"), work, projectName)).toBe(
      "Set a check command",
    );
  });

  it("has no label for runs or a missing target", () => {
    expect(targetLabel(d("04:00", "run", "started a run", "run-12"), work, projectName)).toBeNull();
    expect(targetLabel(d("04:00", "orch_send", "sent", null), work, projectName)).toBeNull();
  });
});

describe("groupRuns", () => {
  it("groups by run, newest first, with what lies between runs", () => {
    const groups = groupRuns([
      d("03:50", "orch_note", "noted", "plan"),
      d("04:00", "run", "started a run", "run-1"),
      d("04:01", "orch_merge", "refused by merge.when.checks", "s1"),
      d("04:02", "orch_escalate", "escalated", "Set checks"),
      d("04:10", "run", "ended the run; the next event starts a fresh one", "run-1"),
      d("04:20", "pause", "paused; held 2 worker(s)"),
      d("04:30", "run", "started a run", "run-2"),
      d("04:31", "orch_start_session", "started", "s2"),
    ]);
    expect(groups.map((g) => g.runId)).toEqual(["run-2", null, "run-1", null]);
    const [live, between, ended, first] = groups;
    expect(live.live).toBe(true);
    expect(live.end).toBeNull();
    expect(live.entries.map((e) => e.tool)).toEqual(["orch_start_session", "run"]);
    expect(live.summary).toEqual({ actions: 1, refused: 0, asked: 0 });
    expect(between.entries.map((e) => e.tool)).toEqual(["pause"]);
    expect(between.live).toBe(false);
    expect(ended.start).toBe("2026-12-13T04:00:00Z");
    expect(ended.end).toBe("2026-12-13T04:10:00Z");
    expect(ended.live).toBe(false);
    expect(ended.entries.map((e) => e.tool)).toEqual(["run", "orch_escalate", "orch_merge", "run"]);
    expect(ended.summary).toEqual({ actions: 2, refused: 1, asked: 1 });
    expect(first.entries.map((e) => e.tool)).toEqual(["orch_note"]);
  });

  it("gives entries before an end with no start to that run", () => {
    const groups = groupRuns([
      d("04:01", "orch_send", "sent", "s1"),
      d("04:10", "run", "ended the run", "run-1"),
    ]);
    expect(groups).toHaveLength(1);
    expect(groups[0].runId).toBe("run-1");
    expect(groups[0].end).toBe("2026-12-13T04:10:00Z");
    expect(groups[0].entries).toHaveLength(2);
  });

  it("does not call a run live when a newer one started without its end", () => {
    const groups = groupRuns([
      d("04:00", "run", "started a run", "run-1"),
      d("04:05", "run", "started a run", "run-2"),
    ]);
    expect(groups.map((g) => [g.runId, g.live])).toEqual([
      ["run-2", true],
      ["run-1", false],
    ]);
  });

  it("returns nothing for no decisions", () => {
    expect(groupRuns([])).toEqual([]);
  });
});

describe("foldRepeats", () => {
  it("folds neighbouring repeats within a minute", () => {
    const a = d("04:35", "orch_merge", "refused by merge.when.checks", "s1", "first");
    const b = { ...d("04:35", "orch_merge", "refused by merge.when.checks", "s2", "second"), at: "2026-12-13T04:35:30Z" };
    const c = d("04:34", "orch_note", "noted", "plan");
    const rows = foldRepeats([a, b, c]);
    expect(rows.map((r) => r.entries.length)).toEqual([2, 1]);
    expect(rows[0].entries.map((e) => e.reason)).toEqual(["first", "second"]);
  });

  it("keeps repeats apart when the outcome differs or the gap is long", () => {
    expect(
      foldRepeats([
        d("04:35", "orch_merge", "refused by merge.when.checks"),
        d("04:35", "orch_merge", "refused by merge.when.review"),
      ]),
    ).toHaveLength(2);
    expect(foldRepeats([d("04:35", "orch_note", "noted"), d("04:30", "orch_note", "noted")])).toHaveLength(2);
  });
});

describe("clockLabel", () => {
  it("shows a time for today and adds the date for older entries", () => {
    const now = new Date("2026-12-13T12:00:00");
    expect(clockLabel("2026-12-13T04:35:00", now)).not.toMatch(/Dec/);
    expect(clockLabel("2026-12-11T04:35:00", now)).toMatch(/11/);
    expect(clockLabel("not a date", now)).toBe("");
  });
});

describe("summaryText", () => {
  it("counts actions and leaves out zero counts", () => {
    expect(summaryText({ actions: 8, refused: 4, asked: 2 })).toBe("8 actions, 4 refused, 2 asked you");
    expect(summaryText({ actions: 1, refused: 0, asked: 0 })).toBe("1 action");
  });
});

describe("isLiveWork", () => {
  it("counts every stage but ended and merged as live", () => {
    expect(work.every(isLiveWork)).toBe(true);
    expect(isLiveWork({ ...work[0], stage: "ended" })).toBe(false);
    expect(isLiveWork({ ...work[0], stage: "done" })).toBe(false);
  });
});
