import { describe, expect, it } from "vitest";
import { branchesReply, logReply, statusReply } from "./fixtures";
import { parseBranches, parseCommitDetail, parseGitFileDiff, parseGitStatus, parseLogPage, parseRemotes, parseStashes, parseTags } from "./gitTypes";
import {
  agoText,
  branchText,
  byRemote,
  changeCount,
  fetchedText,
  filterArgs,
  filterLabel,
  filterSections,
  folderOf,
  groupByPrefix,
  mergeableBranches,
  nearEnd,
  operationText,
  orderedGitTabs,
  parseOpenGroups,
  refsSignature,
  trackText,
  visibleRange,
  addReadings,
  laneGap,
  metaLayout,
  NOTHING_MEASURED,
  rowAt,
  rowOffsets,
  treeWidth,
  visibleRows,
} from "./logic";
import { changeGroups } from "./ChangesTab";
import { countText, DETAIL_PANE, parentLabel, segmentPath } from "./HistoryTab";
import { clampPaneWidth } from "./paneWidth";
import { heldTop } from "./useCommitRows";

describe("git reply parsers", () => {
  it("reads a status and refuses a malformed one", () => {
    const status = parseGitStatus(statusReply({ operation: "merge", lastFetchSecs: 100 }))!;
    expect(status.branch).toBe("main");
    expect(status.operation).toBe("merge");
    expect(status.staged[0]!.kind).toBe("added");
    expect(parseGitStatus(null)).toBeNull();
    expect(() => parseGitStatus(statusReply({ operation: "bisect" }))).toThrow("operation");
    expect(() => parseGitStatus(statusReply({ staged: "x" }))).toThrow("not a list");
    expect(() => parseGitStatus(statusReply({ ahead: -1 }))).toThrow("count");
    expect(() => parseGitStatus([])).toThrow("not an object");
  });

  it("reads branches, history, details, diffs, remotes, stashes and tags", () => {
    expect(parseBranches(branchesReply())!.local[1]!.sessionWorktree).toBe(true);
    expect(parseLogPage(logReply())!.commits[1]!.parents).toHaveLength(2);
    expect(() => parseLogPage({ commits: [{ hash: 1 }], hasMore: false, capped: false })).toThrow("hash");
    const detail = parseCommitDetail({
      hash: "a",
      parents: [],
      author: "A",
      authorEmail: "a@x",
      authorDate: "d",
      committer: "A",
      commitDate: "d",
      message: "m",
      files: [{ path: "p", kind: "renamed" }],
      filesTruncated: false,
    });
    expect(detail!.files[0]!.kind).toBe("renamed");
    expect(parseGitFileDiff({ path: "p", body: { type: "binary" } })!.body).toEqual({ type: "binary" });
    expect(() => parseGitFileDiff({ path: "p", body: { type: "nope" } })).toThrow();
    expect(parseRemotes([{ name: "origin", fetchUrl: "u", pushUrl: null, github: { owner: "o", name: "r" }, pushBlock: null }])![0]!.github).toEqual({ owner: "o", name: "r" });
    expect(parseStashes([{ hash: "h", message: "m", branch: null, timestamp: "t", files: 2 }])![0]!.files).toBe(2);
    expect(parseTags([{ name: "v1", annotated: true, target: "t", date: "d", subject: "s" }])![0]!.annotated).toBe(true);
    expect(parseTags(null)).toBeNull();
  });
});

