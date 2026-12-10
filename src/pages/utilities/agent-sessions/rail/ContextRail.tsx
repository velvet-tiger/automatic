import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AlertCircle } from "lucide-react";
import {
  fitChipCount,
  moreLabel,
  savedHiddenChips,
  saveHiddenChips,
  toggleId,
  type RailChipId,
} from "../../../../lib/contextRail";
import { availableChips, ChipContent, chipTone } from "./chips";
import { MoreMenu } from "./MoreMenu";
import { useRail } from "./RailContext";
import { RailPopover } from "./RailPanel";

/** Space between two chips, matching `gap-1`. */
const CHIP_GAP = 4;
/** Width of a popover, used to keep it inside the rail. */
const POPOVER_WIDTH = 340;

type Open = { id: RailChipId | "more"; left: number } | null;

const TONE_CLASS = {
  plain: "text-text-muted",
  warn: "text-warning",
  bad: "text-danger",
  strong: "text-text-base",
} as const;

/**
 * The Context Rail: one row of chips under the session title. Each chip
 * opens a panel anchored under it. Chips that do not fit move into the
 * "more" menu, which also turns chips on and off for every session.
 */
export default function ContextRail() {
  const rail = useRail();
  const [hidden, setHidden] = useState<RailChipId[]>(savedHiddenChips);
  const [fit, setFit] = useState<number>(Number.MAX_SAFE_INTEGER);
  const [open, setOpen] = useState<Open>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const chipsRef = useRef<HTMLDivElement>(null);
  const measureRef = useRef<HTMLDivElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);

  const chips = availableChips(rail).filter((id) => !hidden.includes(id));
  const shown = chips.slice(0, fit);
  const overflowed = chips.slice(fit);

  // Measure every chip in an invisible copy of the row, so a chip moved
  // into the menu still has a width when the rail grows again.
  const remeasure = () => {
    const box = chipsRef.current;
    const measure = measureRef.current;
    if (!box || !measure) return;
    const widths = Array.from(measure.children, (el) => (el as HTMLElement).offsetWidth);
    const next = fitChipCount(widths, box.clientWidth, moreRef.current?.offsetWidth ?? 0, CHIP_GAP);
    setFit((prev) => (prev === next ? prev : next));
  };

  useLayoutEffect(remeasure);

  useEffect(() => {
    const box = rootRef.current;
    if (!box || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => remeasure());
    observer.observe(box);
    return () => observer.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (!open) return;
    const onMouseDown = (e: MouseEvent) => {
      if (rootRef.current && e.target instanceof Node && !rootRef.current.contains(e.target)) setOpen(null);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(null);
    };
    document.addEventListener("mousedown", onMouseDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onMouseDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const anchorLeft = (el: HTMLElement | null): number => {
    const root = rootRef.current;
    if (!el || !root) return 8;
    const offset = el.getBoundingClientRect().left - root.getBoundingClientRect().left;
    return Math.max(8, Math.min(offset, root.clientWidth - POPOVER_WIDTH - 8));
  };

  const toggleOpen = (id: RailChipId | "more", el: HTMLElement) =>
    setOpen((current) => (current?.id === id ? null : { id, left: anchorLeft(el) }));

  const toggleChip = (id: RailChipId, show: boolean) => {
    const next = toggleId(hidden, id, !show);
    setHidden(next);
    saveHiddenChips(next);
  };

  if (rail.project.projectError) {
    return (
      <div className="flex items-center gap-2 px-5 h-[34px] shrink-0 border-y border-border-strong/30 bg-bg-sidebar/50 text-[12px] text-danger">
        <AlertCircle size={12} aria-hidden="true" />
        <span className="truncate">Could not read the project: {rail.project.projectError}</span>
      </div>
    );
  }

  const chipClass = (id: RailChipId) =>
    `flex items-center gap-1.5 h-6 px-2 shrink-0 rounded-md border text-[12px] whitespace-nowrap transition-colors ${
      open?.id === id
        ? "bg-bg-input border-border-strong/40 text-text-base"
        : `border-transparent hover:bg-surface-hover hover:text-text-base ${TONE_CLASS[chipTone(id, rail)]}`
    }`;

  return (
    <div ref={rootRef} className="relative shrink-0">
      <nav
        aria-label="Project context"
        className="flex items-center gap-1 px-5 h-[34px] border-y border-border-strong/30 bg-bg-sidebar/50 overflow-hidden"
      >
        <div ref={chipsRef} className="flex-1 min-w-0 flex items-center gap-1 overflow-hidden">
          {shown.map((id) => (
            <button
              key={id}
              type="button"
              data-chip={id}
              aria-expanded={open?.id === id}
              onClick={(e) => toggleOpen(id, e.currentTarget)}
              className={chipClass(id)}
            >
              <ChipContent id={id} rail={rail} />
            </button>
          ))}
        </div>
        {rail.notice && (
          <span role="status" className="shrink-0 text-[11px] text-text-muted truncate max-w-[40%]">
            {rail.notice}
          </span>
        )}
        <button
          ref={moreRef}
          type="button"
          aria-label={overflowed.length > 0 ? `${overflowed.length} more chips` : "Rail chips"}
          aria-expanded={open?.id === "more"}
          onClick={(e) => toggleOpen("more", e.currentTarget)}
          className={`flex items-center h-6 px-2 shrink-0 rounded-md text-[12px] transition-colors hover:bg-surface-hover hover:text-text-base ${
            open?.id === "more" ? "bg-bg-input text-text-base" : "text-text-muted"
          }`}
        >
          {moreLabel(overflowed.length)}
        </button>
      </nav>
      {/* Invisible copy of every chip, measured to decide which fit. */}
      <div aria-hidden="true" className="absolute inset-0 overflow-hidden invisible pointer-events-none">
        <div ref={measureRef} className="absolute left-0 top-0 flex w-max gap-1">
          {chips.map((id) => (
            <span key={id} data-measure={id} className={chipClass(id)}>
              <ChipContent id={id} rail={rail} />
            </span>
          ))}
        </div>
      </div>
      {open && open.id !== "more" && <RailPopover id={open.id} left={open.left} onClose={() => setOpen(null)} />}
      {open?.id === "more" && (
        <MoreMenu
          left={open.left}
          overflowed={overflowed}
          hidden={hidden}
          onOpen={(id) => setOpen({ id, left: open.left })}
          onToggle={toggleChip}
        />
      )}
    </div>
  );
}
