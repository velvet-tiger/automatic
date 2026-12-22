import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MutableRefObject } from "react";
import type { LogCommit } from "./gitTypes";
import {
  addReadings,
  HISTORY_ROW_HEIGHT,
  laneGap,
  metaLayout,
  NOTHING_MEASURED,
  rowAt,
  rowOffsets,
  treeWidth,
  visibleRange,
  visibleRows,
  type MeasuredRows,
  type MeasureKeys,
  type RowReading,
} from "./logic";

/** A drawn state of the list: where each row was. */
interface Drawn {
  commits: LogCommit[];
  offsets: number[];
  heights: ReadonlyMap<string, number>;
  wrap: boolean;
}

/** Padding beside the time and hash, in pixels, as the row's classes set it. */
const DETAILS_PADDING = 20;

/** Milliseconds after the last scroll event until the user counts as done scrolling. */
const SCROLL_IDLE_MS = 150;

interface CommitRowsInput {
  commits: LogCommit[];
  /** The lanes the tree needs, or null while no tree shows. */
  lanes: number | null;
  wrap: boolean;
  /** Set to a function that scrolls the list to the commit at an index. */
  scrollToRef: MutableRefObject<((index: number) => void) | null>;
}

/**
 * Where to scroll so the list looks the same after `before` becomes the
 * rows at `offsets`, given that it is at `top` now. It holds the first row
 * on screen whose real height was known, since a row not measured yet may
 * grow, or else the first row on screen. Null when nothing needs holding:
 * at the very top, where new commits should show, or when the row is gone.
 */
export function heldTop(before: Pick<Drawn, "commits" | "offsets" | "heights">, commits: LogCommit[], offsets: number[], top: number, viewport: number): number | null {
  if (top <= 0 || before.commits.length === 0) return null;
  const first = rowAt(before.offsets, top);
  let held = first;
  while (held < before.commits.length && before.offsets[held]! < top + viewport && !before.heights.has(before.commits[held]!.hash)) held++;
  if (held >= before.commits.length || before.offsets[held]! >= top + viewport) held = first;
  const index = commits.findIndex((c) => c.hash === before.commits[held]!.hash);
  if (index === -1) return null;
  const height = offsets[index + 1]! - offsets[index]!;
  const delta = top - before.offsets[held]!;
  // A row that got shorter could end above the box, so keep at least half of it in view.
  const shorter = height < before.offsets[held + 1]! - before.offsets[held]!;
  return Math.max(0, offsets[index]! + (shorter ? Math.min(delta, height / 2) : delta));
}

/**
 * The natural sizes of the rows drawn in `list`. The time and hash never
 * shrink, and while text does not wrap neither does the message, so these
 * widths do not depend on the list's width.
 */
function readRows(list: Element, wrap: boolean): RowReading[] {
  const readings: RowReading[] = [];
  for (const row of list.querySelectorAll<HTMLElement>("li[data-hash]")) {
    const text = row.querySelector<HTMLElement>("[data-cell=text]");
    const meta = row.querySelector<HTMLElement>("[data-cell=meta]");
    const details = row.querySelector<HTMLElement>("[data-cell=details]");
    if (text === null || meta === null || details === null) continue;
    const detailsWidth = details.getBoundingClientRect().width;
    readings.push({
      hash: row.dataset.hash!,
      height: wrap ? text.offsetHeight : 0,
      width: wrap ? 0 : Math.ceil(text.getBoundingClientRect().width + meta.getBoundingClientRect().width),
      detailsWidth: detailsWidth === 0 ? 0 : Math.ceil(detailsWidth) + DETAILS_PADDING,
    });
  }
  return readings;
}

/**
 * The geometry of the History list: which rows to draw and where, how wide
 * the list must be to hold the widest row drawn so far, and the scroll
 * position that keeps the first visible commit still when rows change
 * height. Rows are measured after each draw and when a cell changes size.
 * No choice made here may change a size it was made from, or measuring
 * would never settle: the box always keeps its vertical scrollbar's width,
 * and only the box's width and the time and hash decide the layout.
 * A size of 0, as a test page without layout gives, counts as unmeasured.
 */
