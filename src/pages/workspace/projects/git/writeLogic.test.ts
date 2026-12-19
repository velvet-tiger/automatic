import { describe, expect, it } from "vitest";
import { canCommit, commitLabel, discardPreview, displayKey, localNameFor, refNameProblem, trustSummary } from "./writeLogic";

describe("trustSummary", () => {
  const setting = (name: string, submodule: string | null = null) => ({ kind: "setting" as const, name, detail: "x", submodule });
  const hook = (name: string) => ({ kind: "hook" as const, name, detail: `/h/${name}`, submodule: null });

  it("names settings as git's docs write them, and hooks", () => {
    expect(displayKey("core.sshcommand")).toBe("core.sshCommand");
    expect(displayKey("url.https://x/.insteadof")).toBe("url.https://x/.insteadOf");
    expect(trustSummary([setting("core.sshcommand"), hook("pre-commit")])).toBe("This repository sets core.sshCommand and has a pre-commit hook.");
    expect(trustSummary([hook("pre-commit"), hook("commit-msg")])).toBe("This repository has pre-commit and commit-msg hooks.");
    expect(trustSummary(["a.b", "c.d", "e.f", "g.h"].map((n) => setting(n)))).toBe("This repository sets a.b, c.d, e.f and 1 more.");
    expect(trustSummary([])).toBe("This repository and its submodules set nothing of their own that runs a program.");
    expect(trustSummary([setting("core.fsmonitor", "lib")])).toBe("This repository and its submodules set core.fsmonitor.");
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
