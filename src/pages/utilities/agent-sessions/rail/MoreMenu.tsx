import { uiText } from "../../../../lib/i18n";
import { ChevronRight } from "lucide-react";
import { RAIL_CHIPS, railChipLabel, type RailChipId } from "../../../../lib/contextRail";
import { ChipContent } from "./chips";
import { useRail } from "./RailContext";
import { Sub } from "./ui";

/**
 * The "more" menu: the chips that did not fit, each opening its panel, and
 * a switch per chip to show it in the rail, and a switch for the chips'
 * text labels. Sync health cannot be turned off, because it only shows
 * when something needs the user. Chips listed here always show their
 * labels, because the menu has room for them.
 */
export function MoreMenu({
  left,
  overflowed,
  hidden,
  showLabels,
  onOpen,
  onToggle,
  onToggleLabels,
}: {
  left: number;
  /** Chips moved here because the rail is too narrow. */
  overflowed: RailChipId[];
  /** Chips the user turned off. */
  hidden: RailChipId[];
  /** Whether the rail's chips show their text labels. */
  showLabels: boolean;
  onOpen: (id: RailChipId) => void;
  onToggle: (id: RailChipId, shown: boolean) => void;
  onToggleLabels: (shown: boolean) => void;
}) {
  const rail = useRail();
  return (
    <div
      role="dialog"
      aria-label={uiText("Rail chips")}
      style={{ left }}
      className="absolute top-full mt-0.5 z-40 w-[300px] max-h-[420px] overflow-y-auto custom-scrollbar rounded-[10px] bg-bg-sidebar border border-border-strong/40 shadow-lg text-[12px]"
    >
      <div className="px-3 pt-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">{uiText("Rail chips")}</div>
      <div className="px-1.5 pb-1.5">
        {overflowed.length > 0 && (
          <>
            <Sub>{uiText("Hidden for space")}</Sub>
            <ul aria-label={uiText("Hidden for space")}>
              {overflowed.map((id) => (
                <li key={id}>
                  <button
                    type="button"
                    onClick={() => onOpen(id)}
                    aria-label={uiText("Open {0}", railChipLabel(id))}
                    className="w-full flex items-center gap-2 px-2 py-1.5 rounded-md text-text-base hover:bg-bg-input"
                  >
                    <span className="flex-1 min-w-0 flex items-center gap-1.5 truncate">
                      <ChipContent id={id} rail={rail} />
                    </span>
                    <ChevronRight size={11} className="text-text-muted" aria-hidden="true" />
                  </button>
                </li>
              ))}
            </ul>
            <Sub>{uiText("Show in the rail")}</Sub>
          </>
        )}
        <ul aria-label={uiText("Show in the rail")}>
          {RAIL_CHIPS.map(({ id, label }) => (
            <li key={id}>
              <label className="flex items-center gap-2 px-2 py-1.5 rounded-md cursor-pointer hover:bg-bg-input text-text-base">
                <input
                  type="checkbox"
                  checked={id === "sync" || !hidden.includes(id)}
                  disabled={id === "sync"}
                  onChange={(e) => onToggle(id, e.target.checked)}
                  className="accent-brand"
                />
                {label}
                {id === "sync" && <span className="ml-auto text-[11px] text-text-muted">{uiText("Shows only on problems")}</span>}
              </label>
            </li>
          ))}
        </ul>
        <div className="mt-1 pt-1 border-t border-border-strong/40">
          <label className="flex items-center gap-2 px-2 py-1.5 rounded-md cursor-pointer hover:bg-bg-input text-text-base">
            <input
              type="checkbox"
              checked={showLabels}
              onChange={(e) => onToggleLabels(e.target.checked)}
              className="accent-brand"
            />
            {uiText("Show labels")}
          </label>
        </div>
      </div>
      <p className="px-3.5 py-2 border-t border-border-strong/40 text-[11px] text-text-muted">{uiText("Saved for every session")}</p>
    </div>
  );
}