export function useCommitRows({ commits, lanes, wrap, scrollToRef }: CommitRowsInput) {
  const box = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [view, setView] = useState({ width: 0, height: 0 });
  const [measured, setMeasured] = useState<MeasuredRows>(NOTHING_MEASURED);

  const gap = laneGap(lanes ?? 0, view.width);
  const tree = lanes === null ? 0 : treeWidth(lanes, gap);
  const { beside, authorMax } = metaLayout(view.width, tree, measured.detailsWidth);

  /** Measures the box and the drawn rows. Returns whether that matched what this draw used. */
  const measure = (): boolean => {
    const el = box.current;
    if (el === null) return true;
    const { clientWidth: width, clientHeight: height } = el;
    const content = `${wrap}|${lanes !== null}`;
    const keys: MeasureKeys = { details: content, width: `${content}|${beside}|${authorMax}`, heights: `${content}|${beside}|${authorMax}|${width}|${tree}` };
    const readings = readRows(el, wrap);
    setView((v) => (v.width === width && v.height === height ? v : { width, height }));
    setMeasured((m) => addReadings(m, keys, readings));
    return view.width === width && view.height === height && addReadings(measured, keys, readings) === measured;
  };
  const latestMeasure = useRef(measure);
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

  /** The commit a jump is heading for, until the rows around it are measured. */
  const [jump, setJump] = useState<string | null>(null);
  const drawn = useRef<Drawn>({ commits, offsets, heights, wrap });

  /**
   * Pixels every row is drawn below its offset. WebKit scrolls off the main
   * thread, so setting `scrollTop` while the user scrolls drops part of their
   * scroll. Until they stop, a change of height above the view moves the rows
   * by this much instead.
   */
  const [shift, setShift] = useState(0);
  const [scrolling, setScrolling] = useState(false);
  const idle = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(idle.current), []);
  /** Where the list last scrolled itself, so the event that follows is not taken for the user's. */
  const placed = useRef(0);

  /** Whether the user's last scroll reached the end of the list. */
  const atEnd = useRef(false);

  /** Scrolls to `top` in the rows' own offsets and draws them there. */
  const place = useCallback((el: HTMLElement, top: number) => {
    if (Math.abs(el.scrollTop - top) >= 1) el.scrollTop = top;
    placed.current = el.scrollTop;
    setScrollTop(el.scrollTop);
    setShift(0);
  }, []);

  useLayoutEffect(() => {
    const before = drawn.current;
    drawn.current = { commits, offsets, heights, wrap };
    const el = box.current;
    if (el === null) return;
    const target = jump === null ? -1 : commits.findIndex((c) => c.hash === jump);
    if (target !== -1) {
      // Rows between here and the commit may still grow, so aim for it again after each change.
      place(el, Math.max(0, offsets[target]! - el.clientHeight / 2));
      return;
    }
    const changed = before.offsets !== offsets || before.wrap !== wrap;
    // The box can have scrolled since its last scroll event, so start from where it is now. The one
    // exception is a list that just got shorter, where the browser has already moved the box to the new end.
    const end = Math.max(0, offsets[commits.length]! - el.clientHeight);
    const clamped = el.scrollTop >= end - 1 && scrollTop > el.scrollTop;
    const live = clamped ? scrollTop : el.scrollTop;
    if (before.commits !== commits) atEnd.current = false;
    // The shift must not keep the user from either end. Once the box reaches one, or the rows run out before
    // it does, the list shows that end, however much its rows grow.
    let edge: number | null = null;
    if (scrolling && (live <= 0 || live < shift)) edge = 0;
    else if (scrolling && (atEnd.current || live - shift > end)) edge = end;
    if (!changed && edge === null && (scrolling || shift === 0)) return;
    const top = edge ?? heldTop(before, commits, offsets, live - shift, el.clientHeight) ?? live - shift;
    if (scrolling && before.wrap === wrap) {
      setScrollTop(live);
      setShift(live - top);
    } else place(el, Math.max(0, top));
  }, [commits, offsets, heights, wrap, scrollTop, shift, scrolling, jump, place]);

  // Every draw can bring in rows not measured yet. An unchanged measurement keeps the state, so this settles.
  useLayoutEffect(() => {
    latestMeasure.current = measure;
    const settled = measure();
    // A jump ends once nothing moves any more. From then on the list holds the position it reached.
    if (settled && jump !== null && box.current?.scrollTop === scrollTop) setJump(null);
  });

  useEffect(() => {
    scrollToRef.current = (index: number) => setJump(commits[index]?.hash ?? null);
    return () => {
      scrollToRef.current = null;
    };
  }, [scrollToRef, commits]);

  const onScroll = () => {
    const el = box.current;
    if (el === null) return;
    const top = el.scrollTop;
    setScrollTop(top);
    // Rows drawn lower than their offsets make the box that much taller. The last pixel allows for rounding.
    atEnd.current = top >= offsets[commits.length]! + Math.max(0, shift) - el.clientHeight - 1;
    if (top === placed.current) return;
    setScrolling(true);
    clearTimeout(idle.current);
    idle.current = setTimeout(() => setScrolling(false), SCROLL_IDLE_MS);
  };

  const range = wrap ? visibleRows(scrollTop - shift, view.height, offsets) : visibleRange(scrollTop - shift, view.height, HISTORY_ROW_HEIGHT, commits.length);
  return {
    box,
    onScroll,
    observe,
    range,
    offsets,
    shift,
    gap,
    tree,
    metaBeside: beside,
    authorMax,
    /** The most the author, time and hash can cover at the right. */
    metaWidth: measured.detailsWidth + authorMax,
    /** The width the widest row drawn so far needs. 0 while text wraps, as rows then fit the box. */
    contentWidth: wrap || measured.width === 0 ? 0 : tree + measured.width,
  };
}