describe("header and row wording", () => {
  it("says how long ago in plain words", () => {
    expect(agoText(5)).toBe("just now");
    expect(agoText(60)).toBe("1 minute ago");
    expect(agoText(4 * 60)).toBe("4 minutes ago");
    expect(agoText(3 * 86400)).toBe("3 days ago");
    expect(agoText(400 * 86400)).toBe("1 year ago");
    expect(fetchedText(null, 0)).toBe("Never fetched");
    expect(fetchedText(1000, 1000 * 1000 + 120_000)).toBe("Fetched 2 minutes ago");
  });

  it("names the branch, a detached HEAD, or no commits", () => {
    const status = parseGitStatus(statusReply())!;
    expect(branchText(status)).toBe("main");
    expect(branchText({ ...status, branch: null })).toBe("Detached at 1111111");
    expect(branchText({ ...status, branch: null, head: null })).toBe("No commits yet");
  });

  it("describes a branch's tracking state", () => {
    expect(trackText({ upstream: null, upstreamGone: false, ahead: null, behind: null })).toBe("No upstream");
    expect(trackText({ upstream: "origin/x", upstreamGone: true, ahead: null, behind: null })).toBe("origin/x · upstream gone");
    expect(trackText({ upstream: "origin/x", upstreamGone: false, ahead: 0, behind: 0 })).toBe("origin/x · up to date");
    expect(trackText({ upstream: "origin/x", upstreamGone: false, ahead: 2, behind: 3 })).toBe("origin/x · 2 to push · 3 to pull");
    expect(operationText("cherryPick")).toBe("A cherry-pick is in progress.");
  });

  it("counts each changed file once and groups the lists", () => {
    const status = parseGitStatus(
      statusReply({
        staged: [{ path: "a", origPath: null, kind: "modified" }],
        unstaged: [{ path: "a", origPath: null, kind: "modified" }],
        conflicted: [{ path: "c", origPath: null, kind: "conflicted" }],
      }),
    )!;
    expect(changeCount(status)).toBe(3);
    const groups = changeGroups(status);
    expect(groups.map((g) => g.heading)).toEqual(["Conflicts", "Staged", "Not staged"]);
    expect(groups[2]!.rows.map((r) => `${r.source}:${r.entry.path}`)).toEqual(["unstaged:a", "untracked:notes.txt"]);
    expect(changeGroups(parseGitStatus(statusReply({ staged: [], unstaged: [], untracked: [] }))!)).toEqual([]);
  });

  it("groups remote branches by remote", () => {
    const remote = [
      { name: "origin/a", fullRef: "refs/remotes/origin/a", remote: "origin", head: "h", date: "d" },
      { name: "up/b", fullRef: "refs/remotes/up/b", remote: "up", head: "h", date: "d" },
      { name: "origin/c", fullRef: "refs/remotes/origin/c", remote: "origin", head: "h", date: "d" },
    ];
    expect(byRemote(remote).map(([name, list]) => [name, list.length])).toEqual([
      ["origin", 2],
      ["up", 1],
    ]);
  });
});

describe("branch groups", () => {
  const view = (names: string[]) =>
    groupByPrefix(names, (n) => n).map((e) => (e.kind === "branch" ? e.item.label : `${e.prefix}: ${e.items.map((i) => i.label).join(", ")}`));

  it("groups branches that share a prefix, after the branches on their own", () => {
    expect(view(["claude/b", "main", "session/x", "claude/a", "fix/one", "dev", "claude/deep/c", "session/y"])).toEqual([
      "main",
      "fix/one",
      "dev",
      "claude: b, a, deep/c",
      "session: x, y",
    ]);
  });

  it("leaves names with an empty prefix or an empty rest on their own", () => {
    expect(view(["/a", "/b", "x/", "x/"])).toEqual(["/a", "/b", "x/", "x/"]);
    expect(view([])).toEqual([]);
  });

  it("groups by the name it is given, so remote branches group without their remote", () => {
    const entries = groupByPrefix(["origin/claude/a", "origin/claude/b", "origin/main"], (n) => n.slice("origin/".length));
    expect(entries.map((e) => (e.kind === "branch" ? e.item.branch : `${e.prefix}:${e.items.map((i) => i.branch).join(",")}`))).toEqual([
      "origin/main",
      "claude:origin/claude/a,origin/claude/b",
    ]);
  });

  it("reads the stored open groups, and treats anything else as none open", () => {
    expect(parseOpenGroups('["local:claude", 3, "remote:origin:x"]')).toEqual(["local:claude", "remote:origin:x"]);
    expect(parseOpenGroups(null)).toEqual([]);
    expect(parseOpenGroups("{")).toEqual([]);
    expect(parseOpenGroups('{"a":1}')).toEqual([]);
  });
});

