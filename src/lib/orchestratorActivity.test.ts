import { describe, it, expect } from "vitest";
import {
  actionLabel,
  activityKind,
  clockLabel,
  decisionLabel,
  foldRepeats,
  groupRuns,
  isLiveWork,
  noteMatches,
  outcomeText,
  refusalDetail,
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

describe("decisionLabel", () => {
  it("words unknown tools as they are, and names orch_resolve", () => {
    expect(decisionLabel(d("04:00", "orch_future", "o"))).toBe("orch_future");
    expect(decisionLabel(d("04:00", "orch_resolve", "resolved"))).toBe("Cleared a question");
    expect(decisionLabel(d("04:00", "orch_end_run", "asked to end the run"))).toBe("Ended its run");
  });
});

describe("orchestrator messages", () => {
  it("names a sent, received and refused message", () => {
    expect(actionLabel(d("04:00", "orch_message", "sent", "o-2"))).toBe("Sent a message to an orchestrator");
    expect(actionLabel(d("04:00", "message_received", "received", "o-1", "From Dispatcher"))).toBe("Got a message from an orchestrator");
    expect(outcomeText(d("04:00", "message_received", "received"))).toBe("Received");
    expect(actionLabel(d("04:00", "orch_message", "refused by recipient.paused"))).toBe("Tried to message an orchestrator");
  });

  it("names a message from a session, and one that did not arrive", () => {
    expect(actionLabel(d("04:00", "session_message_received", "received", "s-1", "From the session Checkout"))).toBe(
      "Got a message from a session",
    );
    expect(outcomeText(d("04:00", "session_message_received", "received"))).toBe("Received");
    expect(actionLabel(d("04:00", "session_message_received", "failed: stopped"))).toBe("A message from a session did not arrive");
    expect(actionLabel(d("04:00", "message_received", "failed: stopped"))).toBe("A message from an orchestrator did not arrive");
  });
});

describe("actionLabel", () => {
  it("says what a refused or failed decision tried to do", () => {
    expect(actionLabel(d("04:00", "orch_merge", "refused by merge.when.checks"))).toBe("Tried to merge");
    expect(actionLabel(d("04:00", "orch_start_session", "refused by limits.max_live_workers"))).toBe("Tried to start a session");
    expect(actionLabel(d("04:00", "orch_send", "failed: gone"))).toBe("Tried to send a message");
    expect(actionLabel(d("04:00", "orch_future", "refused by x"))).toBe("Tried: orch_future");
    expect(actionLabel(d("04:00", "orch_restart_review", "started"))).toBe("Restarted a review");
    expect(activityKind(d("04:00", "orch_restart_review", "started"))).toBe("done");
    const full = "refused by limits.max_live_workers: Its sessions hold 4/4 slots: fc80a149 working. Idle sessions hold none.";
    expect(actionLabel(d("04:00", "orch_restart_review", full))).toBe("Tried to restart a review");
    expect(outcomeText(d("04:00", "orch_restart_review", full))).toBe("Refused: too many of its sessions are working");
    expect(actionLabel(d("04:00", "run", "failed to start: no agent"))).toBe("Could not start a run");
  });

  it("names what succeeded, and run starts and ends", () => {
    expect(actionLabel(d("04:00", "orch_merge", "Merged into main"))).toBe("Merged");
    expect(actionLabel(d("04:00", "run", "started a run", "run-1"))).toBe("Started a run");
    expect(actionLabel(d("04:00", "run", "ended the run; the next event starts a fresh one", "run-1"))).toBe("Ended the run");
    expect(actionLabel(d("04:00", "orch_run_checks", "asked the user to approve"))).toBe("Asked to run checks");
  });
});

describe("refusalDetail", () => {
  it("gives a refusal's message, holders included, and nothing for other outcomes", () => {
    const full = "refused by limits.max_live_workers: Its sessions hold 2/2 slots: fc80a149 [VEL-674] working, 1b2c3d4e working.";
    expect(refusalDetail(d("04:00", "orch_start_session", full))).toBe("Its sessions hold 2/2 slots: fc80a149 [VEL-674] working, 1b2c3d4e working.");
    expect(refusalDetail(d("04:00", "orch_merge", "refused by merge.when.checks"))).toBeNull();
    expect(refusalDetail(d("04:00", "orch_merge", "Merged into main"))).toBeNull();
    expect(refusalDetail(d("04:00", "orch_send", "refused by send_message: a\u202Eb\nc"))).toBe("ab c");
  });
});

describe("outcomeText", () => {
  it("puts outcomes in plain words", () => {
    expect(outcomeText(d("04:00", "orch_merge", "refused by merge.when.checks"))).toBe("Refused: checks have not passed");
    expect(outcomeText(d("04:00", "orch_escalate", "escalated"))).toBe("Asked you");
    expect(outcomeText(d("04:00", "orch_note", "noted"))).toBe("Noted");
    expect(outcomeText(d("04:00", "orch_run_checks", "asked the user to approve"))).toBe("Waiting on you");
    expect(outcomeText(d("04:00", "pause", "paused; held 2 worker(s)"))).toBe("Paused, held 2");
    expect(outcomeText(d("04:00", "pause", "paused; held 0 worker(s)"))).toBe("Paused");
    expect(outcomeText(d("04:00", "pause", "paused; held 1 worker(s); ended 2 worker(s) the user paused"))).toBe("Paused, held 1, ended 2 you paused");
    expect(outcomeText(d("04:00", "run", "ended the run; the next event starts a fresh one"))).toBe("Ended");
    expect(outcomeText(d("04:00", "run", "failed to start: no agent"))).toBe("Could not start");
    expect(outcomeText(d("04:00", "engine", "set aside: the work changed during the review"))).toBe("Waiting on you");
    expect(outcomeText(d("04:00", "orch_hold", "Put on hold."))).toBe("Put on hold.");
    expect(outcomeText(d("04:00", "orch_merge", "refused: conflicts"))).toBe("Refused: conflicts");
  });
});

describe("noteMatches", () => {
  it("matches the title or the text, ignoring case", () => {
    expect(noteMatches("vel-658-decision", "text", "VEL-658")).toBe(true);
    expect(noteMatches("plan", "Merge after review", "merge")).toBe(true);
    expect(noteMatches("plan", "text", "nothing")).toBe(false);
    expect(noteMatches("plan", "text", "  ")).toBe(true);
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

describe("activityKind", () => {
  it("sorts decisions by what they mean to the user", () => {
    expect(activityKind(d("04:00", "orch_merge", "refused by merge.when.checks"))).toBe("refused");
    expect(activityKind(d("04:00", "orch_merge", "refused: conflicts"))).toBe("refused");
    expect(activityKind(d("04:00", "orch_escalate", "escalated"))).toBe("asked");
    expect(activityKind(d("04:00", "orch_end_run", "asked to end the run"))).toBe("routine");
    expect(activityKind(d("04:00", "orch_end_run", "refused: 2 worker(s) not archived"))).toBe("refused");
    expect(activityKind(d("04:00", "orch_run_checks", "asked the user to approve"))).toBe("asked");
    expect(activityKind(d("04:00", "orch_start_session", "started"))).toBe("done");
    expect(activityKind(d("04:00", "orch_merge", "Merged VEL-671 into main"))).toBe("done");
    expect(activityKind(d("04:00", "orch_archive", "archived"))).toBe("done");
    expect(activityKind(d("04:00", "orch_run_checks", "passed"))).toBe("done");
    expect(activityKind(d("04:00", "orch_run_checks", "failed"))).toBe("other");
    expect(activityKind(d("04:00", "orch_run_checks", "failed: no command"))).toBe("failed");
    expect(activityKind(d("04:00", "orch_start_session", "failed: no worktree"))).toBe("failed");
    expect(activityKind(d("04:00", "orch_note", "noted"))).toBe("note");
    expect(activityKind(d("04:00", "user_note", "noted"))).toBe("note");
    expect(activityKind(d("04:00", "user_note", "removed"))).toBe("note");
    expect(activityKind(d("04:00", "orch_send", "sent"))).toBe("other");
    expect(activityKind(d("04:00", "run", "started a run", "run-1"))).toBe("routine");
    expect(activityKind(d("04:00", "run", "ended the run; the next event starts a fresh one", "run-1"))).toBe("routine");
    expect(activityKind(d("04:00", "pause", "paused; held 0 worker(s)"))).toBe("routine");
    expect(activityKind(d("04:00", "resume", "resumed"))).toBe("routine");
    expect(activityKind(d("04:00", "run", "failed to start: no agent"))).toBe("failed");
  });

  it("shows engine notes that wait on the user as asked", () => {
    expect(activityKind(d("04:00", "engine", "no verdict line", "s1"))).toBe("asked");
    expect(activityKind(d("04:00", "engine", "set aside: the work changed during the review", "s1"))).toBe("asked");
    expect(activityKind(d("04:00", "engine", "not recorded: the work is no longer ready", "s1"))).toBe("asked");
    expect(activityKind(d("04:00", "engine", "ignored: Automatic did not start this review for that work", "s1"))).toBe("other");
  });
});

describe("groupRuns and user edits", () => {
  it("shows a note the user changed in a between-runs group, outside the open run's entries and count", () => {
    const [between, live] = groupRuns(
      [
        d("04:00", "run", "started a run", "run-1"),
        d("04:01", "user_note", "noted", "merge-pipeline"),
        d("04:02", "orch_start_session", "started", "s2"),
      ],
      true,
    );
    expect(between.runId).toBeNull();
    expect(between.entries.map((e) => e.tool)).toEqual(["user_note"]);
    expect(between.summary.actions).toBe(1);
    expect(live.runId).toBe("run-1");
    expect(live.live).toBe(true);
    expect(live.entries.map((e) => e.tool)).toEqual(["orch_start_session", "run"]);
    expect(live.summary.actions).toBe(1);
  });

  it("puts consecutive note edits in one between-runs group", () => {
    const groups = groupRuns(
      [
        d("04:00", "user_note", "noted", "a"),
        d("04:01", "user_note", "removed", "b"),
        d("04:05", "run", "started a run", "run-1"),
      ],
      false,
    );
    const [run, between] = groups;
    expect(run.runId).toBe("run-1");
    expect(between.runId).toBeNull();
    expect(between.entries.map((e) => e.target)).toEqual(["b", "a"]);
    expect(between.start).toBe("2026-12-13T04:00:00Z");
    expect(between.end).toBe("2026-12-13T04:01:00Z");
    expect(between.summary.actions).toBe(2);
  });

  it("starts a new between-runs group when a run action comes between two edits", () => {
    const groups = groupRuns(
      [
        d("04:00", "run", "started a run", "run-1"),
        d("04:01", "user_note", "noted", "a"),
        d("04:02", "orch_start_session", "started", "s2"),
        d("04:09", "user_note", "noted", "b"),
      ],
      true,
    );
    const between = groups.filter((g) => g.runId === null);
    expect(between.map((g) => g.entries.map((e) => e.target))).toEqual([["b"], ["a"]]);
    expect(between.map((g) => g.end)).toEqual(["2026-12-13T04:09:00Z", "2026-12-13T04:01:00Z"]);
    const run = groups.find((g) => g.runId === "run-1");
    expect(run?.live).toBe(true);
    expect(run?.summary.actions).toBe(1);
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
    expect(targetLabel(d("04:00", "user_note", "noted", "merge-pipeline"), work, projectName)).toBe("Merge pipeline");
    expect(decisionLabel(d("04:00", "user_note", "noted", "merge-pipeline"))).toBe("You changed a note");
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
    ], true);
    expect(groups.map((g) => g.runId)).toEqual(["run-2", null, "run-1", null]);
    const [live, between, ended, first] = groups;
    expect(live.live).toBe(true);
    expect(live.end).toBeNull();
    expect(live.entries.map((e) => e.tool)).toEqual(["orch_start_session", "run"]);
    expect(live.summary).toEqual({ actions: 1, refused: 0, failed: 0, asked: 0 });
    expect(between.entries.map((e) => e.tool)).toEqual(["pause"]);
    expect(between.live).toBe(false);
    expect(ended.start).toBe("2026-12-13T04:00:00Z");
    expect(ended.end).toBe("2026-12-13T04:10:00Z");
    expect(ended.live).toBe(false);
    expect(ended.entries.map((e) => e.tool)).toEqual(["run", "orch_escalate", "orch_merge", "run"]);
    expect(ended.summary).toEqual({ actions: 2, refused: 1, failed: 0, asked: 1 });
    expect(first.entries.map((e) => e.tool)).toEqual(["orch_note"]);
  });

  it("gives entries before an end with no start to that run", () => {
    const groups = groupRuns([
      d("04:01", "orch_send", "sent", "s1"),
      d("04:10", "run", "ended the run", "run-1"),
    ], false);
    expect(groups).toHaveLength(1);
    expect(groups[0].runId).toBe("run-1");
    expect(groups[0].end).toBe("2026-12-13T04:10:00Z");
    expect(groups[0].entries).toHaveLength(2);
  });

  it("does not call a run live when a newer one started without its end", () => {
    const groups = groupRuns([
      d("04:00", "run", "started a run", "run-1"),
      d("04:05", "run", "started a run", "run-2"),
    ], true);
    expect(groups.map((g) => [g.runId, g.live])).toEqual([
      ["run-2", true],
      ["run-1", false],
    ]);
    expect(groups[1].end).toBe("2026-12-13T04:00:00Z");
  });

  it("closes a run at a pause, which logs no run end", () => {
    const groups = groupRuns([
      d("04:00", "run", "started a run", "run-12"),
      d("04:01", "orch_merge", "refused by merge.when.checks", "s1"),
      d("04:02", "pause", "paused; held 1 worker(s)"),
      d("04:05", "resume", "resumed"),
      d("04:06", "run", "failed to start: no agent"),
    ], false);
    expect(groups.map((g) => g.runId)).toEqual([null, "run-12"]);
    const [between, run] = groups;
    expect(run.live).toBe(false);
    expect(run.end).toBe("2026-12-13T04:02:00Z");
    expect(run.entries.map((e) => e.tool)).toEqual(["pause", "orch_merge", "run"]);
    expect(between.entries.map((e) => e.outcome)).toEqual(["failed to start: no agent", "resumed"]);
    expect(between.summary.failed).toBe(1);
  });

  it("closes an open run at a failed start", () => {
    const groups = groupRuns([
      d("04:00", "run", "started a run", "run-1"),
      d("04:01", "orch_send", "sent", "s1"),
      d("04:30", "run", "failed to start: no agent"),
    ], false);
    expect(groups.map((g) => [g.runId, g.end])).toEqual([
      [null, "2026-12-13T04:30:00Z"],
      ["run-1", "2026-12-13T04:01:00Z"],
    ]);
  });

  it("calls the newest open run live only while the orchestrator's run is live", () => {
    const decisions = [d("04:00", "run", "started a run", "run-1"), d("04:01", "orch_send", "sent", "s1")];
    expect(groupRuns(decisions, true)[0]).toMatchObject({ live: true, end: null });
    expect(groupRuns(decisions, false)[0]).toMatchObject({ live: false, end: "2026-12-13T04:01:00Z" });
  });

  it("returns nothing for no decisions", () => {
    expect(groupRuns([], false)).toEqual([]);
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
    expect(summaryText({ actions: 8, refused: 4, failed: 1, asked: 2 })).toBe("8 actions, 4 refused, 1 failed, 2 asked you");
    expect(summaryText({ actions: 1, refused: 0, failed: 0, asked: 0 })).toBe("1 action");
  });
});

describe("isLiveWork", () => {
  it("counts every stage but ended and merged as live", () => {
    expect(work.every(isLiveWork)).toBe(true);
    expect(isLiveWork({ ...work[0], stage: "ended" })).toBe(false);
    expect(isLiveWork({ ...work[0], stage: "done" })).toBe(false);
  });
});
