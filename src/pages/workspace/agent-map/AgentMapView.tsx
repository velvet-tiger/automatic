import { uiText } from "../../../lib/i18n";
import { useEffect, useMemo, useRef, useState } from "react";
import { usePanZoom } from "../../../lib/usePanZoom";
import { chainOf, layoutMap, needsYouItems, nodePoint, type MapLayout, type MapModel } from "../../../lib/agentMap";
import DetailPanel from "./DetailPanel";
import MapCanvas from "./MapCanvas";
import MapToolbar from "./MapToolbar";
import NeedsYouChip from "./NeedsYouChip";

/** Whether node `id` is drawn in `layout`. */
function isDrawn(layout: MapLayout, id: string): boolean {
  if (id.startsWith("session:")) return layout.sessions.has(id.slice("session:".length));
  if (id.startsWith("orch:")) return layout.orchestrators.has(id.slice("orch:".length));
  if (id.startsWith("cluster:")) return layout.clusters.has(id.slice("cluster:".length));
  return false;
}

/**
 * The Agent Map with its key, its needs-you chip and the details card.
 * It holds what the user did on the map: which busy projects they
 * unfolded, the hovered node and the selected one. Hover lights the
 * hovered node's chain; with nothing hovered the selection's chain stays
 * lit. A selection whose node left the map is dropped. With no sessions
 * and no orchestrators it says so instead. The map draws 1:1 in a
 * viewport the user pans and zooms (usePanZoom), with the zoom controls and
 * the legend in a toolbar at the bottom right. `motion` false draws the map
 * still.
 */
export default function AgentMapView({ model, motion, onOpenSession, onOpenOrchestrator }: {
  model: MapModel;
  motion: boolean;
  onOpenSession: (sessionId: string) => void;
  onOpenOrchestrator: (orchestratorId: string) => void;
}) {
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const [selected, setSelected] = useState<string | null>(null);
  const [hovered, setHovered] = useState<string | null>(null);
  const [needsCursor, setNeedsCursor] = useState(-1);

  const layout = useMemo(() => layoutMap(model, expanded), [model, expanded]);
  const needs = useMemo(() => needsYouItems(model, layout), [model, layout]);

  const shownSelected = selected !== null && isDrawn(layout, selected) ? selected : null;
  const shownHovered = hovered !== null && isDrawn(layout, hovered) ? hovered : null;
  useEffect(() => {
    if (selected !== null && shownSelected === null) setSelected(null);
  }, [selected, shownSelected]);

  const focusId = shownHovered ?? shownSelected;
  const focus = useMemo(() => (focusId === null ? null : chainOf(model, layout, focusId)), [model, layout, focusId]);
  const content = useMemo(() => ({ w: layout.width, h: layout.height }), [layout.width, layout.height]);
  const panZoom = usePanZoom(content);
  // True from a pointer press until the next key press. Focus that a press
  // gives a node must not pan the map under the pointer mid-click.
  const pointerFocus = useRef(false);
  const empty = model.sessions.length === 0 && model.orchestrators.length === 0;

  const step = () => {
    if (needs.length === 0) return;
    const next = (needsCursor + 1) % needs.length;
    setNeedsCursor(next);
    const id = needs[next]!;
    setSelected(id);
    const at = nodePoint(layout, id);
    if (at !== null) panZoom.reveal(at);
  };
  const expand = (key: string) => {
    setExpanded((prev) => new Set([...prev, key]));
    setSelected(null);
    setHovered(null);
  };
  const collapse = (key: string) => {
    setExpanded((prev) => new Set([...prev].filter((k) => k !== key)));
    setSelected(null);
    setHovered(null);
  };

  return (
    <div
      className="relative h-full overflow-hidden bg-bg-base"
      // Focus on a node off screen would scroll this box natively, out of step with the view.
      onScroll={(e) => {
        e.currentTarget.scrollTop = 0;
        e.currentTarget.scrollLeft = 0;
      }}
    >
      {/* The viewport stays mounted while empty, so its wheel listener is in place when the map fills. */}
      <div
        ref={panZoom.ref}
        role="region"
        tabIndex={empty ? -1 : 0}
        aria-label={uiText("Agent map view. Drag or scroll to move, pinch or Cmd and scroll to zoom, plus and minus keys to zoom, 0 to reset")}
        className="h-full w-full cursor-grab touch-none select-none outline-none active:cursor-grabbing focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-brand/50"
        {...panZoom.handlers}
        onPointerDownCapture={() => {
          pointerFocus.current = true;
        }}
        onKeyDownCapture={() => {
          pointerFocus.current = false;
        }}
        onFocus={(e) => {
          // A node reached with Tab pans into view. A node a press focused is already under the pointer.
          if (pointerFocus.current) return;
          const id = e.target instanceof Element ? e.target.closest("[data-node-id]")?.getAttribute("data-node-id") : null;
          const at = id ? nodePoint(layout, id) : null;
          if (at !== null) panZoom.reveal(at);
        }}
      >
        {!empty && (
          <MapCanvas
            model={model}
            layout={layout}
            view={panZoom.view}
            focus={focus}
            selected={shownSelected}
            hovered={shownHovered}
            motion={motion}
            onHover={setHovered}
            onSelect={setSelected}
            onExpand={expand}
            onCollapse={collapse}
          />
        )}
      </div>
      {empty ? (
        <div className="absolute inset-0 flex items-center justify-center p-8 text-center text-[13px] text-text-muted">
          {uiText("Nothing is running here. Sessions and orchestrators show on the map while they work.")}
        </div>
      ) : (
        <>
          <div className="absolute left-1/2 top-3 -translate-x-1/2">
            <NeedsYouChip count={needs.length} motion={motion} onStep={step} />
          </div>
          <div className="absolute bottom-3 right-3">
            <MapToolbar zoom={panZoom.view.k} onZoomIn={panZoom.zoomIn} onZoomOut={panZoom.zoomOut} onReset={panZoom.reset} onFit={panZoom.fit} />
          </div>
          {shownSelected !== null && (
            <DetailPanel
              model={model}
              selected={shownSelected}
              onClose={() => setSelected(null)}
              onOpenSession={onOpenSession}
              onOpenOrchestrator={onOpenOrchestrator}
            />
          )}
        </>
      )}
    </div>
  );
}