describe("history filter", () => {
  const branches = parseBranches(branchesReply());

  const view = (b: Parameters<typeof filterSections>[0], tags: Parameters<typeof filterSections>[1] = null) =>
    filterSections(b, tags).map((s) => ({
      title: s.title,
      rows: s.entries.map((e) => (e.kind === "choice" ? e.choice.value : `${e.id}: ${e.choices.map((c) => `${c.label}=${c.value}`).join(", ")}`)),
    }));

  it("offers all, current, then local and remote branches", () => {
    expect(view(branches)).toEqual([
      { title: null, rows: ["all", "current"] },
      { title: "Local branches", rows: ["refs/heads/main", "refs/heads/session/1"] },
      { title: "Remote branches on origin", rows: ["refs/remotes/origin/main"] },
    ]);
    expect(view(null)).toEqual([{ title: null, rows: ["all", "current"] }]);
  });

  it("puts branches that share a prefix in folders, as the Branches list does", () => {
    const reply = branchesReply();
    const local = (reply.local as Record<string, unknown>[])[1]!;
    reply.local = [
      ...(reply.local as unknown[]),
      { ...local, name: "session/2", fullRef: "refs/heads/session/2" },
      { ...local, name: "deps/a/b", fullRef: "refs/heads/deps/a/b" },
    ];
    reply.remote = [
      ...(reply.remote as unknown[]),
      { name: "origin/claude/x", fullRef: "refs/remotes/origin/claude/x", remote: "origin", head: "c".repeat(40), date: "2026-11-30T10:00:00Z" },
      { name: "origin/claude/y", fullRef: "refs/remotes/origin/claude/y", remote: "origin", head: "c".repeat(40), date: "2026-11-30T10:00:00Z" },
    ];
    const grouped = parseBranches(reply);
    expect(view(grouped)).toEqual([
      { title: null, rows: ["all", "current"] },
      {
        title: "Local branches",
        rows: ["refs/heads/main", "refs/heads/deps/a/b", "local:session: 1=refs/heads/session/1, 2=refs/heads/session/2"],
      },
      {
        title: "Remote branches on origin",
        rows: ["refs/remotes/origin/main", "remote:origin:claude: x=refs/remotes/origin/claude/x, y=refs/remotes/origin/claude/y"],
      },
    ]);
    const sections = filterSections(grouped, null);
    expect(folderOf(sections, "refs/heads/session/2")).toBe("local:session");
    expect(folderOf(sections, "refs/remotes/origin/claude/x")).toBe("remote:origin:claude");
    expect(folderOf(sections, "refs/heads/main")).toBeNull();
    expect(folderOf(sections, "all")).toBeNull();
  });

  it("puts every tag in one folder, after the branches, in the order read", () => {
    const tag = (name: string) => ({ name, annotated: true, target: "a".repeat(40), date: "2026-12-01T10:00:00Z", subject: name });
    const tags = [tag("v2"), tag("rel/v1")];
    expect(view(branches, tags).slice(-1)).toEqual([{ title: "Tags", rows: ["tags: v2=refs/tags/v2, rel/v1=refs/tags/rel/v1"] }]);
    expect(folderOf(filterSections(branches, tags), "refs/tags/v2")).toBe("tags");
    expect(view(branches, [])).toEqual(view(branches));
  });

  it("names the main branch a branch filter adds", () => {
    expect(filterLabel("all", branches)).toBe("All branches");
    expect(filterLabel("refs/heads/session/1", branches)).toBe("session/1 and main");
    expect(filterLabel("refs/heads/main", branches)).toBe("main");
    expect(filterLabel("refs/remotes/origin/main", branches)).toBe("origin/main and main");
    expect(filterLabel("refs/tags/rel/v1", branches)).toBe("Tag rel/v1");
  });

  it("turns a filter into git_log arguments", () => {
    expect(filterArgs("all")).toEqual({ scope: "all", branch: null });
    expect(filterArgs("current")).toEqual({ scope: "current", branch: null });
    expect(filterArgs("refs/heads/x")).toEqual({ scope: "branch", branch: "refs/heads/x" });
    expect(filterArgs("refs/tags/v1")).toEqual({ scope: "tag", branch: "refs/tags/v1" });
  });

  it("changes the refs signature only when a ref moves", () => {
    const status = parseGitStatus(statusReply());
    const a = refsSignature(status, branches);
    expect(refsSignature(status, parseBranches(branchesReply()))).toBe(a);
    const moved = parseBranches(branchesReply())!;
    moved.local[0]!.head = "9".repeat(40);
    expect(refsSignature(status, moved)).not.toBe(a);
  });

  it("explains how many commits show", () => {
    expect(countText({ commits: [], hasMore: true, capped: false, loading: false }, false)).toBe("Showing 0 · loads more as you scroll");
    expect(countText({ commits: [], hasMore: false, capped: true, loading: false }, true)).toBe(
      "Showing 0 · older commits are not shown · tree hidden while finding",
    );
  });

  it("names a parent by its branch when one points at it", () => {
    const commits = parseLogPage(logReply())!.commits;
    expect(parentLabel(commits[0]!.hash, commits)).toBe("2222222 (session/1)");
    expect(parentLabel(commits[2]!.hash, commits)).toBe("4444444");
  });
});

