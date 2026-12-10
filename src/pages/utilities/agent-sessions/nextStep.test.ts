/**
 * The Next Step bar's logic: the backend reply is checked, each state gets
 * its buttons, and messages name the worktree and branches.
 */
import { describe, expect, it } from "vitest";
import { displayFolder, nextStepActions, nextStepSummary, parseNextStep, type NextStep } from "./nextStep";

const SESSION = "/work/app";
const WORKTREE = "/work/app/.claude/worktrees/scroll";

function step(over: Partial<NextStep> = {}): NextStep {
  return {
    state: "unmerged",
    folder: WORKTREE,
    inWorktree: true,
    branch: "fix/scroll",
    mainBranch: "main",
    uncommittedFiles: 0,
    aheadOfMain: 1,
    head: "50a2b9ea",
    ...over,
  };
}

describe("parseNextStep", () => {
  it("reads a full reply", () => {
    expect(parseNextStep({ ...step() })).toEqual(step());
  });

  it("refuses an unknown state, a missing folder and a bad count", () => {
    expect(() => parseNextStep({ ...step(), state: "merged" })).toThrow(/state/);
    expect(() => parseNextStep({ ...step(), folder: undefined })).toThrow(/folder/);
    expect(() => parseNextStep({ ...step(), aheadOfMain: -1 })).toThrow(/count/);
    expect(() => parseNextStep(null)).toThrow(/object/);
  });

  it("reads missing optional fields as empty", () => {
    expect(parseNextStep({ state: "none", folder: SESSION, inWorktree: false })).toEqual({
      state: "none",
      folder: SESSION,
      inWorktree: false,
      branch: null,
      mainBranch: null,
      uncommittedFiles: 0,
      aheadOfMain: null,
      head: null,
    });
  });
});

describe("nextStepActions", () => {
  it("offers commit first for uncommitted work, naming the worktree", () => {
    const actions = nextStepActions(step({ state: "uncommitted", uncommittedFiles: 3 }));
    expect(actions?.primary).toMatchObject({ id: "commit", kind: "send" });
    expect(actions?.primary.kind === "send" && actions.primary.message).toContain(`the worktree ${WORKTREE} on fix/scroll`);
    expect(actions?.others.map((a) => a.id)).toEqual(["review", "rework"]);
  });

  it("offers merge first for unmerged commits, and deletes the worktree after", () => {
    const actions = nextStepActions(step());
    expect(actions?.primary).toMatchObject({ id: "merge", label: "Merge to main" });
    const message = actions?.primary.kind === "send" ? actions.primary.message : "";
    expect(message).toContain("Merge fix/scroll into main");
    expect(message).toContain(`delete the worktree ${WORKTREE}`);
  });

  it("does not ask to delete a worktree when the branch is in the project folder", () => {
    const actions = nextStepActions(step({ inWorktree: false, folder: SESSION }));
    const message = actions?.primary.kind === "send" ? actions.primary.message : "";
    expect(message).not.toContain("worktree");
  });

  it("uses the repository's own main branch name", () => {
    expect(nextStepActions(step({ mainBranch: "master" }))?.primary.label).toBe("Merge to master");
  });

  it("offers to delete a worktree with nothing left to merge, or keep it", () => {
    const actions = nextStepActions(step({ state: "nothingToMerge", aheadOfMain: 0 }));
    expect(actions?.primary.id).toBe("deleteWorktree");
    expect(actions?.others).toEqual([{ id: "keep", label: "Keep worktree", kind: "hide" }]);
  });

  it("offers to archive a clean session, and nothing for no state", () => {
    expect(nextStepActions(step({ state: "clean" }))?.primary.kind).toBe("archive");
    expect(nextStepActions(step({ state: "none" }))).toBeNull();
  });
});

describe("nextStepSummary", () => {
  it("says what git reports, with the worktree relative to the session", () => {
    expect(nextStepSummary(step(), SESSION)).toBe(
      "1 commit not in main · 50a2b9ea on fix/scroll · worktree .claude/worktrees/scroll",
    );
    expect(nextStepSummary(step({ state: "uncommitted", uncommittedFiles: 2 }), SESSION)).toMatch(/^2 files not committed/);
    expect(nextStepSummary(step({ state: "none" }), SESSION)).toBe("");
  });

  it("shows a worktree outside the session folder in full", () => {
    expect(displayFolder("/elsewhere/wt", SESSION)).toBe("/elsewhere/wt");
    expect(displayFolder("/work/app-other", SESSION)).toBe("/work/app-other");
  });
});
