import { uiText } from "../../../lib/i18n";
import {
  clusterMembers,
  isLit,
  nodeIds,
  type MapLayout,
  type MapModel,
  type MapRoute,
  type MapSession,
} from "../../../lib/agentMap";
import type { View } from "../../../lib/usePanZoom";
import ClusterNode from "./ClusterNode";
import OrchestratorNode from "./OrchestratorNode";
import SessionNode, { activateOnKey } from "./SessionNode";

/** How a route is stroked, by kind. Colours are theme tokens. */
function routeStroke(route: MapRoute): { stroke: string; opacity: number; dash?: string } {
  if (route.kind === "beam") return { stroke: "var(--text-muted)", opacity: 0.35, dash: "1.5 3.5" };
  if (route.kind === "trunk") return { stroke: "var(--text-muted)", opacity: 0.45 };
  if (route.kind === "tie") return { stroke: "var(--text-muted)", opacity: 1, dash: "2 3" };
  if (route.ask) return { stroke: "var(--warning)", opacity: 0.8 };
  if (route.flow) return { stroke: "var(--brand)", opacity: 0.6, dash: "3 7" };
  return { stroke: "var(--text-muted)", opacity: 0.6 };
}

/**
 * The Agent Map's SVG. It fills its viewport and draws the layout 1:1,
 * moved and scaled by `view` (see usePanZoom). It draws, back to front: group outlines, project
 * regions, orchestrator beams, trunks and links, then the nodes. `focus` is the set of node ids in the hovered or selected
 * chain; anything outside it dims. Beams show scope, not work, so they and
 * their connector dots are drawn only while they are lit under a focus. A hovered or selected session is drawn
 * last so its full label sits over its neighbours. A click on empty map
 * clears the selection.
 */
