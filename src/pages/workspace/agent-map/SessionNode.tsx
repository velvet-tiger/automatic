import { uiText } from "../../../lib/i18n";
import type { KeyboardEvent } from "react";
import {
  activityColour,
  arc,
  DENSE_LABEL_CHARS,
  DENSE_MAX_MOONS,
  MAX_MOONS,
  REVIEWER_R,
  SESSION_LABEL_CHARS,
  SESSION_R,
  sessionLabel,
  statusLine,
  truncate,
  type MapSession,
  type NodeSlot,
} from "../../../lib/agentMap";

/** The halo the map draws in its own colour behind labels, so they stay readable over lines. */
export const LABEL_HALO = {
  paintOrder: "stroke",
  stroke: "var(--bg-base)",
  strokeWidth: 4,
  strokeLinejoin: "round",
} as const;

/** Select on Enter or Space, as a button does. */
export function activateOnKey(event: KeyboardEvent, act: () => void): void {
  if (event.key !== "Enter" && event.key !== " ") return;
  event.preventDefault();
  act();
}

/** The letter in the middle of a session: a tick once ended, R for a reviewer, else the agent. */
function glyph(session: MapSession): string {
  if (session.activity === "ended") return "✓";
  if (session.reviews !== null) return "R";
  switch (session.agent) {
    case "codex":
      return "X";
    // "C" is Claude's, so Cursor shows two letters.
    case "cursor":
      return "Cu";
    default:
      return "C";
  }
}

/**
 * One session on the Agent Map. A circle in its activity's colour, with
 * an amber halo and badge when it needs the user, a slow breathing halo
 * while it works (not on a dense map), the four-part stage ring for an
 * orchestrator's worker, and one orbiting moon per running subagent. A
 * dense map caps the moons at three and shows a "+N" count for the rest,
 * and shows only the short label unless the node is hovered or selected.
 * `motion` false draws everything still. `lit` false dims the node while
 * another chain is in focus.
 */
