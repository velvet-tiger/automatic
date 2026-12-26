import { describe, expect, it } from "vitest";
import type { IntegratePreview, OperationState } from "./gitTypes";
import {
  bannerTitle,
  canCommit,
  canContinue,
  previewLines,
  pushBlockText,
  strandText,
  syncBlocked,
  syncedNotice,
  syncNext,
  syncStoppedNotice,
  sidesNote,
  commitLabel,
  discardPreview,
  displayKey,
  localNameFor,
  localRemotesText,
  progressText,
  pullBlocked,
  pullNotice,
  pullWarns,
  pushingText,
  pushLabel,
  refNameProblem,
  remoteUrlProblem,
  trustSummary,
} from "./writeLogic";

describe("trustSummary", () => {
  const setting = (name: string, submodule: string | null = null, risky = true) => ({ kind: "setting" as const, name, detail: "x", submodule, risky });
  const hook = (name: string) => ({ kind: "hook" as const, name, detail: `/h/${name}`, submodule: null, risky: true });

  it("names settings as git's docs write them, and hooks", () => {
    expect(displayKey("core.sshcommand")).toBe("core.sshCommand");
    expect(displayKey("url.https://x/.insteadof")).toBe("url.https://x/.insteadOf");
    expect(trustSummary([setting("core.sshcommand"), hook("pre-commit")])).toBe("This repository sets core.sshCommand and has a pre-commit hook.");
    expect(trustSummary([hook("pre-commit"), hook("commit-msg")])).toBe("This repository has pre-commit and commit-msg hooks.");
    expect(trustSummary(["a.b", "c.d", "e.f", "g.h"].map((n) => setting(n)))).toBe("This repository sets a.b, c.d, e.f and 1 more.");
    expect(trustSummary([])).toBe("This repository and its submodules set nothing of their own that runs a program.");
    expect(trustSummary([setting("core.fsmonitor", "lib")])).toBe("This repository and its submodules set core.fsmonitor.");
    // Risky settings are named; the rest are counted.
    expect(trustSummary([setting("pull.ff", null, false), setting("core.sshcommand"), setting("gc.auto", null, false)])).toBe(
      "This repository sets core.sshCommand. 2 other settings are in the list too.",
    );
    expect(trustSummary([setting("pull.ff", null, false)])).toBe("This repository sets pull.ff.");
  });
});

describe("Sync", () => {
  const status = { branch: "main", upstream: "origin/main", upstreamGone: false, upstreamSameName: true, pushRemote: "origin", pushBlock: null };
  const origin = { name: "origin", fetchUrl: "https://github.com/o/r.git", pushUrl: null };
  const remotes = [origin, { ...origin, name: "fork" }];

  it("is on only when Pull and Push are on and use the same remote branch", () => {
    expect(syncBlocked(status, remotes)).toBeNull();
    expect(syncBlocked({ ...status, branch: "team/a", upstream: "origin/team/a" }, remotes)).toBeNull();
    expect(syncBlocked({ ...status, branch: null }, remotes)).toBe("HEAD is not on a branch");
    expect(syncBlocked({ ...status, upstream: null }, remotes)).toBe("This branch has no upstream. Push it first to set one.");
    expect(syncBlocked({ ...status, upstreamGone: true }, remotes)).toMatch(/gone/);
    expect(syncBlocked({ ...status, pushBlock: { kind: "localFolder" } }, remotes)).toMatch(/folder on this computer/);
    const elsewhere = "This branch pulls from origin/main but pushes to a different branch. Use Pull and Push instead.";
    expect(syncBlocked({ ...status, branch: "feature", upstreamSameName: false }, remotes)).toBe(elsewhere);
    expect(syncBlocked({ ...status, pushRemote: "fork" }, remotes)).toBe(elsewhere);
  });

  it("is off for a push address of another repository, but not for another address of the same one", () => {
    const withPush = (pushUrl: string) => syncBlocked(status, [{ ...origin, pushUrl }]);
    expect(withPush("git@github.com:o/r.git")).toBeNull();
    expect(withPush("ssh://git@GitHub.com/o/r")).toBeNull();
    expect(withPush("git@github.com:me/r.git")).toMatch(/^origin has a separate push address/);
    expect(withPush("git@example.com:o/r.git")).toMatch(/separate push address/);
    expect(syncBlocked(status, null)).toMatch(/not read/);
    expect(syncBlocked(status, [])).toMatch(/no address for origin/);
  });

  it("pushes only after a pull that finished and left something to push", () => {
    expect(syncNext({ kind: "upToDate" })).toBe("push");
    expect(syncNext({ kind: "merged", from: "a", to: "b" })).toBe("push");
    expect(syncNext({ kind: "updated", from: "a", to: "b", commits: 1 })).toBe("done");
    expect(syncNext({ kind: "stopped", operation: "merge", conflicts: ["a"] })).toBe("stop");
    expect(syncNext({ kind: "diverged", upstream: "origin/main", ahead: 1, behind: 1 })).toBe("stop");
  });

  it("says what it did", () => {
    expect(syncedNotice({ kind: "upToDate" }, "origin/main")).toBe("Synced with origin/main. There was nothing to pull, and it now has every commit on this branch.");
    expect(syncStoppedNotice({ kind: "stopped", operation: "merge", conflicts: ["a"] })).toBe(
      "The merge stopped on 1 conflict. Resolve them in the Changes tab, then continue. Nothing was pushed. Sync again when the merge is done.",
    );
  });
});

