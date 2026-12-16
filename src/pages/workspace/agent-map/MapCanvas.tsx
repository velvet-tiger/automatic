import {
  clusterMembers,
  isLit,
  nodeIds,
  type MapLayout,
  type MapModel,
  type MapRoute,
  type MapSession,
} from "../../../lib/agentMap";
import ClusterNode from "./ClusterNode";
import OrchestratorNode from "./OrchestratorNode";
import SessionNode, { activateOnKey } from "./SessionNode";

/** How a route is stroked, by kind. Colours are theme tokens. */
function routeStroke(route: MapRoute): { stroke: string; opacity: number; dash?: string } {
  if (route.kind === "beam") return { stroke: "var(--brand)", opacity: 0.07 };
  if (route.kind === "trunk") return { stroke: "var(--text-muted)", opacity: 0.45 };
  if (route.kind === "tie") return { stroke: "var(--text-muted)", opacity: 1, dash: "2 3" };
  if (route.ask) return { stroke: "var(--warning)", opacity: 0.8 };
  if (route.flow) return { stroke: "var(--brand)", opacity: 0.6, dash: "3 7" };
  return { stroke: "var(--text-muted)", opacity: 0.6 };
}

/**
 * The Agent Map's SVG. It draws, back to front: group outlines, project
 * regions, orchestrator beams, trunks and links, quiet project chips, then
 * the nodes. `focus` is the set of node ids in the hovered or selected
 * chain; anything outside it dims. A hovered or selected session is drawn
 * last so its full label sits over its neighbours. A click on empty map
 * clears the selection.
 */
export default function MapCanvas({ model, layout, focus, selected, hovered, motion, onHover, onSelect, onExpand, onCollapse }: {
  model: MapModel;
  layout: MapLayout;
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
    <svg
      viewBox={`0 0 ${layout.width} ${layout.height}`}
      preserveAspectRatio="xMidYMin meet"
      className="block h-auto w-full"
      role="group"
      aria-label="Agent map"
      onClick={() => onSelect(null)}
    >
      <defs>
        <pattern id="agent-map-dots" width="22" height="22" patternUnits="userSpaceOnUse">
          <circle cx="1" cy="1" r="1" fill="var(--text-muted)" opacity={0.18} />
        </pattern>
      </defs>
      <rect width={layout.width} height={layout.height} fill="url(#agent-map-dots)" />

      <g data-layer="hulls">
        {layout.hulls.map((h) => (
          <g key={h.label}>
            <rect x={h.x} y={h.y} width={h.w} height={h.h} rx={24} fill="none" stroke={h.colour} strokeDasharray="3 5" strokeOpacity={0.45} />
            <text x={h.x + 4} y={h.y - 7} fontSize={10} fontWeight={600} letterSpacing="0.08em" fill={h.colour}>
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
              {`${r.live} live · ${r.archived} archived`}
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
                aria-label={`Collapse ${r.name}`}
                className="cursor-pointer outline-none"
                onClick={(e) => {
                  e.stopPropagation();
                  onCollapse(r.key);
                }}
                onKeyDown={(e) => activateOnKey(e, () => onCollapse(r.key))}
              >
                Collapse
              </text>
            )}
          </g>
        ))}
      </g>

      <g data-layer="routes" fill="none" strokeLinecap="round">
        {layout.routes.map((route) => {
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
      </g>

      {layout.quietLabel !== null && (
        <g data-layer="quiet">
          <text x={layout.quietLabel.x} y={layout.quietLabel.y} textAnchor="end" fontSize={10.5} fill="var(--text-muted)">
            Quiet
          </text>
          {layout.quiet.map((c) => (
            <g key={c.key} data-quiet={c.key} opacity={dim([nodeIds.project(c.key)])}>
              <rect x={c.x} y={c.y} width={c.w} height={22} rx={11} fill="var(--bg-input)" stroke="var(--border-strong)" strokeOpacity={0.4} />
              <circle cx={c.x + 11} cy={c.y + 11} r={3.5} fill={c.colour} />
              <text x={c.x + 19} y={c.y + 15} fontSize={10.5} fill="var(--text-muted)">
                {c.name}
              </text>
            </g>
          ))}
        </g>
      )}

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
    </svg>
  );
}