export default function SessionNode({ session, slot, dense, motion, selected, hovered, lit, onHover, onSelect }: {
  session: MapSession;
  slot: NodeSlot;
  dense: boolean;
  motion: boolean;
  selected: boolean;
  hovered: boolean;
  lit: boolean;
  onHover: (hovered: boolean) => void;
  onSelect: () => void;
}) {
  const r = session.reviews !== null ? REVIEWER_R : SESSION_R;
  const colour = activityColour(session.activity);
  const ended = session.activity === "ended";
  const needs = session.need !== null;
  const orbitR = r + 17;
  const cap = dense ? DENSE_MAX_MOONS : MAX_MOONS;
  const moons = session.subagents.slice(0, cap);
  const extra = session.subagents.length - moons.length;
  const labelY = orbitR + (session.subagents.length > 0 ? 14 : 2);
  const status = statusLine(session);
  const full = !dense || hovered || selected;
  const title = session.reviews !== null ? "Review" : session.title;
  const name = session.ref !== null ? `${session.ref} ${title}` : title;
  const label = sessionLabel(session.ref, title, SESSION_LABEL_CHARS);

  return (
    <g
      role="button"
      tabIndex={0}
      aria-label={`${name}. ${status}`}
      aria-pressed={selected}
      data-node-id={`session:${session.id}`}
      data-activity={session.activity}
      transform={`translate(${slot.x} ${slot.y})`}
      className="cursor-pointer outline-none transition-opacity duration-200 motion-reduce:transition-none"
      opacity={lit ? (ended ? 0.5 : 1) : 0.1}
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
      <title>{name}</title>
      {needs ? (
        <circle r={r + 8} fill="none" stroke="var(--warning)" strokeWidth={2} data-part="needs-ring">
          {motion && <animate attributeName="r" values={`${r + 6};${r + 16}`} dur="1.8s" repeatCount="indefinite" />}
          {motion && <animate attributeName="opacity" values=".9;0" dur="1.8s" repeatCount="indefinite" />}
        </circle>
      ) : (
        session.activity === "working" &&
        !dense && (
          <circle r={r + 4} fill={colour} opacity={0.12} data-part="halo">
            {motion && <animate attributeName="r" values={`${r + 2};${r + 9};${r + 2}`} dur="2.6s" repeatCount="indefinite" />}
            {motion && <animate attributeName="opacity" values=".22;.04;.22" dur="2.6s" repeatCount="indefinite" />}
          </circle>
        )
      )}

      {session.stage !== null &&
        [0, 1, 2, 3].map((i) => {
          const stage = session.stage ?? 0;
          const part = i < stage ? "past" : i === stage ? "now" : "next";
          return (
            <path
              key={i}
              d={arc(r + 7, -90 + i * 90 + 9, -90 + (i + 1) * 90 - 9)}
              fill="none"
              stroke={part === "next" ? "var(--border-strong)" : colour}
              strokeOpacity={part === "past" ? 0.45 : 1}
              strokeWidth={3}
              strokeLinecap="round"
              data-part={`stage-${part}`}
            />
          );
        })}

      {session.subagents.length > 0 && (
        <>
          <circle r={orbitR} fill="none" stroke="var(--border-strong)" strokeDasharray="1 3" />
          <g data-part="orbit">
            {moons.map((id, i) => {
              const angle = (i / moons.length) * 2 * Math.PI;
              return (
                <circle
                  key={id}
                  cx={(orbitR * Math.cos(angle)).toFixed(1)}
                  cy={(orbitR * Math.sin(angle)).toFixed(1)}
                  r={4}
                  fill="var(--brand)"
                  stroke="var(--bg-input)"
                  strokeWidth={1.5}
                  data-part="moon"
                />
              );
            })}
            {motion && (
              <animateTransform
                attributeName="transform"
                type="rotate"
                from="0 0 0"
                to="360 0 0"
                dur={`${7 + session.subagents.length}s`}
                repeatCount="indefinite"
              />
            )}
          </g>
          {extra > 0 && (
            <text x={orbitR * 0.72 + 4} y={-orbitR * 0.72 - 2} fontSize={9} fontWeight={700} fill="var(--brand)">
              +{extra}
            </text>
          )}
        </>
      )}

      <circle r={orbitR + 4} fill="transparent" />
      <circle
        r={r}
        fill="var(--bg-input)"
        stroke={colour}
        strokeWidth={selected || hovered ? 3 : 2}
        style={selected ? { filter: `drop-shadow(0 0 6px ${colour})` } : undefined}
      />
      <text textAnchor="middle" dominantBaseline="central" y={0.5} fontSize={11} fontWeight={700} fill={colour} pointerEvents="none">
        {glyph(session)}
      </text>

      {needs && (
        <g data-part="badge" pointerEvents="none">
          <circle cx={r * 0.75} cy={-r * 0.75} r={7} fill="var(--warning)" />
          <text x={r * 0.75} y={-r * 0.75 + 0.5} textAnchor="middle" dominantBaseline="central" fontSize={9} fontWeight={800} fill="#fff">
            {session.need?.kind === "question" ? "?" : "!"}
          </text>
        </g>
      )}

      <g pointerEvents="none" aria-hidden="true" data-part="label">
        {full ? (
          <>
            <text y={labelY} textAnchor="middle" fontSize={11} fontWeight={500} fill="var(--text-base)" style={LABEL_HALO}>
              {label.ref !== null && (
                <tspan fontFamily="var(--font-mono)" fontSize={10} fill="var(--text-muted)">
                  {`${label.ref} `}
                </tspan>
              )}
              {label.title}
            </text>
            <text y={labelY + 13} textAnchor="middle" fontSize={10} fill="var(--text-muted)" style={LABEL_HALO}>
              {status}
            </text>
          </>
        ) : (
          <text y={labelY} textAnchor="middle" fontSize={11} fontWeight={500} fill="var(--text-base)" style={LABEL_HALO}>
            {session.reviews !== null ? uiText("Review") : truncate(session.ref ?? session.title, DENSE_LABEL_CHARS)}
          </text>
        )}
      </g>
    </g>
  );
}