describe("discardPreview", () => {
  it("lists the lines only in the working tree", () => {
    const body = {
      type: "text" as const,
      hunks: [{ header: "@@", lines: [
        { kind: "added" as const, text: "new", oldLine: null, newLine: 1 },
        { kind: "removed" as const, text: "old", oldLine: 1, newLine: null },
        { kind: "context" as const, text: "same", oldLine: 2, newLine: 2 },
      ] }],
    };
    expect(discardPreview(body)).toEqual({ lost: ["new"], lostCount: 1, restoredCount: 1, noLines: false });
    expect(discardPreview({ type: "binary" }).noLines).toBe(true);
    expect(discardPreview({ type: "empty" }).noLines).toBe(false);
  });
});

describe("action rules", () => {
  it("allows a commit only with a message, something staged or an amend, and trust", () => {
    const base = { message: "x", staged: 1, amend: false, busy: false, canWrite: true };
    expect(canCommit(base)).toBe(true);
    expect(canCommit({ ...base, message: " " })).toBe(false);
    expect(canCommit({ ...base, staged: 0 })).toBe(false);
    expect(canCommit({ ...base, staged: 0, amend: true })).toBe(true);
    expect(canCommit({ ...base, canWrite: false })).toBe(false);
    expect(canCommit({ ...base, busy: true })).toBe(false);
    expect(commitLabel(2, false)).toBe("Commit 2 files");
    expect(commitLabel(1, false)).toBe("Commit 1 file");
    expect(commitLabel(0, true)).toBe("Change last commit");
  });

  it("names a remote branch's local copy and checks new names", () => {
    expect(localNameFor({ name: "origin/feature/x", remote: "origin" })).toBe("feature/x");
    for (const bad of ["", "-x", "a b", "a..b", "a@{1}", "a.lock", "a/", ".a", "a//b", "a~1"]) {
      expect(refNameProblem(bad)).not.toBeNull();
    }
    expect(refNameProblem("feature/x-1")).toBeNull();
  });
});

describe("network rules", () => {
  it("labels Push with the count to push and names the push while it runs", () => {
    expect(pushLabel({ ahead: 2, upstream: "origin/main", upstreamSameName: true })).toBe("Push 2");
    expect(pushLabel({ ahead: 0, upstream: "origin/main", upstreamSameName: true })).toBe("Push");
    expect(pushLabel({ ahead: null, upstream: null, upstreamSameName: false })).toBe("Push");
    // A branch made from origin/main pushes to its own name: no count, and the notice says where.
    expect(pushLabel({ ahead: 2, upstream: "origin/main", upstreamSameName: false })).toBe("Push");
    expect(pushingText({ ahead: 2, upstream: "origin/main", branch: "feature", upstreamSameName: false })).toBe(
      "Pushing feature to a branch of the same name. It will track that branch instead of origin/main",
    );
    // feature tracking origin/team/feature ends with the same name, but is not it: the engine says so.
    expect(pushLabel({ ahead: 3, upstream: "origin/team/feature", upstreamSameName: false })).toBe("Push");
    expect(pushingText({ ahead: 1, upstream: "origin/main", branch: "main", upstreamSameName: true })).toBe("Pushing 1 commit to origin/main");
    expect(pushingText({ ahead: null, upstream: null, branch: "feature", upstreamSameName: false })).toBe("Pushing feature");
  });

  it("says why Pull is off", () => {
    expect(pullBlocked({ branch: null, upstream: null, upstreamGone: false })).toBe("HEAD is not on a branch");
    expect(pullBlocked({ branch: "main", upstream: "origin/main", upstreamGone: true })).toMatch(/gone/);
    expect(pullBlocked({ branch: "main", upstream: "origin/main", upstreamGone: false })).toBeNull();
  });

  it("words each pull outcome and progress step", () => {
    expect(pullNotice({ kind: "upToDate" })).toBe("Already up to date.");
    expect(pullNotice({ kind: "updated", from: "a", to: "b", commits: 1 })).toBe("Pulled 1 commit.");
    expect(progressText({ phase: "Writing objects", percent: 62 })).toBe("Writing objects 62%");
    expect(progressText({ phase: "Enumerating objects", percent: null })).toBe("Enumerating objects");
    expect(progressText(null)).toBeNull();
  });

  it("refuses remote addresses that run programs or hold credentials, as the engine does", () => {
    for (const ok of ["git@github.com:o/r.git", "https://github.com/o/r.git", "ssh://git@host:22/r", "/srv/r.git", "../r", "file:///srv/r"]) {
      expect(remoteUrlProblem(ok)).toBeNull();
    }
    for (const bad of ["", "ext::sh -c x", "fd::7", "-uhelp", "ftp://h/r", "https://u:p@h/r", "https://tok@h/r", "ssh://git:pw@h/r", "a\nb"]) {
      expect(remoteUrlProblem(bad)).not.toBeNull();
    }
  });
});

