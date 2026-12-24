import { uiText } from "../../../../lib/i18n";
import { useEffect } from "react";
import { ChevronRight, Pin, PinOff } from "lucide-react";
import type { RailChipId } from "../../../../lib/contextRail";
import { availableChips } from "./chips";
import { PANELS } from "./panels";
import { useOptionalRail, useRail } from "./RailContext";

/**
 * A panel opened from its chip, anchored under the rail. "Pin" keeps it in
 * the session sidebar. "Open in project" opens the project's editor.
 */
export function RailPopover({ id, left, onClose }: { id: RailChipId; left: number; onClose: () => void }) {
  const rail = useRail();
  const spec = PANELS[id];
  const pinned = rail.pinned.includes(id);
  return (
    <div
      role="dialog"
      aria-label={spec.title}
      style={{ left }}
      className="absolute top-full mt-0.5 z-40 w-[340px] max-h-[420px] flex flex-col rounded-[10px] bg-bg-sidebar border border-border-strong/40 shadow-lg text-[12px]"
    >
      <div className="flex items-center gap-2 px-3 pt-2.5 pb-2 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
        {spec.title}
        <button
          type="button"
          onClick={() => {
            rail.pin(id);
            onClose();
          }}
          disabled={pinned}
          title={pinned ? uiText("Pinned in the sidebar") : uiText("Keep this panel in the sidebar")}
          className="ml-auto flex items-center gap-1 px-1.5 py-0.5 rounded text-[11px] font-normal normal-case tracking-normal hover:bg-surface-hover hover:text-text-base disabled:opacity-50 disabled:hover:bg-transparent"
        >
          <Pin size={11} aria-hidden="true" />
          {pinned ? uiText("Pinned") : uiText("Pin")}
        </button>
      </div>
      <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar px-1.5 pb-1.5">
        <spec.Body onDone={onClose} />
      </div>
      <div className="flex items-center justify-between gap-2 px-3.5 py-2 border-t border-border-strong/40 text-[11px] text-text-muted">
        <span className="truncate">{spec.footer(rail)}</span>
        <button
          type="button"
          onClick={() => {
            onClose();
            rail.openProject(spec.tab);
          }}
          className="shrink-0 flex items-center gap-0.5 hover:text-text-base"
        >
          {uiText("Open in project")}
          <ChevronRight size={11} aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}

/**
 * The pinned panels, as sidebar sections below the running subagents. A panel whose chip
 * does not apply now (for example Feature with the Build plugin off) is
 * not shown, but stays pinned.
 */
export function PinnedPanels() {
  const rail = useOptionalRail();
  const available = rail ? availableChips(rail) : [];
  const shown = rail ? rail.pinned.filter((id) => available.includes(id)) : [];
  // A pinned panel that appears reads the project again, as an opened popover does.
  const shownKey = shown.join(",");
  const refresh = rail?.refresh;
  useEffect(() => {
    if (shownKey !== "" && refresh) refresh();
    // Only a change in which panels show reads again, not every new refresh function.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shownKey]);
  if (!rail) return null;
  return (
    <>
      {shown.map((id) => {
        const spec = PANELS[id];
        return (
          <section key={id} aria-label={spec.title} className="px-2.5 py-3 text-[12px] border-t border-border-strong/30">
            <h2 className="flex items-center gap-1.5 px-1.5 mb-1.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
              {spec.title}
              <button
                type="button"
                onClick={() => rail.unpin(id)}
                aria-label={uiText("Unpin {0}", spec.title)}
                title={uiText("Unpin")}
                className="ml-auto flex items-center gap-1 px-1 rounded font-normal normal-case tracking-normal text-[11px] hover:text-text-base"
              >
                <PinOff size={11} aria-hidden="true" />
                {uiText("Unpin")}
              </button>
            </h2>
            <spec.Body />
          </section>
        );
      })}
    </>
  );
}
