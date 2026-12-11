/**
 * The Next Step bar's logic: the backend reply is checked, each state gets
 * its buttons, and messages name the worktree and branches.
 */
import { describe, expect, it } from "vitest";
import {
  displayFolder,
  nextStepActions,
  nextStepSummary,
  parseNextStep,
  type NextStep,
  type NextStepAction,
} from "./nextStep";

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
    expect(() => parseNextStep({ ...step(), state: "nothingToMerge" })).toThrow(/state/);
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
  const first = (actions: ReturnType<typeof nextStepActions>) => actions?.actions[0];
  const message = (action: NextStepAction | undefined) => (action?.kind === "send" ? action.message : "");

  it("offers commit first for uncommitted work, naming the worktree", () => {
    const actions = nextStepActions(step({ state: "uncommitted", uncommittedFiles: 3 }));
    expect(actions?.quiet).toBe(false);
    expect(first(actions)).toMatchObject({ id: "commit", kind: "send" });
    expect(message(first(actions))).toContain(`the worktree ${WORKTREE} on fix/scroll`);
    expect(actions?.actions.map((a) => a.id)).toEqual(["commit", "review", "rework"]);
  });

  it("offers merge first for unmerged commits, and deletes the worktree after", () => {
    const actions = nextStepActions(step());
    expect(first(actions)).toMatchObject({ id: "merge", label: "Merge to main" });
    expect(message(first(actions))).toContain("Merge fix/scroll into main");
    expect(message(first(actions))).toContain(`delete the worktree ${WORKTREE}`);
  });

  it("does not ask to delete a worktree when the branch is in the project folder", () => {
    const actions = nextStepActions(step({ inWorktree: false, folder: SESSION }));
    expect(message(first(actions))).not.toContain("worktree");
  });

  it("uses the repository's own main branch name", () => {
    expect(first(nextStepActions(step({ mainBranch: "master" })))?.label).toBe("Merge to master");
  });

  it("offers to delete a merged worktree or archive the chat", () => {
    const actions = nextStepActions(step({ state: "merged", aheadOfMain: 0 }));
    expect(actions?.quiet).toBe(false);
    expect(actions?.actions.map((a) => a.id)).toEqual(["deleteWorktree", "archive"]);
    expect(message(first(actions))).toContain("fix/scroll is merged into main");
  });

  it("shows an untouched worktree as a quiet note with one delete link", () => {
    const actions = nextStepActions(step({ state: "untouched", aheadOfMain: 0 }));
    expect(actions?.quiet).toBe(true);
    expect(actions?.actions.map((a) => a.id)).toEqual(["deleteWorktree"]);
    expect(message(first(actions))).toContain(`Delete the worktree ${WORKTREE} and the branch fix/scroll`);
  });

  it("offers to archive a finished session in a quiet note", () => {
    const actions = nextStepActions(step({ state: "finished" }));
    expect(actions?.quiet).toBe(true);
    expect(actions?.actions.map((a) => [a.id, a.kind])).toEqual([["archive", "archive"]]);
    expect(nextStepSummary(step({ state: "finished" }), SESSION)).toBe(
      "This session's worktree has been removed. The chat can be archived.",
    );
  });

  it("offers to archive a clean session, and nothing for no state", () => {
    expect(first(nextStepActions(step({ state: "clean" })))?.kind).toBe("archive");
    expect(nextStepActions(step({ state: "none" }))).toBeNull();
  });
});

describe("nextStepSummary", () => {
  it("says what git reports, with the worktree relative to the session", () => {
    expect(nextStepSummary(step(), SESSION)).toBe(
      "1 commit not in main · 50a2b9ea on fix/scroll · worktree .claude/worktrees/scroll",
    );
    expect(nextStepSummary(step({ state: "uncommitted", uncommittedFiles: 2 }), SESSION)).toMatch(/^2 files not committed/);
    expect(nextStepSummary(step({ state: "merged" }), SESSION)).toMatch(/^Merged into main · /);
    expect(nextStepSummary(step({ state: "untouched" }), SESSION)).toBe(
      "This worktree has not changed and can be deleted at any time.",
    );
    expect(nextStepSummary(step({ state: "none" }), SESSION)).toBe("");
  });

  it("shows a worktree outside the session folder in full", () => {
    expect(displayFolder("/elsewhere/wt", SESSION)).toBe("/elsewhere/wt");
    expect(displayFolder("/work/app-other", SESSION)).toBe("/work/app-other");
  });
});
