import { uiText } from "../../../lib/i18n";
import { useEffect, useId, useRef, useState } from "react";
import { Info, Maximize, Minus, Plus } from "lucide-react";
import { DropdownMenu } from "../../../components/DropdownMenu";
import MapLegend from "./MapLegend";

const iconButton =
  "flex h-7 w-7 items-center justify-center rounded text-text-muted hover:bg-surface-hover hover:text-text-base focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50";

/**
 * The small toolbar at the map's bottom right: zoom out, the zoom
 * percentage (which resets to 100% when pressed), zoom in, Fit, and
 * Legend, which opens the map key in a popover above it. The popover is
 * closed by default and closes on Escape or a press outside.
 */
export default function MapToolbar({ zoom, onZoomIn, onZoomOut, onReset, onFit }: {
  /** The current scale, 1 for 100%. */
  zoom: number;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onReset: () => void;
  onFit: () => void;
}) {
  const [legendOpen, setLegendOpen] = useState(false);
  const legendRef = useRef<HTMLDivElement>(null);
  const legendId = useId();

  useEffect(() => {
    if (!legendOpen) return;
    const closeOnOutsidePress = (e: globalThis.MouseEvent) => {
      if (e.target instanceof Node && legendRef.current && !legendRef.current.contains(e.target)) setLegendOpen(false);
    };
    const closeOnEscape = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") setLegendOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("mousedown", closeOnOutsidePress);
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [legendOpen]);

  return (
    <div
      role="toolbar"
      aria-label={uiText("Map view")}
      className="flex items-center gap-0.5 rounded-lg border border-border-strong/40 bg-bg-input p-0.5 shadow-lg"
    >
      <button type="button" className={iconButton} aria-label={uiText("Zoom out")} title={uiText("Zoom out (-)")} onClick={onZoomOut}>
        <Minus size={14} />
      </button>
      <button
        type="button"
        className="h-7 min-w-[3.25rem] rounded px-1.5 text-[11.5px] tabular-nums text-text-muted hover:bg-surface-hover hover:text-text-base focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50"
        aria-label={uiText("Zoom {0}%. Reset to 100%", Math.round(zoom * 100))}
        title={uiText("Reset to 100% (0)")}
        onClick={onReset}
      >
        {Math.round(zoom * 100)}%
      </button>
      <button type="button" className={iconButton} aria-label={uiText("Zoom in")} title={uiText("Zoom in (+)")} onClick={onZoomIn}>
        <Plus size={14} />
      </button>
      <button type="button" className={iconButton} aria-label={uiText("Fit")} title={uiText("Fit the whole map")} onClick={onFit}>
        <Maximize size={14} />
      </button>
      <span className="mx-0.5 h-4 w-px bg-border-strong/60" aria-hidden="true" />
      <div ref={legendRef} className="relative">
        <button
          type="button"
          aria-expanded={legendOpen}
          aria-controls={legendOpen ? legendId : undefined}
          onClick={() => setLegendOpen((open) => !open)}
          className={`flex h-7 items-center gap-1 rounded px-2 text-[11.5px] hover:bg-surface-hover hover:text-text-base focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50 ${
            legendOpen ? "bg-surface-hover text-text-base" : "text-text-muted"
          }`}
        >
          <Info size={13} /> {uiText("Legend")}
        </button>
        {legendOpen && (
          <DropdownMenu className="absolute bottom-full right-0 mb-1 w-56 rounded-lg border border-border-strong bg-bg-sidebar shadow-xl z-50">
            <MapLegend id={legendId} />
          </DropdownMenu>
        )}
      </div>
    </div>
  );
}
