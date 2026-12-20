import { describe, expect, it } from "vitest";
import { parseGitStatus, type GitStatus } from "../../../workspace/projects/git/gitTypes";
import { statusReply } from "../../../workspace/projects/git/fixtures";
import { directGitApplies, nextStepActions, withDirectGit, type NextStep } from "../nextStep";
import { commitFiles, mergeBlockText, mergePreviewWanted, onMainBlock, railGitBlocks, sessionFilesToStage, sessionPush } from "./sessionGitLogic";

function status(over: Record<string, unknown> = {}): GitStatus {
  const parsed = parseGitStatus(statusReply(over));
  if (parsed === null) throw new Error("no status");
  return parsed;
}

const step: NextStep = {
  state: "uncommitted",
  folder: "/work/app/.automatic/worktrees/s1",
  inWorktree: true,
  branch: "session/s1",
  mainBranch: "main",
  uncommittedFiles: 2,
  beforeSessionFiles: [],
  aheadOfMain: 0,
  sessionCommits: null,
  head: "50a2b9ea",
};

describe("withDirectGit", () => {
  it("turns Commit into the commit box and keeps its other choices for the agent", () => {
    const actions = withDirectGit(nextStepActions(step)!);
    const [commit, explain, archive] = actions.actions;
    expect(commit.kind).toBe("commitBox");
    if (commit.kind !== "commitBox") throw new Error("not a commit box");
    expect(commit.label).toBe("Commit");
    expect(commit.ask.kind).toBe("send");
    expect(commit.ask.message).toContain("Commit this session's changes");
    expect(commit.choices?.map((c) => c.id)).toEqual(["commitMerge", "commitPr"]);
    // One primary button: the rest are unchanged.
    expect(explain.kind).toBe("send");
    expect(archive.kind).toBe("archive");
  });

  it("turns Merge to main into the merge preview, with squash left in the menu", () => {
    const actions = withDirectGit(nextStepActions({ ...step, state: "unmerged", uncommittedFiles: 0, aheadOfMain: 2 })!);
    const merge = actions.actions[0];
    if (merge.kind !== "mergePreview") throw new Error("not a merge preview");
    expect(merge.label).toBe("Merge to main");
    expect(merge.ask.message).toContain("Merge session/s1 into main");
    expect(merge.choices?.map((c) => c.id)).toEqual(["squash"]);
  });

  it("leaves a plain Commit on main with no menu", () => {
    const actions = withDirectGit(nextStepActions({ ...step, inWorktree: false, branch: "main" })!);
    const commit = actions.actions[0];
    if (commit.kind !== "commitBox") throw new Error("not a commit box");
    expect(commit.choices).toBeUndefined();
  });

  it("applies only when the step was read in the folder the actions use", () => {
    expect(directGitApplies(step, true)).toBe(true);
    expect(directGitApplies({ ...step, inWorktree: false }, false)).toBe(true);
    // A worktree the agent made itself: the buttons keep sending messages.
    expect(directGitApplies(step, false)).toBe(false);
  });
});

describe("commitFiles", () => {
  it("lists each changed file once, marks files from before the session, and stages only the session's", () => {
    const s = status({
      staged: [{ path: "src/new.rs", origPath: null, kind: "added" }, { path: "src/lib.rs", origPath: null, kind: "modified" }],
      unstaged: [{ path: "src/lib.rs", origPath: null, kind: "modified" }],
      untracked: [{ path: "notes.txt", origPath: null, kind: "untracked" }, { path: "todo.md", origPath: null, kind: "untracked" }],
    });
    const files = commitFiles(s, ["notes.txt"]);
    expect(files).toEqual([
      { path: "notes.txt", staged: false, beforeSession: true },
      { path: "src/lib.rs", staged: false, beforeSession: false },
      { path: "src/new.rs", staged: true, beforeSession: false },
      { path: "todo.md", staged: false, beforeSession: false },
    ]);
    expect(sessionFilesToStage(files)).toEqual(["src/lib.rs", "todo.md"]);
  });
});

describe("railGitBlocks", () => {
  const clean = status({ staged: [], unstaged: [], untracked: [] });

  it("turns Commit and Push off with the reason while the folder is not trusted, but not Merge", () => {
    expect(railGitBlocks({ trusted: false, running: null, status: status(), mergeBlock: null })).toEqual({
      commit: "Trust this folder to use git actions",
      merge: null,
      push: "Trust this folder to use git actions",
    });
  });

  it("turns every git button off while a git action runs", () => {
    const blocks = railGitBlocks({ trusted: true, running: "Committing", status: status(), mergeBlock: null });
    expect(blocks.commit).toBe('Wait for "Committing" to finish');
    expect(blocks.merge).toBe('Wait for "Committing" to finish');
    expect(blocks.push).toBe('Wait for "Committing" to finish');
  });

  it("says when there is nothing to commit", () => {
    expect(railGitBlocks({ trusted: true, running: null, status: clean, mergeBlock: null })).toEqual({ commit: "Nothing to commit", merge: null, push: null });
  });

  it("refuses a push to a local-folder remote", () => {
    const blocks = railGitBlocks({ trusted: true, running: null, status: status({ pushBlock: { kind: "localFolder" } }), mergeBlock: null });
    expect(blocks.push).toBe("This remote is a folder on this computer. Push to it from the Terminal.");
    expect(blocks.commit).toBeNull();
  });

  it("takes Merge's reason from its preview", () => {
    expect(railGitBlocks({ trusted: true, running: null, status: status(), mergeBlock: "Nothing to merge into main" }).merge).toBe("Nothing to merge into main");
  });

  it("waits for the status before it allows Commit or Push", () => {
    expect(railGitBlocks({ trusted: null, running: null, status: null, mergeBlock: null }).commit).toBe("Reading the repository");
  });
});

describe("mergeBlockText", () => {
  it("names the reason Merge to main cannot run", () => {
    expect(mergeBlockText(null, "This session works on main itself, so there is nothing to merge.")).toBe(
      "This session works on main itself, so there is nothing to merge.",
    );
    expect(mergeBlockText(null, null)).toBe("Reading what the merge would do");
    expect(mergeBlockText({ total: 0, current: "trunk", blocked: null }, null)).toBe("Nothing to merge into trunk");
    expect(mergeBlockText({ total: 2, current: "main", blocked: "not trusted" }, null)).toBe("not trusted");
    expect(mergeBlockText({ total: 2, current: "main", blocked: null }, null)).toBeNull();
  });
});

describe("sessionPush", () => {
  it("makes a branch with no upstream track the remote branch", () => {
    expect(sessionPush(status({ branch: "session/s1", upstream: null }))).toEqual({ branch: "session/s1", track: true });
    expect(sessionPush(status())).toEqual({ branch: "main", track: false });
  });
});

describe("mergePreviewWanted", () => {
  it("reads ahead only for a known session branch that is not main", () => {
    expect(mergePreviewWanted("session/s1", "main")).toBe(true);
    expect(mergePreviewWanted("main", "main")).toBe(false);
    expect(mergePreviewWanted("session/s1", null)).toBe(false);
    expect(mergePreviewWanted(null, "main")).toBe(false);
    expect(onMainBlock("main", "main")).toBe("This session works on main itself, so there is nothing to merge.");
    expect(onMainBlock("session/s1", "main")).toBeNull();
    expect(onMainBlock("session/s1", null)).toBeNull();
  });
});
