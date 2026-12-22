import { useCallback, useEffect, useState } from "react";
import { AlertCircle } from "lucide-react";
import {
  moreLabel,
  railChipLabel,
  savedHiddenChips,
  saveHiddenChips,
  savedShowLabels,
  saveShowLabels,
  serversDot,
  toggleId,
  type RailChipId,
} from "../../../../lib/contextRail";
import { availableChips, ChipContent, chipTone } from "./chips";
import { MoreMenu } from "./MoreMenu";
import { useRail, type RailValue } from "./RailContext";
import { RailPopover } from "./RailPanel";
import { useChipOverflow } from "./useChipOverflow";
import { useDismiss } from "../../../../lib/useDismiss";
import { useUi2 } from "../../../../lib/ui2";

/** Width of a popover, used to keep it inside the rail. */
const POPOVER_WIDTH = 340;

type Open = { id: RailChipId | "more"; left: number } | null;

const TONE_CLASS = {
  plain: "text-text-muted",
  warn: "text-warning ui2:text-warning-text",
  bad: "text-danger ui2:text-danger-text",
  strong: "text-text-base",
} as const;

/** The colour of a chip that is not open. UI 2.0 quiets the plain ones. */
function toneClass(tone: keyof typeof TONE_CLASS): string {
  return tone === "plain" ? `${TONE_CLASS.plain} ui2:text-text-subtle ui2:hover:text-text-base` : TONE_CLASS[tone];
}

/** What the "more" button says about the chips it hides, by their worst tone. */
const HIDDEN_TONE_LABEL = { warn: "needs attention", bad: "has a problem" } as const;

/** The worst tone among chips moved into the menu, or null when none needs the user. */
function hiddenTone(ids: RailChipId[], rail: RailValue): keyof typeof HIDDEN_TONE_LABEL | null {
  const tones = ids.map((id) => chipTone(id, rail));
  // A failed server shows as a red dot inside its chip, not as the chip's tone.
  const serverFailed =
    ids.includes("servers") && rail.servers.status === "loaded" && serversDot(rail.servers.value) === "failed";
  if (serverFailed || tones.includes("bad")) return "bad";
  return tones.includes("warn") ? "warn" : null;
}

const MORE_CLASS = "flex items-center h-6 px-2 shrink-0 rounded-md text-[12px] transition-colors";

/**
 * The Context Rail: one row of chips under the session title. Each chip
 * opens a panel anchored under it, and opening one reads the project again.
 * Chips that do not fit move into the "more" menu, which also turns chips
 * on and off and shows or hides their labels, for every session.
 *
 * In UI 2.0 the rail sits inside the title row, in the space the title and
 * the buttons leave. Its panels are then placed against the whole row (the
 * nearest `data-rail-row` element), because the rail can be narrower than one.
 */
