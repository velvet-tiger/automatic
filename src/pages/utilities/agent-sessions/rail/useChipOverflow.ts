import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { fitChipCountWithMore } from "../../../../lib/contextRail";

/** Space between two chips, matching `gap-1`. */
const CHIP_GAP = 4;

/** The elements `useChipOverflow` measures. Attach each ref in the rail. */
export interface ChipOverflowRefs {
  /** The rail, watched for size changes. */
  root: RefObject<HTMLDivElement | null>;
  /** The box the chips sit in. Its width is the space available. */
  box: RefObject<HTMLDivElement | null>;
  /** An invisible row holding a copy of every chip, then a bare "⋯" and a "⋯ N more" button. */
  measure: RefObject<HTMLDivElement | null>;
  /** The "more" button. */
  more: RefObject<HTMLButtonElement | null>;
}

/**
 * How many chips fit in the rail, measured after every render and when the
 * rail changes size. The measuring row's last two children are the "more"
 * button at its bare and its wide width; the others are the chips.
 *
 * `sharesRow`: the rail shares its row with other content, so its chip box
 * can shrink to nothing. The space is then counted with the "more" button
 * included, which stays the same when the button changes width. Counting the
 * box alone would flip between "no width" and "no room" on every render.
 */
export function useChipOverflow(sharesRow: boolean): [number, ChipOverflowRefs] {
  const [fit, setFit] = useState<number>(Number.MAX_SAFE_INTEGER);
  const root = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const measure = useRef<HTMLDivElement>(null);
  const more = useRef<HTMLButtonElement>(null);

  const remeasure = () => {
    if (!box.current || !measure.current) return;
    const widths = Array.from(measure.current.children, (el) => (el as HTMLElement).offsetWidth);
    const wideMore = widths.pop() ?? 0;
    const bareMore = widths.pop() ?? 0;
    const boxWidth = box.current.clientWidth;
    const moreWidth = more.current?.offsetWidth ?? 0;
    // Neither has a width until the row is laid out. fitChipCount shows every chip then.
    const available = sharesRow && boxWidth + moreWidth > 0 ? boxWidth + CHIP_GAP + moreWidth : boxWidth;
    const next = fitChipCountWithMore(widths, available, bareMore, wideMore, CHIP_GAP);
    setFit((prev) => (prev === next ? prev : next));
  };
  const latest = useRef(remeasure);
  latest.current = remeasure;

  useLayoutEffect(() => latest.current());

  useEffect(() => {
    const el = root.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => latest.current());
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  return [fit, { root, box, measure, more }];
}
