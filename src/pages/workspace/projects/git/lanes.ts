/**
 * The History tree's lane layout: which column each commit sits in, and the
 * lines each row draws. Pure, so it is tested without a renderer.
 *
 * Commits come newest first in `git log --topo-order`, so every child comes
 * before its parents. The layout walks them once and keeps a list of open
 * lanes. Each open lane waits for one commit: the parent the line above it
 * leads to.
 *
 * - A commit takes the lowest lane waiting for it. A commit no lane waits
 *   for is a branch tip, and starts a lane in the first free column.
 * - Other lanes waiting for the same commit are children that forked from
 *   it. Their lines curve into it, and those lanes close.
 * - The commit's lane then waits for its first parent. Each further parent
 *   of a merge joins the lane already waiting for it, or opens a new lane.
 * - A root commit closes its lane. A closed lane is free for the next tip,
 *   so the tree stays narrow.
 * - A parent outside the loaded commits keeps its lane open to the bottom
 *   of the last row, so the line runs off the page and resumes when the
 *   next page loads.
 *
 * Each row's lines are split at the commit's dot: `top` runs from the row's
 * top edge to the middle, and `bottom` from the middle to the bottom edge.
 * A lane that only passes through the row draws in both halves.
 */

/** A commit as the layout needs it. */
export interface LaneCommit {
  hash: string;
  /** First parent first. Empty for a root commit. */
  parents: readonly string[];
}

/** One line in half a row, from lane `from` to lane `to`. */
export interface LaneSegment {
  from: number;
  to: number;
  /** The colour index of the lane the line belongs to. */
  color: number;
}

/** What one row of the tree draws. */
export interface LaneRow {
  /** The column of the commit's dot. */
  lane: number;
  /** The colour index of the commit's lane. */
  color: number;
  /** Lines from the row's top edge to its middle. */
  top: LaneSegment[];
  /** Lines from the row's middle to its bottom edge. */
  bottom: LaneSegment[];
  /** The commit has more than one parent. */
  merge: boolean;
}

export interface LaneLayout {
  rows: LaneRow[];
  /** The number of columns the widest row uses. */
  width: number;
}

/** An open lane: the commit it waits for and its colour. */
interface OpenLane {
  waitsFor: string;
  color: number;
  /** False for the lane kept for `first` until that commit is reached, so no line leads into it from above. */
  drawn: boolean;
}

/**
 * Lay out `commits`, given newest first in topological order.
 *
 * @param commits the loaded history
 * @param first a commit, such as HEAD's, whose line should take the first
 *   column even when other branch tips come before it. Ignored when it is
 *   not among `commits`.
 * @returns one row per commit, in the same order
 */
export function layoutLanes(commits: readonly LaneCommit[], first: string | null = null): LaneLayout {
  const lanes: (OpenLane | null)[] = [];
  let nextColor = 0;
  const open = (waitsFor: string, drawn = true): number => {
    const free = lanes.indexOf(null);
    const lane: OpenLane = { waitsFor, color: nextColor++, drawn };
    if (free >= 0) {
      lanes[free] = lane;
      return free;
    }
    lanes.push(lane);
    return lanes.length - 1;
  };
  if (first !== null && commits.some((c) => c.hash === first)) open(first, false);

  const rows: LaneRow[] = [];
  let width = 0;
  for (const commit of commits) {
    const top: LaneSegment[] = [];
    const bottom: LaneSegment[] = [];

    // Lanes that lead into this commit, and lanes that pass by it.
    const into: number[] = [];
    lanes.forEach((lane, index) => {
      if (lane === null) return;
      if (lane.waitsFor === commit.hash) into.push(index);
    });
    const lane = into.length > 0 ? into[0]! : open(commit.hash);
    const color = lanes[lane]!.color;
    for (const index of into) {
      if (lanes[index]!.drawn) top.push({ from: index, to: lane, color: lanes[index]!.color });
    }
    for (const index of into.slice(1)) lanes[index] = null;
    lanes.forEach((other, index) => {
      if (other === null || !other.drawn || index === lane || into.includes(index)) return;
      top.push({ from: index, to: index, color: other.color });
      bottom.push({ from: index, to: index, color: other.color });
    });

    // The commit's lane follows its first parent. Further parents join a
    // lane already waiting for them, or open one.
    const [firstParent, ...otherParents] = commit.parents;
    if (firstParent === undefined) {
      lanes[lane] = null;
    } else {
      lanes[lane] = { waitsFor: firstParent, color, drawn: true };
      bottom.push({ from: lane, to: lane, color });
    }
    for (const parent of otherParents) {
      const waiting = lanes.findIndex((l) => l !== null && l.waitsFor === parent);
      const target = waiting >= 0 ? waiting : open(parent);
      const joined = lanes[target]!;
      // The curve alone starts a newly opened lane, or the kept first lane.
      // A straight line in the same half would start at the dot's height and
      // poke above the curve.
      bottom.push({ from: lane, to: target, color: joined.color });
      joined.drawn = true;
    }

    const used = Math.max(lane, ...top.map((s) => Math.max(s.from, s.to)), ...bottom.map((s) => Math.max(s.from, s.to))) + 1;
    width = Math.max(width, used);
    // Closed lanes at the end take no column.
    while (lanes.length > 0 && lanes[lanes.length - 1] === null) lanes.pop();
    rows.push({ lane, color, top, bottom: dedupe(bottom), merge: commit.parents.length > 1 });
  }
  return { rows, width };
}

/** `segments` without repeats, first one kept. */
function dedupe(segments: LaneSegment[]): LaneSegment[] {
  const seen = new Set<string>();
  return segments.filter((s) => {
    const key = `${s.from}:${s.to}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
}
