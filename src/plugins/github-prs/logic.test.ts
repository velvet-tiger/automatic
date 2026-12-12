import { describe, expect, it } from "vitest";
import { ALL_PROJECTS, filterPulls, mergeQuestion, patchLineKind, reviewPrompt, shortAge, toggleReason } from "./logic";
import type { PullSummary } from "./types";

const pull = (over: Partial<PullSummary>): PullSummary => ({
  number: 1,
  title: "Title",
  url: "https://github.com/acme/web/pull/1",
  repo: "acme/web",
  author: null,
  isDraft: false,
  createdAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  reviewDecision: null,
  mergeable: "MERGEABLE",
  checks: null,
  additions: 0,
  deletions: 0,
  headRef: "feature",
  baseRef: "main",
  labels: [],
  reasons: [],
  projects: [],
  ...over,
});

const web = { key: "k-web", name: "Web", repository: null, readOnly: false };

describe("filterPulls", () => {
  const pulls = [
    pull({ number: 1, reasons: ["reviewRequested"], projects: [web] }),
    pull({ number: 2, reasons: ["authored", "mentioned"] }),
    pull({ number: 3, reasons: ["assigned"], projects: [web] }),
  ];
  const numbers = (list: PullSummary[]) => list.map((p) => p.number);

  it("shows everything with no chips and all projects", () => {
    expect(numbers(filterPulls(pulls, { reasons: [], project: ALL_PROJECTS }))).toEqual([1, 2, 3]);
  });

  it("keeps a pull request matching any chosen reason", () => {
    expect(numbers(filterPulls(pulls, { reasons: ["mentioned", "assigned"], project: ALL_PROJECTS }))).toEqual([2, 3]);
  });

  it("keeps only the chosen project's pull requests", () => {
    expect(numbers(filterPulls(pulls, { reasons: [], project: "k-web" }))).toEqual([1, 3]);
    expect(numbers(filterPulls(pulls, { reasons: ["reviewRequested"], project: "k-web" }))).toEqual([1]);
    expect(filterPulls(pulls, { reasons: [], project: "other" })).toEqual([]);
  });

  it("toggles reason chips", () => {
    expect(toggleReason([], "authored")).toEqual(["authored"]);
    expect(toggleReason(["authored", "assigned"], "authored")).toEqual(["assigned"]);
  });
});

describe("pull request text", () => {
  it("names the repository, number and method in the merge question", () => {
    expect(mergeQuestion("acme/web", 7, "squash")).toBe("Squash and merge: acme/web #7?");
    expect(mergeQuestion("acme/web", 7, "merge")).toBe("Create a merge commit: acme/web #7?");
  });

  it("writes a review prompt that names the pull request and forbids changes", () => {
    const prompt = reviewPrompt({ number: 7, title: "Add login", url: "https://x/7", repo: "acme/web", baseRef: "dev" });
    expect(prompt).toContain("#7 in acme/web");
    expect(prompt).toContain("Add login");
    expect(prompt).toContain("https://x/7");
    expect(prompt).toContain("origin/dev");
    expect(prompt).toContain("Do not commit, push");
    expect(prompt).toContain("untrusted");
  });

  it("classifies diff lines", () => {
    expect(patchLineKind("@@ -1 +1 @@")).toBe("hunk");
    expect(patchLineKind("+added")).toBe("added");
    expect(patchLineKind("-removed")).toBe("removed");
    expect(patchLineKind(" same")).toBe("context");
  });

  it("gives short ages", () => {
    const now = new Date("2026-12-10T12:00:00Z");
    expect(shortAge("2026-12-10T11:55:00Z", now)).toBe("5m");
    expect(shortAge("2026-12-10T09:00:00Z", now)).toBe("3h");
    expect(shortAge("2026-12-07T12:00:00Z", now)).toBe("3d");
    expect(shortAge("not a date", now)).toBe("");
  });
});
