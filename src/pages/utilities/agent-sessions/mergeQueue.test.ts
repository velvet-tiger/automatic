import { describe, expect, it } from "vitest";
import { nextStepActions, parseNextStep, withDirectGit } from "./nextStep";
import { offersMergeQueue, ordinal, parseMergeQueue, placeInQueue, placeText, whileQueued, withMergeQueue } from "./mergeQueue";

const row = (sessionId: string, over: Record<string, unknown> = {}) => ({
  sessionId,
  branch: `session/${sessionId}`,
  into: "main",
  waiting: null,
  merging: false,
  archiveAfter: false,
  ...over,
});

const unmergedActions = () => {
  const actions = nextStepActions(
    parseNextStep({ state: "unmerged", folder: "/w", inWorktree: true, branch: "session/a", mainBranch: "main", aheadOfMain: 1 }),
  );
  if (actions === null) throw new Error("no actions");
  return withDirectGit(actions);
};

describe("parseMergeQueue", () => {
  it("reads each session, with no waiting reason when it is left out", () => {
    expect(parseMergeQueue([row("a"), row("b", { waiting: "Busy." })])).toEqual([row("a"), row("b", { waiting: "Busy." })]);
    expect(parseMergeQueue([row("a", { waiting: undefined })])).toEqual([row("a")]);
  });

  it.each([
    ["no list", undefined],
    ["a row that is not an object", ["a"]],
    ["no session id", [row("a", { sessionId: 1 })]],
    ["no branch", [row("a", { branch: null })]],
    ["a waiting reason that is not text", [row("a", { waiting: 3 })]],
    ["no merging mark", [row("a", { merging: undefined })]],
    ["no archive mark", [row("a", { archiveAfter: undefined })]],
  ])("rejects %s", (_what, reply) => {
    expect(() => parseMergeQueue(reply)).toThrow(/merge queue/i);
  });
});

describe("a session's place", () => {
  it("counts from 1, and is null for a session that is not queued", () => {
    const queue = parseMergeQueue([row("a", { merging: true }), row("b", { waiting: "Busy." })]);
    expect(placeInQueue(queue, "b")).toEqual({ position: 2, waiting: "Busy.", merging: false, archiveAfter: false });
    expect(placeInQueue(queue, "c")).toBeNull();
  });

  it("is shown as an ordinal, or as merging", () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21, 22, 111].map(ordinal)).toEqual([
      "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "111th",
    ]);
    expect(placeText({ position: 2, waiting: null, merging: false, archiveAfter: false })).toBe("In merge queue · 2nd");
    expect(placeText({ position: 1, waiting: null, merging: true, archiveAfter: false })).toBe("Merging now");
    expect(placeText({ position: 2, waiting: null, merging: false, archiveAfter: true })).toBe(
      "In merge queue · 2nd · Archives after merge",
    );
  });
});

describe("the bar's buttons", () => {
  it("offers the queue only for unmerged work, direct git and more than one open session", () => {
    expect(offersMergeQueue("unmerged", true, 2)).toBe(true);
    expect(offersMergeQueue("unmerged", true, 1)).toBe(false);
    expect(offersMergeQueue("unmerged", false, 2)).toBe(false);
    expect(offersMergeQueue("uncommitted", true, 2)).toBe(false);
  });

  it("puts it after the merge button, and drops both once queued", () => {
    const labels = (actions: { actions: { label: string }[] }) => actions.actions.map((a) => a.label);
    expect(labels(withMergeQueue(unmergedActions()))).toEqual([
      "Merge to main…",
      "Add to merge queue",
      "Explain changes",
      "Archive chat",
    ]);
    expect(labels(whileQueued(unmergedActions()))).toEqual(["Explain changes", "Archive chat"]);
  });
});
