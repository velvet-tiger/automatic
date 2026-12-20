import { describe, expect, it } from "vitest";
import { layoutLanes, type LaneCommit, type LaneSegment } from "./lanes";

/** Commits from `hash:parent,parent` strings, newest first. */
function history(...lines: string[]): LaneCommit[] {
  return lines.map((line) => {
    const [hash, parents = ""] = line.split(":");
    return { hash: hash!, parents: parents === "" ? [] : parents.split(",") };
  });
}

/** The segments as `from>to` strings, for short assertions. */
function lines(segments: readonly LaneSegment[]): string[] {
  return segments.map((s) => `${s.from}>${s.to}`).sort();
}

describe("layoutLanes", () => {
  it("keeps a linear history in one lane", () => {
    const { rows, width } = layoutLanes(history("c:b", "b:a", "a:"));
    expect(rows.map((r) => r.lane)).toEqual([0, 0, 0]);
    expect(width).toBe(1);
    expect(lines(rows[0]!.top)).toEqual([]);
    expect(lines(rows[0]!.bottom)).toEqual(["0>0"]);
    expect(lines(rows[1]!.top)).toEqual(["0>0"]);
    // A root commit ends its lane.
    expect(lines(rows[2]!.bottom)).toEqual([]);
    expect(new Set(rows.map((r) => r.color)).size).toBe(1);
  });

  it("joins two branch tips where they forked", () => {
    // main: m2 -> base; feature: f1 -> base.
    const { rows, width } = layoutLanes(history("m2:base", "f1:base", "base:"));
    expect(rows.map((r) => r.lane)).toEqual([0, 1, 0]);
    expect(width).toBe(2);
    expect(lines(rows[1]!.top)).toEqual(["0>0"]);
    expect(lines(rows[1]!.bottom)).toEqual(["0>0", "1>1"]);
    // Both lanes curve into the fork point.
    expect(lines(rows[2]!.top)).toEqual(["0>0", "1>0"]);
    expect(rows[1]!.color).not.toBe(rows[0]!.color);
  });

  it("opens a lane for a merge's second parent and closes it at the fork", () => {
    const { rows } = layoutLanes(history("m:a,f", "f:b", "a:b", "b:"));
    expect(rows[0]!.merge).toBe(true);
    expect(rows[0]!.lane).toBe(0);
    expect(lines(rows[0]!.bottom)).toEqual(["0>0", "0>1"]);
    expect(rows[1]!.lane).toBe(1);
    expect(rows[2]!.lane).toBe(0);
    expect(lines(rows[3]!.top)).toEqual(["0>0", "1>0"]);
    // The merge line takes the merged branch's colour.
    const mergeLine = rows[0]!.bottom.find((s) => s.from === 0 && s.to === 1)!;
    expect(mergeLine.color).toBe(rows[1]!.color);
  });

  it("lays out an octopus merge with one lane per extra parent", () => {
    const { rows, width } = layoutLanes(history("o:a,b,c", "a:r", "b:r", "c:r", "r:"));
    expect(rows[0]!.merge).toBe(true);
    expect(lines(rows[0]!.bottom)).toEqual(["0>0", "0>1", "0>2"]);
    expect(rows.slice(1, 4).map((r) => r.lane)).toEqual([0, 1, 2]);
    expect(lines(rows[4]!.top)).toEqual(["0>0", "1>0", "2>0"]);
    expect(width).toBe(3);
  });

  it("joins a merge parent to the lane already waiting for it", () => {
    // f2's lane waits for f1, and the merge's second parent is f1 too.
    const { rows } = layoutLanes(history("f2:f1", "m:a,f1", "f1:a", "a:"));
    expect(rows[0]!.lane).toBe(0);
    expect(rows[1]!.lane).toBe(1);
    expect(lines(rows[1]!.bottom)).toEqual(["0>0", "1>0", "1>1"]);
    expect(rows[2]!.lane).toBe(0);
  });

  it("reuses a lane once its branch has ended", () => {
    // Branch x ends at its own root; a later tip takes its column.
    const { rows, width } = layoutLanes(history("m3:m2", "x1:", "m2:m1", "y1:m1", "m1:"));
    expect(rows[1]!.lane).toBe(1);
    expect(lines(rows[1]!.bottom)).toEqual(["0>0"]);
    expect(rows[3]!.lane).toBe(1);
    expect(width).toBe(2);
  });

  it("runs a lane off the bottom when a parent is not loaded", () => {
    const { rows } = layoutLanes(history("c:b", "b:a"));
    expect(lines(rows[1]!.bottom)).toEqual(["0>0"]);
    const merge = layoutLanes(history("m:a,x", "a:z"));
    // The second parent x is on a later page: its lane stays open.
    expect(lines(merge.rows[1]!.bottom)).toEqual(["0>0", "1>1"]);
  });

  it("gives each root its own line in a history with several roots", () => {
    const { rows } = layoutLanes(history("m:a,b", "a:", "b:"));
    expect(rows.map((r) => r.lane)).toEqual([0, 0, 1]);
    expect(lines(rows[1]!.bottom)).toEqual(["1>1"]);
    expect(lines(rows[2]!.top)).toEqual(["1>1"]);
    expect(lines(rows[2]!.bottom)).toEqual([]);
  });

  it("keeps the first column for a chosen commit even when other tips come first", () => {
    const { rows } = layoutLanes(history("s1:h", "h:base", "base:"), "h");
    expect(rows[0]!.lane).toBe(1);
    // No line leads into the kept column from above HEAD.
    expect(lines(rows[0]!.top)).toEqual([]);
    expect(lines(rows[0]!.bottom)).toEqual(["1>1"]);
    expect(rows[1]!.lane).toBe(0);
    expect(lines(rows[1]!.top)).toEqual(["1>0"]);
    expect(layoutLanes(history("a:"), "missing").rows[0]!.lane).toBe(0);
  });

  it("starts a merged lane with the curve alone, so no line pokes above it", () => {
    // The second parent h takes the kept first column, which has no line yet.
    const { rows } = layoutLanes(history("m:x,h", "h:base", "x:base", "base:"), "h");
    expect(rows[0]!.lane).toBe(1);
    expect(lines(rows[0]!.bottom)).toEqual(["1>0", "1>1"]);
    expect(rows[1]!.lane).toBe(0);
    expect(lines(rows[1]!.top)).toEqual(["0>0", "1>1"]);
  });

  it("lays out nothing for no commits", () => {
    expect(layoutLanes([])).toEqual({ rows: [], width: 0 });
  });
});