describe("windowing", () => {
  it("draws only the rows on screen, with some to spare", () => {
    expect(visibleRange(0, 280, 28, 1000, 5)).toEqual({ start: 0, end: 16 });
    expect(visibleRange(2800, 280, 28, 1000, 5)).toEqual({ start: 95, end: 116 });
    expect(visibleRange(1_000_000, 280, 28, 50, 5)).toEqual({ start: 50, end: 50 });
    expect(visibleRange(0, 280, 28, 0)).toEqual({ start: 0, end: 0 });
  });

  it("asks for the next page near the end", () => {
    expect(nearEnd(90, 100)).toBe(true);
    expect(nearEnd(50, 100)).toBe(false);
    expect(nearEnd(0, 0)).toBe(false);
  });

  it("draws straight lines in one lane and curves between lanes", () => {
    expect(segmentPath({ from: 0, to: 0, color: 0 }, "top", 28)).toBe("M 10 0 L 10 14");
    expect(segmentPath({ from: 1, to: 0, color: 0 }, "bottom", 28)).toBe("M 24 14 C 24 28, 10 14, 10 28");
  });
});

describe("rows of mixed heights", () => {
  const rows = ["a", "b", "c", "d"].map((hash) => ({ hash }));
  const offsets = rowOffsets(rows, new Map([["b", 100], ["d", 64], ["gone", 500]]));

  it("adds up measured heights, with one line for a row not measured", () => {
    expect(offsets).toEqual([0, 28, 128, 156, 220]);
    expect(rowOffsets([], new Map())).toEqual([0]);
  });

  it("finds the row at a position, held to the list", () => {
    expect([-5, 0, 27, 28, 127, 128, 156, 219, 220, 9999].map((y) => rowAt(offsets, y))).toEqual([0, 0, 0, 1, 1, 2, 3, 3, 3, 3]);
    expect(rowAt([0], 10)).toBe(-1);
  });

  it("draws the rows on screen, with some to spare", () => {
    expect(visibleRows(30, 50, offsets, 0)).toEqual({ start: 1, end: 2 });
    expect(visibleRows(30, 100, offsets, 1)).toEqual({ start: 0, end: 4 });
    expect(visibleRows(9999, 100, offsets, 0)).toEqual({ start: 3, end: 4 });
    expect(visibleRows(0, 100, [0])).toEqual({ start: 0, end: 0 });
  });

  it("keeps the widest row and each height, and starts again when what they were measured under changes", () => {
    const keys = { details: "d", width: "w", heights: "h" };
    const reading = (hash: string, height: number, width: number, detailsWidth = 50) => ({ hash, height, width, detailsWidth });
    const first = addReadings(NOTHING_MEASURED, keys, [reading("a", 40, 300), reading("b", 10, 900)]);
    expect(first).toMatchObject({ width: 900, detailsWidth: 50 });
    expect([...first.heights]).toEqual([["a", 40], ["b", 28]]);
    // Measuring the same or narrower rows changes nothing, so drawing settles.
    expect(addReadings(first, { ...keys }, [reading("a", 40, 200)])).toBe(first);
    expect(addReadings(first, keys, [reading("c", 0, 0, 0)])).toBe(first);
    const narrower = addReadings(first, { ...keys, heights: "h2" }, [reading("a", 80, 100)]);
    expect(narrower.width).toBe(900);
    expect([...narrower.heights]).toEqual([["a", 80]]);
    expect(addReadings(first, { ...keys, width: "w2" }, [reading("a", 40, 100, 20)])).toMatchObject({ width: 100, detailsWidth: 50 });
    expect(addReadings(first, { ...keys, details: "d2" }, [reading("a", 40, 100, 20)])).toMatchObject({ width: 900, detailsWidth: 20 });
  });
});