export default function MapCanvas({ model, layout, view, focus, selected, hovered, motion, onHover, onSelect, onExpand, onCollapse }: {
  model: MapModel;
  layout: MapLayout;
  view: View;
  focus: ReadonlySet<string> | null;
  selected: string | null;
  hovered: string | null;
  motion: boolean;
  onHover: (id: string | null) => void;
  onSelect: (id: string | null) => void;
  onExpand: (projectKey: string) => void;
  onCollapse: (projectKey: string) => void;
}) {
  const hover = (id: string) => (on: boolean) => onHover(on ? id : null);
  const dim = (keys: readonly string[]) => (isLit(focus, keys) ? undefined : 0.1);
  // At rest, a scope line would read as a live connection, even for a paused orchestrator with no workers.
  const drawn = layout.routes.filter((r) => r.kind !== "beam" || (focus !== null && isLit(focus, r.keys)));
  const workers = (orchestratorId: string) =>
    model.sessions.filter((s) => s.orchestratorId === orchestratorId && s.activity !== "ended").length;

  // Hovered and selected sessions go last, so they draw on top.
  const raised = (s: MapSession) => {
    const id = nodeIds.session(s.id);
    return id === hovered ? 2 : id === selected ? 1 : 0;
  };
  const shownSessions = model.sessions.filter((s) => layout.sessions.has(s.id));
  const ordered = [...shownSessions].sort(
    (a, b) => raised(a) - raised(b) || (a.reviews === null ? 0 : 1) - (b.reviews === null ? 0 : 1),
  );

  return (
    <svg className="block h-full w-full" role="group" aria-label={uiText("Agent map")} onClick={() => onSelect(null)}>
      <defs>
        {/* The pattern takes the view's pan and zoom, so the dots move with the map. */}
        <pattern
          id="agent-map-dots"
          width="22"
          height="22"
          patternUnits="userSpaceOnUse"
          patternTransform={`translate(${view.x} ${view.y}) scale(${view.k})`}
        >
          <circle cx="1" cy="1" r="1" fill="var(--text-muted)" opacity={0.18} />
        </pattern>
      </defs>
      {/* The dot grid fills the whole viewport, outside the panned group, so it never ends when zoomed out. */}
      <rect data-layer="grid" width="100%" height="100%" fill="url(#agent-map-dots)" />
      <g data-layer="view" transform={`translate(${view.x} ${view.y}) scale(${view.k})`}>

      <g data-layer="hulls">
        {layout.hulls.map((h) => (
          <g key={h.label}>
            <rect x={h.x} y={h.y} width={h.w} height={h.h} rx={24} fill="none" stroke={h.colour} strokeDasharray="3 5" strokeOpacity={0.45} />
            <text x={h.x + 16} y={h.y - 7} fontSize={10} fontWeight={600} letterSpacing="0.08em" fill={h.colour}>
              {h.label.toUpperCase()}
            </text>
          </g>
        ))}
      </g>

      <g data-layer="regions">
        {layout.regions.map((r) => (
          <g
            key={r.key}
            data-region={r.key}
            opacity={dim([nodeIds.project(r.key)])}
            className="transition-opacity duration-200 motion-reduce:transition-none"
          >
            <rect x={r.x} y={r.y} width={r.w} height={r.h} rx={18} fill={r.colour} fillOpacity={0.055} stroke={r.colour} strokeOpacity={0.28} />
            <text x={r.x + 14} y={r.y + 22} fontSize={12} fontWeight={600} fill="var(--text-base)">
              {r.name}
            </text>
            <text x={r.x + r.w - 14} y={r.y + 22} textAnchor="end" fontSize={10.5} fill="var(--text-muted)">
              {uiText("{0} live · {1} archived", r.live, r.archived)}
            </text>
            {r.canCollapse && (
              <text
                x={r.x + 14}
                y={r.y + 36}
                fontSize={10.5}
                fontWeight={600}
                fill="var(--brand)"
                role="button"
                tabIndex={0}
                aria-label={uiText("Collapse {0}", r.name)}
                className="cursor-pointer outline-none"
                onClick={(e) => {
                  e.stopPropagation();
                  onCollapse(r.key);
                }}
                onKeyDown={(e) => activateOnKey(e, () => onCollapse(r.key))}
              >
                {uiText("Collapse")}
              </text>
            )}
          </g>
        ))}
      </g>

      <g data-layer="routes" fill="none" strokeLinecap="round">
        {drawn.map((route) => {
          const look = routeStroke(route);
          return (
            <path
              key={route.id}
              d={route.d}
              data-route={route.kind}
              data-flow={route.flow ? "true" : undefined}
              data-ask={route.ask ? "true" : undefined}
              stroke={look.stroke}
              strokeOpacity={look.opacity}
              strokeWidth={route.width}
              strokeDasharray={look.dash}
              opacity={dim(route.keys)}
              className="transition-opacity duration-200 motion-reduce:transition-none"
            >
              {route.flow && motion && !route.ask && (
                <animate attributeName="stroke-dashoffset" from="0" to="-20" dur="1.1s" repeatCount="indefinite" />
              )}
            </path>
          );
        })}
        {drawn
          .flatMap((r) => (r.dot === null ? [] : [{ ...r, dot: r.dot }]))
          .map((r) => (
            <circle
              key={`dot:${r.id}`}
              data-connector={r.target ?? undefined}
              cx={r.dot.x}
              cy={r.dot.y}
              r={2.5}
              fill="var(--text-muted)"
              opacity={dim(r.keys)}
              className="transition-opacity duration-200 motion-reduce:transition-none"
            />
          ))}
      </g>

      <g data-layer="nodes">
        {model.orchestrators.map((o) => {
          const at = layout.orchestrators.get(o.id);
          if (!at) return null;
          const id = nodeIds.orchestrator(o.id);
          return (
            <OrchestratorNode
              key={id}
              orchestrator={o}
              at={at}
              workers={workers(o.id)}
              motion={motion}
              selected={selected === id}
              hovered={hovered === id}
              lit={isLit(focus, [id])}
              onHover={hover(id)}
              onSelect={() => onSelect(id)}
            />
          );
        })}
        {layout.regions
          .filter((r) => r.collapsed)
          .map((r) => {
            const slot = layout.clusters.get(r.key);
            if (!slot) return null;
            const id = nodeIds.cluster(r.key);
            return (
              <ClusterNode
                key={id}
                projectKey={r.key}
                projectName={r.name}
                members={clusterMembers(r)}
                slot={slot}
                hovered={hovered === id}
                lit={isLit(focus, [id])}
                onHover={hover(id)}
                onExpand={() => onExpand(r.key)}
              />
            );
          })}
        {ordered.map((s) => {
          const slot = layout.sessions.get(s.id);
          if (!slot) return null;
          const id = nodeIds.session(s.id);
          return (
            <SessionNode
              key={id}
              session={s}
              slot={slot}
              dense={layout.dense}
              motion={motion}
              selected={selected === id}
              hovered={hovered === id}
              lit={isLit(focus, [id])}
              onHover={hover(id)}
              onSelect={() => onSelect(id)}
            />
          );
        })}
      </g>
      </g>
    </svg>
  );
}
