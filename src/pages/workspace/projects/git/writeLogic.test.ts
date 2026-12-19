import { describe, expect, it } from "vitest";
import {
  canCommit,
  commitLabel,
  discardPreview,
  displayKey,
  localNameFor,
  localRemotesText,
  progressText,
  pullBlocked,
  pullNotice,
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