export default function ContextRail() {
  const ui2 = useUi2();
  const rail = useRail();
  const [hidden, setHidden] = useState<RailChipId[]>(savedHiddenChips);
  const [showLabels, setShowLabels] = useState<boolean>(savedShowLabels);
  const [open, setOpen] = useState<Open>(null);
  const [fit, refs] = useChipOverflow(ui2);
  const close = useCallback(() => setOpen(null), []);
  useDismiss(refs.root, open !== null, close);

  const chips = availableChips(rail).filter((id) => !hidden.includes(id));
  const shown = chips.slice(0, fit);
  const overflowed = chips.slice(fit);

  const { setGitInRail } = rail;
  // With only the error row on screen, the Git chip is not shown either.
  const gitShown = (ui2 ? chips : shown).includes("git") && !rail.project.projectError;
  useEffect(() => setGitInRail(gitShown), [gitShown, setGitInRail]);
  useEffect(() => () => setGitInRail(false), [setGitInRail]);

  // UI 2.0 hides more chips, so a warning among them must still show.
  const moreTone = ui2 ? hiddenTone(overflowed, rail) : null;
  const moreName = overflowed.length > 0 ? `${overflowed.length} more chips` : "Rail chips";

  const anchorLeft = (el: HTMLElement | null): number => {
    const rail = refs.root.current;
    const root = ui2 ? (rail?.closest<HTMLElement>("[data-rail-row]") ?? rail) : rail;
    if (!el || !root) return 8;
    const offset = el.getBoundingClientRect().left - root.getBoundingClientRect().left;
    return Math.max(8, Math.min(offset, root.clientWidth - POPOVER_WIDTH - 8));
  };

  const toggleOpen = (id: RailChipId | "more", el: HTMLElement) => {
    if (open?.id === id) {
      setOpen(null);
      return;
    }
    if (id !== "more") rail.refresh();
    setOpen({ id, left: anchorLeft(el) });
  };

  const toggleChip = (id: RailChipId, show: boolean) => {
    const next = toggleId(hidden, id, !show);
    setHidden(next);
    saveHiddenChips(next);
  };

  const toggleLabels = (show: boolean) => {
    setShowLabels(show);
    saveShowLabels(show);
  };

  if (rail.project.projectError) {
    return (
      <div className="flex items-center gap-2 px-5 h-[34px] shrink-0 border-y border-border-strong/30 bg-bg-sidebar/50 text-[12px] text-danger ui2:min-w-0 ui2:flex-1 ui2:shrink ui2:border-y-0 ui2:bg-transparent ui2:px-0">
        <AlertCircle size={12} aria-hidden="true" />
        <span className="truncate">Could not read the project: {rail.project.projectError}</span>
      </div>
    );
  }

  const chipClass = (id: RailChipId) =>
    `flex items-center gap-1.5 h-6 px-2 shrink-0 rounded-md border text-[12px] whitespace-nowrap transition-colors ${
      open?.id === id
        ? "bg-bg-input border-border-strong/40 text-text-base ui2:border-transparent ui2:bg-selected"
        : `border-transparent hover:bg-surface-hover hover:text-text-base ui2:hover:bg-hovered ${toneClass(chipTone(id, rail))}`
    }`;

  return (
    <div ref={refs.root} className="relative shrink-0 ui2:static ui2:min-w-20 ui2:flex-1 ui2:shrink">
      <nav
        aria-label="Project context"
        className="flex items-center gap-1 px-5 h-[34px] border-y border-border-strong/30 bg-bg-sidebar/50 overflow-hidden ui2:border-y-0 ui2:bg-transparent ui2:px-0"
      >
        <div ref={refs.box} className="flex-1 min-w-0 flex items-center gap-1 overflow-hidden ui2:justify-end">
          {shown.map((id) => (
            <button
              key={id}
              type="button"
              data-chip={id}
              aria-expanded={open?.id === id}
              onClick={(e) => toggleOpen(id, e.currentTarget)}
              title={showLabels ? undefined : railChipLabel(id)}
              className={chipClass(id)}
            >
              <ChipContent id={id} rail={rail} showLabel={showLabels} />
            </button>
          ))}
        </div>
        {rail.project.refreshError && (
          <span
            role="alert"
            title={rail.project.refreshError}
            className="shrink-0 flex items-center gap-1 text-[11px] text-danger truncate max-w-[40%]"
          >
            <AlertCircle size={11} aria-hidden="true" />
            {ui2 ? <span className="sr-only">Could not refresh the project</span> : "Could not refresh the project"}
          </span>
        )}
        {!ui2 && rail.notice && (
          <span role="status" className="shrink-0 text-[11px] text-text-muted truncate max-w-[40%]">
            {rail.notice}
          </span>
        )}
        <button
          ref={refs.more}
          type="button"
          aria-label={moreTone ? `${moreName}, one ${HIDDEN_TONE_LABEL[moreTone]}` : moreName}
          aria-expanded={open?.id === "more"}
          onClick={(e) => toggleOpen("more", e.currentTarget)}
          className={`${MORE_CLASS} hover:bg-surface-hover hover:text-text-base ui2:hover:bg-hovered ui2:hover:text-text-base ${
            open?.id === "more" ? "bg-bg-input text-text-base ui2:bg-selected" : moreTone ? TONE_CLASS[moreTone] : "text-text-muted ui2:text-text-subtle"
          }`}
        >
          {moreLabel(overflowed.length)}
        </button>
      </nav>
      {/* UI 2.0 shows the notice under the row, because the rail can be too narrow to hold it. It sits above an open panel. */}
      {ui2 && rail.notice && (
        <span
          role="status"
          className="pointer-events-none absolute left-5 top-full z-50 mt-1 max-w-[80%] truncate rounded-md border border-line bg-bg-input px-2 py-1 text-[11px] text-text-muted shadow-lg"
        >
          {rail.notice}
        </span>
      )}
      {/* Invisible copy of every chip and both widths of the more button, measured to decide which fit. */}
      <div aria-hidden="true" className="absolute inset-0 overflow-hidden invisible pointer-events-none">
        <div ref={refs.measure} className="absolute left-0 top-0 flex w-max gap-1">
          {chips.map((id) => (
            <span key={id} data-measure={id} className={chipClass(id)}>
              <ChipContent id={id} rail={rail} showLabel={showLabels} />
            </span>
          ))}
          <span data-measure-more="bare" className={MORE_CLASS}>{moreLabel(0)}</span>
          <span data-measure-more="wide" className={MORE_CLASS}>{moreLabel(Math.max(1, chips.length))}</span>
        </div>
      </div>
      {open && open.id !== "more" && <RailPopover id={open.id} left={open.left} onClose={close} />}
      {open?.id === "more" && (
        <MoreMenu
          left={open.left}
          overflowed={overflowed}
          hidden={hidden}
          showLabels={showLabels}
          onOpen={(id) => {
            rail.refresh();
            setOpen({ id, left: open.left });
          }}
          onToggle={toggleChip}
          onToggleLabels={toggleLabels}
        />
      )}
    </div>
  );
}
