import { describe, expect, it } from "vitest";
import { parseGitStatus, type GitStatus } from "../../../workspace/projects/git/gitTypes";
import { statusReply } from "../../../workspace/projects/git/fixtures";
import { commitRequest, directGitApplies, mergeRequest, nextStepActions, offersKind, withDirectGit, type NextStep } from "../nextStep";
import {
  askCommitBlock,
  commitFiles,
  gitTaskMarker,
  keepFirstGitTask,
  liveGitCardReply,
  mergeAskNote,
  onMainBlock,
  parsePushCommand,
  pushMatchesSession,
  railGitBlocks,
  sessionFilesToStage,
  sessionPush,
  withNote,
} from "./sessionGitLogic";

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
  it("keeps Commit for the agent and puts Commit manually… second in its menu", () => {
    const actions = withDirectGit(nextStepActions(step)!);
    const [commit, explain, archive] = actions.actions;
    if (commit.kind !== "send") throw new Error("not a message");
    expect(commit.label).toBe("Commit");
    expect(commit.message).toBe(commitRequest(step).message);
    expect(commit.choices?.map((c) => [c.id, c.kind])).toEqual([
      ["commit", "send"],
      ["commitManually", "commitBox"],
      ["commitMerge", "send"],
      ["commitPr", "send"],
    ]);
    const manual = commit.choices?.[1];
    if (manual?.kind !== "commitBox") throw new Error("not a commit box");
    expect(manual.ask.message).toBe(commit.message);
    expect(offersKind(actions, "commitBox")).toBe(true);
    expect(offersKind(actions, "mergePreview")).toBe(false);
    // One primary button: the rest are unchanged.
    expect(explain.kind).toBe("send");
    expect(archive.kind).toBe("archive");
  });

  it("turns Merge to main into the merge preview, with squash left in the menu", () => {
    const actions = withDirectGit(nextStepActions({ ...step, state: "unmerged", uncommittedFiles: 0, aheadOfMain: 2 })!);
    const merge = actions.actions[0];
    if (merge.kind !== "mergePreview") throw new Error("not a merge preview");
    expect(merge.label).toBe("Merge to main…");
    expect(merge.ask.message).toContain("Merge session/s1 into main");
    expect(merge.choices?.map((c) => c.id)).toEqual(["squash"]);
  });

  it("gives Commit on main a menu of Commit and Commit manually… only", () => {
    const actions = withDirectGit(nextStepActions({ ...step, inWorktree: false, branch: "main" })!);
    const commit = actions.actions[0];
    if (commit.kind !== "send") throw new Error("not a message");
    expect(commit.choices?.map((c) => c.label)).toEqual(["Commit", "Commit manually…"]);
  });

  it("applies only when the step was read in the folder the actions use", () => {
    expect(directGitApplies(step, true)).toBe(true);
    expect(directGitApplies({ ...step, inWorktree: false }, false)).toBe(true);
    // A worktree the agent made itself: the buttons keep sending messages.
    expect(directGitApplies(step, false)).toBe(false);
  });
});

describe("commitRequest", () => {
  it("names the folder and branch, and quotes the files from before the session", () => {
    const message = commitRequest({ ...step, beforeSessionFiles: ["notes.txt"] }).message;
    expect(message).toContain(`Commit this session's changes in the worktree ${step.folder} on session/s1.`);
    expect(message).toContain('`"notes.txt"`');
    expect(commitRequest({ ...step, branch: null, inWorktree: false }).message).toContain("in this project on the current branch.");
  });
});

describe("mergeRequest", () => {
  it("merges the branch, runs the checks, and deletes a worktree after", () => {
    expect(mergeRequest(step).message).toBe(
      `Merge session/s1 into main and run the project's checks on main. Then delete the worktree ${step.folder} and the branch session/s1.`,
    );
    expect(mergeRequest({ ...step, inWorktree: false }).message).toBe("Merge session/s1 into main and run the project's checks on main.");
  });
});

describe("mergeAskNote", () => {
  const preview = { current: "main", conflicts: [] as string[] | null, blocked: null as string | null };

  it("is null when the merge can run with no predicted conflicts", () => {
    expect(mergeAskNote(preview, "/work/app")).toBeNull();
    expect(mergeAskNote({ ...preview, conflicts: null }, "/work/app")).toBeNull();
  });

  it("passes on the refusal and asks the agent to keep the folder's uncommitted work", () => {
    const note = mergeAskNote({ ...preview, blocked: "/work/app has changes that are not committed." }, "/work/app");
    expect(note).toContain("Automatic could not merge it: /work/app has changes that are not committed.");
    expect(note).toContain("Do not discard or overwrite any uncommitted work in /work/app.");
  });

  it("names the predicted conflicts, with the refusal first when there are both", () => {
    const note = mergeAskNote({ ...preview, blocked: "Refused.", conflicts: ["a.rs", "b.ts"] }, "/work/app");
    expect(note).toContain("Git predicts conflicts in a.rs, b.ts.");
    expect(note?.indexOf("Refused.")).toBeLessThan(note?.indexOf("a.rs") ?? -1);
  });

  it("is added after the message only when there is one", () => {
    expect(withNote("Merge.", null)).toBe("Merge.");
    expect(withNote("Merge.", "Note.")).toBe("Merge. Note.");
  });
});