describe("localRemotesText", () => {
  it("names remotes that are folders on this computer", () => {
    expect(localRemotesText([])).toBeNull();
    expect(localRemotesText([{ name: "origin", path: "./.cache/up.git" }])).toBe(
      "origin (./.cache/up.git) is a folder on this computer. Automatic does not push there, because that repository's own hooks would run. Push to it from the Terminal.",
    );
  });
});

describe("operations", () => {
  const state = (over: Partial<OperationState> = {}): OperationState => ({
    operation: "cherryPick",
    branch: "main",
    incoming: { hash: "a".repeat(40), branch: null, subject: "fix: x" },
    onto: null,
    step: null,
    conflicts: [{ path: "a", ours: true, theirs: true }],
    truncated: false,
    unsupported: null,
    empty: false,
    ...over,
  });

  it("continues only with no conflict left and an operation Automatic can drive", () => {
    expect(canContinue(state())).toBe(false);
    expect(canContinue(state({ conflicts: [] }))).toBe(true);
    expect(canContinue(state({ conflicts: [], unsupported: "terminal" }))).toBe(false);
    expect(canContinue(state({ conflicts: [], empty: true }))).toBe(false);
  });

  it("names the commit a cherry-pick applies, and swaps the sides only for a rebase", () => {
    expect(bannerTitle(state())).toBe('Cherry-picking aaaaaaa "fix: x" onto main stopped on 1 conflict.');
    expect(sidesNote(state())).toBeNull();
    expect(sidesNote(state({ operation: "rebase", onto: { hash: "b".repeat(40), branch: null, subject: "s" } }))).toContain('"Mine" is bbbbbbb');
  });

  it("says when git cannot predict conflicts", () => {
    const preview: IntegratePreview = {
      action: "merge",
      branch: "f",
      branchHead: "b",
      current: "main",
      currentHead: "a",
      commits: [],
      total: 2,
      replayed: 0,
      fastForward: true,
      conflicts: null,
      blocked: null,
      stranded: [],
      strandedTotal: 0,
    };
    expect(previewLines(preview)).toEqual(["2 commits from f come into main. It moves forward, with no merge commit.", "This git cannot predict conflicts. Update git to see them first."]);
    expect(previewLines({ ...preview, total: 0 })).toEqual(["main already has every commit of f. There is nothing to merge."]);
  });

  it("names the branches a rebase would leave looking unmerged, and how many more there are", () => {
    expect(strandText(["session/a"], 1, "dev")).toBe(
      "This branch is part of dev: session/a. A rebase copies its commits, so afterwards it shows as not merged, though the changes stay in dev. A merge keeps it merged.",
    );
    expect(strandText(["a", "b"], 5, "dev")).toContain("These branches are part of dev: a, b and 3 more.");
    expect(pullWarns({ kind: "wouldStrand", branches: ["a"], total: 1 })).toBe(true);
    expect(pullNotice({ kind: "wouldStrand", branches: ["a"], total: 1 })).toMatch(/^Nothing was changed\. This branch is part of the current branch: a\./);
  });

  it("gives each push refusal its own reason", () => {
    expect(pushBlockText(null)).toBeNull();
    expect(pushBlockText({ kind: "localFolder" })).toContain("folder on this computer");
    expect(pushBlockText({ kind: "unknown", reason: "git failed." })).toContain("git failed.");
  });
});
