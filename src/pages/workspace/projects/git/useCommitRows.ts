import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from "react";
import type { LogCommit } from "./gitTypes";
import {
  addReadings,
  hasRoomForMeta,
  HISTORY_ROW_HEIGHT,
  laneGap,
  NOTHING_MEASURED,
  rowAt,
  rowOffsets,
  treeWidth,
  visibleRange,
  visibleRows,
  type MeasuredRows,
  type RowReading,
} from "./logic";

/** A commit held still while the rows around it change height. */
interface Anchor {
  hash: string;
  /** How far the box's top edge is below the commit's top edge, in pixels. Negative when the commit is lower. */
  delta: number;
  /** The commit's row height when it was anchored. */
  height: number;
}

interface CommitRowsInput {
  commits: LogCommit[];
  /** The lanes the tree needs, or null while no tree shows. */
  lanes: number | null;
  wrap: boolean;
  /** Set to a function that scrolls the list to the commit at an index. */
  scrollToRef: MutableRefObject<((index: number) => void) | null>;
}

/** The commit whose row crosses the box's top edge, or null at the very top, where new commits should show. */
function firstVisible(commits: LogCommit[], offsets: number[], scrollTop: number): Anchor | null {
  if (scrollTop <= 0 || commits.length === 0) return null;
  const index = rowAt(offsets, scrollTop);
  return { hash: commits[index]!.hash, delta: scrollTop - offsets[index]!, height: offsets[index + 1]! - offsets[index]! };
}

/** The scroll position that keeps `anchor` in place, or null when its commit is gone. */
function anchoredTop(anchor: Anchor, commits: LogCommit[], offsets: number[]): number | null {
  const index = commits.findIndex((c) => c.hash === anchor.hash);
  if (index === -1) return null;
  const height = offsets[index + 1]! - offsets[index]!;
  // A row that got shorter could end above the box, so keep at least half of it in view.
  const delta = height === anchor.height ? anchor.delta : Math.min(anchor.delta, height / 2);
  return Math.max(0, offsets[index]! + delta);
}

/** The natural sizes of the rows drawn in `list`. Only the cells are read, whose sizes do not depend on the list's width while text does not wrap. */
function readRows(list: Element, wrap: boolean): RowReading[] {
  const readings: RowReading[] = [];
  for (const row of list.querySelectorAll<HTMLElement>("li[data-hash]")) {
    const text = row.querySelector<HTMLElement>("[data-cell=text]");
    const meta = row.querySelector<HTMLElement>("[data-cell=meta]");
    if (text === null || meta === null) continue;
    const metaWidth = meta.getBoundingClientRect().width;
    readings.push({
      hash: row.dataset.hash!,
      height: wrap ? text.offsetHeight : 0,
      width: wrap ? 0 : Math.ceil(text.getBoundingClientRect().width + metaWidth),
      metaWidth: Math.ceil(metaWidth),
    });
  }
  return readings;
}

/**
 * The geometry of the History list: which rows to draw and where, how wide
 * the list must be to hold the widest row drawn so far, and the scroll
 * position that keeps the first visible commit still when rows change
 * height. Rows are measured after each draw and when a cell changes size.
 * A size of 0, as a test page without layout gives, counts as unmeasured.
 */
export function useCommitRows({ commits, lanes, wrap, scrollToRef }: CommitRowsInput) {
  const box = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [view, setView] = useState({ width: 0, height: 0 });
  const [measured, setMeasured] = useState<MeasuredRows>(NOTHING_MEASURED);

  const gap = laneGap(lanes ?? 0, view.width);
  const tree = lanes === null ? 0 : treeWidth(lanes, gap);
  const roomForMeta = hasRoomForMeta(view.width, tree, measured.metaWidth);

  const measure = () => {
    const el = box.current;
    if (el === null) return;
    const { clientWidth: width, clientHeight: height } = el;
    setView((v) => (v.width === width && v.height === height ? v : { width, height }));
    const widthsKey = `${wrap}|${lanes !== null}`;
    const heightsKey = `${widthsKey}|${width}|${tree}|${roomForMeta}`;
    const readings = readRows(el, wrap);
    setMeasured((m) => addReadings(m, widthsKey, heightsKey, readings));
  };
  const latestMeasure = useRef(measure);
  // Every draw can bring in rows not measured yet. An unchanged measurement keeps the state, so this settles.
  useLayoutEffect(() => {
    latestMeasure.current = measure;
    measure();
  });

  const [observer] = useState(() => (typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => latestMeasure.current())));
  /** A ref for each element whose size matters: the box and the rows' cells. */
  const observe = useCallback(
    (el: HTMLElement) => {
      observer?.observe(el);
      return () => observer?.unobserve(el);
    },
    [observer],
  );
  useLayoutEffect(() => (box.current === null ? undefined : observe(box.current)), [observe]);
  useEffect(() => {
    const onResize = () => latestMeasure.current();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const heights = wrap ? measured.heights : NOTHING_MEASURED.heights;
  const offsets = useMemo(() => rowOffsets(commits, heights), [commits, heights]);

  const anchor = useRef<Anchor | null>(null);
  /** Where the list last scrolled itself, so the event that follows is not taken for the user's. */
  const placed = useRef<number | null>(null);
  const drawn = useRef({ commits, offsets, wrap });

  const place = useCallback((top: number) => {
    const el = box.current;
    if (el === null) return;
    if (Math.abs(el.scrollTop - top) >= 1) el.scrollTop = top;
    placed.current = el.scrollTop;
    setScrollTop(el.scrollTop);
  }, []);

  useLayoutEffect(() => {
    const before = drawn.current;
    drawn.current = { commits, offsets, wrap };
    if (before.offsets === offsets && before.wrap === wrap) return;
    // After a jump the anchor is the commit jumped to. Switching wrap holds the first visible commit instead.
    if (before.wrap !== wrap) anchor.current = firstVisible(before.commits, before.offsets, scrollTop);
    if (anchor.current === null) return;
    const top = anchoredTop(anchor.current, commits, offsets);
    if (top === null) anchor.current = firstVisible(commits, offsets, scrollTop);
    else place(top);
  }, [commits, offsets, wrap, scrollTop, place]);

  useEffect(() => {
    scrollToRef.current = (index: number) => {
      const el = box.current;
      const commit = commits[index];
      if (el === null || commit === undefined) return;
      const height = offsets[index + 1]! - offsets[index]!;
      // Rows near the commit may not be measured yet. Anchoring to it keeps it in view as they grow.
      const target = { hash: commit.hash, delta: -el.clientHeight / 2, height };
      anchor.current = target;
      place(Math.max(0, offsets[index]! + target.delta));
    };
    return () => {
      scrollToRef.current = null;
    };
  }, [scrollToRef, commits, offsets, place]);

  const onScroll = () => {
    const top = box.current?.scrollTop ?? 0;
    setScrollTop(top);
    if (top === placed.current) return;
    placed.current = null;
    anchor.current = firstVisible(commits, offsets, top);
  };

  const range = wrap ? visibleRows(scrollTop, view.height, offsets) : visibleRange(scrollTop, view.height, HISTORY_ROW_HEIGHT, commits.length);
  return {
    box,
    onScroll,
    observe,
    range,
    offsets,
    gap,
    tree,
    roomForMeta,
    metaWidth: measured.metaWidth,
    /** The width the widest row drawn so far needs. 0 while text wraps, as rows then fit the box. */
    contentWidth: wrap || measured.width === 0 ? 0 : tree + measured.width,
  };
}