describe("askCommitBlock", () => {
  it("is off while reading, with nothing to commit, or while the agent cannot take a message", () => {
    expect(askCommitBlock(null, true)).toBe("Reading the repository");
    expect(askCommitBlock(status({ staged: [], unstaged: [], untracked: [] }), true)).toBe("Nothing to commit");
    expect(askCommitBlock(status(), false)).toBe("The agent cannot take a message right now");
    expect(askCommitBlock(status(), true)).toBeNull();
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

  it("turns Merge off only for its own reason or a running action, never for folder trust", () => {
    const onMain = "This session works on main itself, so there is nothing to merge.";
    expect(railGitBlocks({ trusted: false, running: null, status: status(), mergeBlock: null }).merge).toBeNull();
    expect(railGitBlocks({ trusted: true, running: null, status: status(), mergeBlock: onMain }).merge).toBe(onMain);
    expect(railGitBlocks({ trusted: true, running: "Push", status: status(), mergeBlock: null }).merge).toBe('Wait for "Push" to finish');
  });

  it("waits for the status before it allows Commit or Push", () => {
    expect(railGitBlocks({ trusted: null, running: null, status: null, mergeBlock: null }).commit).toBe("Reading the repository");
  });
});

describe("onMainBlock", () => {
  it("turns Merge off only for a session on main itself", () => {
    expect(onMainBlock("main", "main")).toBe("This session works on main itself, so there is nothing to merge.");
    expect(onMainBlock("session/s1", "main")).toBeNull();
    expect(onMainBlock("session/s1", null)).toBeNull();
  });
});

describe("sessionPush", () => {
  it("makes a branch with no upstream track the remote branch", () => {
    expect(sessionPush(status({ branch: "session/s1", upstream: null }))).toEqual({ branch: "session/s1", track: true });
    expect(sessionPush(status())).toEqual({ branch: "main", track: false });
  });
});

describe("gitTaskMarker", () => {
  it("reads one known word from an automatic-git block", () => {
    expect(gitTaskMarker("automatic-git", "push\n")).toBe("push");
    expect(gitTaskMarker("Automatic-Git", " Commit ")).toBe("commit");
    expect(gitTaskMarker("automatic-git", "merge")).toBe("merge");
  });

  it("ignores other languages, other words and extra text", () => {
    expect(gitTaskMarker("bash", "push")).toBeNull();
    expect(gitTaskMarker("automatic-git", "rebase")).toBeNull();
    expect(gitTaskMarker("automatic-git", "push\ncommit")).toBeNull();
    expect(gitTaskMarker("automatic-git", "")).toBeNull();
  });
});

describe("keepFirstGitTask", () => {
  const fence = "```";

  it("keeps a reply with one git block as it is", () => {
    const text = `Commit, then merge:\n\n${fence}automatic-git\ncommit\n${fence}\n\nDone.`;
    expect(keepFirstGitTask(text)).toBe(text);
  });

  it("drops every git block after the first", () => {
    const text = [
      "If it looks right, commit, then merge into main:",
      "",
      `${fence}automatic-git`,
      "commit",
      fence,
      "",
      `${fence}automatic-git`,
      "merge",
      fence,
      "",
      `${fence}Automatic-Git`,
      " push ",
      fence,
      "",
      "You can archive this chat after the merge.",
    ].join("\n");
    expect(keepFirstGitTask(text)).toBe(
      [
        "If it looks right, commit, then merge into main:",
        "",
        `${fence}automatic-git`,
        "commit",
        fence,
        "",
        "",
        "",
        "You can archive this chat after the merge.",
      ].join("\n"),
    );
  });

  it("keeps other code blocks and git blocks the card does not read", () => {
    const text = [
      `${fence}automatic-git`,
      "merge",
      fence,
      `${fence}bash`,
      "git status",
      fence,
      `${fence}automatic-git`,
      "rebase",
      fence,
    ].join("\n");
    expect(keepFirstGitTask(text)).toBe(text);
  });

  it("does not read a git block shown inside a longer fence", () => {
    const inner = `${fence}automatic-git\ncommit\n${fence}`;
    const text = `${fence}automatic-git\nmerge\n${fence}\n\n\`\`\`\`markdown\n${inner}\n\`\`\`\`\n`;
    expect(keepFirstGitTask(text)).toBe(text);
  });

  it("matches tilde fences and runs an unclosed fence to the end", () => {
    const text = "~~~automatic-git\ncommit\n~~~\n~~~automatic-git\npush\n~~~\nafter";
    expect(keepFirstGitTask(text)).toBe("~~~automatic-git\ncommit\n~~~\nafter");
    const open = `${fence}automatic-git\ncommit\n${fence}\n${fence}automatic-git\nmerge`;
    expect(keepFirstGitTask(open)).toBe(`${fence}automatic-git\ncommit\n${fence}`);
  });
});

describe("parsePushCommand", () => {
  it("reads a plain push with an optional remote, branch and tracking flag", () => {
    expect(parsePushCommand("git push")).toEqual({ remote: null, branch: null });
    expect(parsePushCommand("git push origin dev")).toEqual({ remote: "origin", branch: "dev" });
    expect(parsePushCommand("  git push -u origin HEAD ")).toEqual({ remote: "origin", branch: "HEAD" });
    expect(parsePushCommand("git push --set-upstream origin")).toEqual({ remote: "origin", branch: null });
  });

  it("refuses anything the card cannot run exactly", () => {
    for (const command of [
      "git push --force origin dev",
      "git push -f",
      "git push --force-with-lease",
      "git push --tags",
      "git push origin dev:main",
      "git push origin a b",
      "git push origin dev && echo done",
      "git push origin $(git branch --show-current)",
      "git push 'origin' dev",
      "git pull",
      "git commit -m x",
      "sudo git push",
      "git push origin dev\ngit push",
    ]) {
      expect(parsePushCommand(command), command).toBeNull();
    }
  });
});

describe("pushMatchesSession", () => {
  const onDev = status({ branch: "dev", upstream: "origin/dev" });

  it("matches the session's branch on the remote its Push uses", () => {
    expect(pushMatchesSession({ remote: "origin", branch: "dev" }, onDev)).toBe(true);
    expect(pushMatchesSession({ remote: null, branch: null }, onDev)).toBe(true);
    expect(pushMatchesSession({ remote: "origin", branch: "HEAD" }, onDev)).toBe(true);
  });

  it("matches a first push that will start tracking", () => {
    expect(pushMatchesSession({ remote: "origin", branch: "dev" }, status({ branch: "dev", upstream: null }))).toBe(true);
  });

  it("does not match another branch, another remote, or an unknown remote", () => {
    expect(pushMatchesSession({ remote: "origin", branch: "main" }, onDev)).toBe(false);
    expect(pushMatchesSession({ remote: "fork", branch: "dev" }, onDev)).toBe(false);
    expect(pushMatchesSession({ remote: "origin", branch: "dev" }, status({ branch: "dev", pushRemote: null }))).toBe(false);
  });

  it("does not match a detached HEAD or an upstream with another name", () => {
    expect(pushMatchesSession({ remote: null, branch: null }, status({ branch: null }))).toBe(false);
    expect(pushMatchesSession({ remote: null, branch: null }, status({ branch: "dev", upstream: "origin/main", upstreamSameName: false }))).toBe(false);
  });
});

describe("liveGitCardReply", () => {
  const reply = { kind: "assistant", text: "Merge it." } as const;
  const notice = (topic: "git" | "gitStopped" | "ended" | "archive" | "worktree" | "resumed") =>
    topic === "git"
      ? ({ kind: "notice", topic, text: "Merged.", git: { action: "merge", branch: "b", into: "main", hash: null, note: null } } as const)
      : topic === "gitStopped"
        ? ({ kind: "notice", topic, text: "Stopped.", action: "merge" } as const)
        : ({ kind: "notice", topic, text: "Note." } as const);

  it("picks the last reply", () => {
    expect(liveGitCardReply([{ kind: "user", text: "Go", attachments: [] }, reply])).toBe(1);
    expect(liveGitCardReply([])).toBe(-1);
  });

  it("keeps the card through notices that leave the step open", () => {
    expect(liveGitCardReply([reply, notice("resumed"), notice("gitStopped")])).toBe(0);
  });

  it.each(["git", "ended", "archive", "worktree"] as const)("drops the card after a %s notice", (topic) => {
    expect(liveGitCardReply([reply, notice("resumed"), notice(topic)])).toBe(-1);
  });

  it("keeps a newer reply's card after an earlier step closed", () => {
    expect(liveGitCardReply([reply, notice("git"), { kind: "user", text: "Push", attachments: [] }, reply])).toBe(3);
  });
});
