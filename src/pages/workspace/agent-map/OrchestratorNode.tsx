import { uiText } from "../../../lib/i18n";
import {
  hexPoints,
  ORCH_LABEL_CHARS,
  ORCH_R,
  ORCHESTRATOR_STATE_LABELS,
  orchestratorColour,
  truncate,
  type MapOrchestrator,
  type Point,
} from "../../../lib/agentMap";
import { scheduleLabel } from "../../../lib/orchestrators";
import { activateOnKey, LABEL_HALO } from "./SessionNode";

/**
 * One orchestrator on the Agent Map: a hexagon hub. While it thinks (its
 * run is live) a dashed ring turns around it. While it watches, a faint
 * radar pulse goes out. A paused one is drawn dashed and still. An amber
 * badge shows when it holds something for the user that no session on
 * the map shows. A small clock at the top left shows it wakes on a
 * schedule. `workers` is how many of its sessions have not ended.
 */
export default function OrchestratorNode({ orchestrator, at, workers, motion, selected, hovered, lit, onHover, onSelect }: {
  orchestrator: MapOrchestrator;
  at: Point;
  workers: number;
  motion: boolean;
  selected: boolean;
  hovered: boolean;
  lit: boolean;
  onHover: (hovered: boolean) => void;
  onSelect: () => void;
}) {
  const colour = orchestratorColour(orchestrator.state);
  const stateLabel = ORCHESTRATOR_STATE_LABELS[orchestrator.state];
  const sub = `${stateLabel} · ${workers} worker${workers === 1 ? "" : "s"}`;
  const wakeLabel = scheduleLabel(orchestrator, orchestrator.state === "paused");
  const schedule = wakeLabel === null ? "" : `. ${wakeLabel}`;
  const clock = { x: -ORCH_R * 0.7, y: -ORCH_R * 0.7 };
  return (
    <g
      role="button"
      tabIndex={0}
      aria-label={uiText("Orchestrator {0}. {1}{2}{3}", orchestrator.name, sub, orchestrator.needsYou ? ". Needs you" : "", schedule)}
      aria-pressed={selected}
      data-node-id={`orch:${orchestrator.id}`}
      data-state={orchestrator.state}
      transform={`translate(${at.x} ${at.y})`}
      className="cursor-pointer outline-none transition-opacity duration-200 motion-reduce:transition-none"
      opacity={lit ? 1 : 0.1}
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      onFocus={() => onHover(true)}
      onBlur={() => onHover(false)}
      onClick={(e) => {
        e.stopPropagation();
        onSelect();
      }}
      onKeyDown={(e) => activateOnKey(e, onSelect)}
    >
      <title>{orchestrator.name}</title>
      {orchestrator.state === "thinking" && (
        <polygon points={hexPoints(34)} fill="none" stroke={colour} strokeWidth={1.2} strokeDasharray="4 6" strokeOpacity={0.7} data-part="ring">
          {motion && (
            <animateTransform attributeName="transform" type="rotate" from="0 0 0" to="360 0 0" dur="14s" repeatCount="indefinite" />
          )}
        </polygon>
      )}
      {orchestrator.state === "watching" && motion && (
        <circle r={28} fill="none" stroke="var(--success)" strokeWidth={1.2} opacity={0} data-part="radar">
          <animate attributeName="r" values="26;46" dur="3.2s" repeatCount="indefinite" />
          <animate attributeName="opacity" values=".5;0" dur="3.2s" repeatCount="indefinite" />
        </circle>
      )}
      <circle r={50} fill="transparent" />
      <polygon
        points={hexPoints(ORCH_R)}
        fill="var(--bg-input)"
        stroke={colour}
        strokeWidth={selected || hovered ? 3 : 2}
        strokeDasharray={orchestrator.state === "paused" ? "4 3" : undefined}
        style={selected ? { filter: `drop-shadow(0 0 6px ${colour})` } : undefined}
      />
      <g pointerEvents="none" aria-hidden="true">
        <line x1={-6} y1={-5} x2={6} y2={5} stroke={colour} strokeWidth={1.6} />
        <circle cx={-6} cy={-5} r={3.4} fill={colour} />
        <circle cx={6} cy={5} r={3.4} fill={colour} />
        {orchestrator.needsYou && (
          <g data-part="badge">
            <circle cx={ORCH_R * 0.7} cy={-ORCH_R * 0.7} r={7} fill="var(--warning)" />
            <text x={ORCH_R * 0.7} y={-ORCH_R * 0.7 + 0.5} textAnchor="middle" dominantBaseline="central" fontSize={9} fontWeight={800} fill="#fff">
              !
            </text>
          </g>
        )}
        {wakeLabel !== null && (
          <g data-part="schedule">
            <circle cx={clock.x} cy={clock.y} r={7} fill="var(--bg-input)" stroke="var(--text-muted)" strokeWidth={1} />
            <line x1={clock.x} y1={clock.y} x2={clock.x} y2={clock.y - 4} stroke="var(--text-muted)" strokeWidth={1.2} strokeLinecap="round" />
            <line x1={clock.x} y1={clock.y} x2={clock.x + 3} y2={clock.y} stroke="var(--text-muted)" strokeWidth={1.2} strokeLinecap="round" />
          </g>
        )}
        <text y={50} textAnchor="middle" fontSize={11} fontWeight={500} fill="var(--text-base)" style={LABEL_HALO}>
          {truncate(orchestrator.name, ORCH_LABEL_CHARS)}
        </text>
        <text y={63} textAnchor="middle" fontSize={10} fill="var(--text-muted)" style={LABEL_HALO}>
          {sub}
        </text>
      </g>
    </g>
  );
}