describe("heldTop", () => {
  const rows = (...hashes: string[]) => hashes.map((hash) => ({ ...parseLogPage(logReply())!.commits[0]!, hash }));
  const before = (heights: [string, number][]) => {
    const commits = rows("a", "b", "c", "d");
    return { commits, heights: new Map(heights), offsets: rowOffsets(commits, new Map(heights)) };
  };

  it("holds the first row on screen when rows above it grow or arrive", () => {
    const from = before([["c", 28]]);
    expect(heldTop(from, from.commits, [0, 100, 128, 156, 184], 60, 100)).toBe(132);
    expect(heldTop(from, rows("new", "a", "b", "c", "d"), [0, 28, 56, 84, 112, 140], 60, 100)).toBe(88);
  });

  it("holds the first measured row when the one at the top may still grow", () => {
    const from = before([["c", 28]]);
    // "b" crosses the top edge and grows by 72. "c" stays where it was.
    expect(heldTop(from, from.commits, [0, 28, 128, 156, 184], 30, 100)).toBe(102);
    // Nothing on screen is measured, so the row at the top is held.
    expect(heldTop(from, from.commits, [0, 28, 128, 156, 184], 30, 20)).toBe(30);
  });

  it("keeps half of a row that got shorter, and holds nothing at the very top or when the row is gone", () => {
    const tall = before([["b", 100]]);
    expect(heldTop(tall, tall.commits, [0, 28, 56, 84, 112], 120, 100)).toBe(42);
    expect(heldTop(tall, rows("new", "a"), [0, 28, 56], 0, 100)).toBeNull();
    expect(heldTop(tall, rows("x"), [0, 28], 120, 100)).toBeNull();
  });
});

describe("room in a History row", () => {
  it("moves lanes closer when a tree would take too much of the list", () => {
    expect(laneGap(3, 800)).toBe(14);
    expect(laneGap(1, 10)).toBe(14);
    expect(laneGap(60, 0)).toBe(14);
    expect(treeWidth(60, laneGap(60, 800))).toBeCloseTo(320);
    expect(treeWidth(0, 14)).toBe(20);
  });

  it("shrinks the author, then hides it, and moves the time and hash only when nothing else is left to give", () => {
    expect(metaLayout(0, 48, 170)).toEqual({ beside: true, authorMax: 170 });
    expect(metaLayout(800, 48, 170)).toEqual({ beside: true, authorMax: 170 });
    expect(metaLayout(451, 48, 170)).toEqual({ beside: true, authorMax: 113 });
    expect(metaLayout(370, 48, 170)).toEqual({ beside: true, authorMax: 0 });
    expect(metaLayout(298, 48, 170)).toEqual({ beside: true, authorMax: 0 });
    expect(metaLayout(297, 48, 170)).toEqual({ beside: false, authorMax: 170 });
  });
});

describe("clampPaneWidth", () => {
  it("keeps a width inside the minimum and 60% of the area", () => {
    expect(clampPaneWidth(520, 2000, DETAIL_PANE)).toBe(520);
    expect(clampPaneWidth(100, 2000, DETAIL_PANE)).toBe(280);
    expect(clampPaneWidth(1500, 2000, DETAIL_PANE)).toBe(1200);
  });

  it("lets the minimum win when the area is narrow", () => {
    expect(clampPaneWidth(520, 300, DETAIL_PANE)).toBe(280);
  });
});

describe("tab order", () => {
  it("puts Changes first and History second when there are changes", () => {
    expect(orderedGitTabs(2).map((t) => t.id)).toEqual(["changes", "history", "branches", "remotes", "stashes", "tags", "tools"]);
  });

  it("puts History first and Changes second when there are no changes", () => {
    expect(orderedGitTabs(0).map((t) => t.id)).toEqual(["history", "changes", "branches", "remotes", "stashes", "tags", "tools"]);
  });
});

describe("mergeableBranches", () => {
  const branch = (name: string) => ({ kind: "branch" as const, name, fullRef: `refs/heads/${name}`, head: false });
  const remote = { kind: "remote" as const, name: "origin/feature", fullRef: "refs/remotes/origin/feature", head: false };
  const tag = { kind: "tag" as const, name: "v1", fullRef: "refs/tags/v1", head: false };

  it("offers the local branches at a commit, but not the current branch", () => {
    expect(mergeableBranches([branch("main"), branch("feature"), branch("fix/x")], "main")).toEqual(["feature", "fix/x"]);
  });

  it("leaves out remote branches and tags, which the engine cannot merge", () => {
    expect(mergeableBranches([remote, tag, branch("feature")], "main")).toEqual(["feature"]);
  });

  it("offers nothing when HEAD is detached", () => {
    expect(mergeableBranches([branch("feature")], null)).toEqual([]);
  });
});
