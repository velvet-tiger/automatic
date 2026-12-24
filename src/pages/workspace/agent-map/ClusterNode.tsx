import { uiText } from "../../../lib/i18n";
import { arc, CLUSTER_R, clusterBuckets, type MapSession, type NodeSlot } from "../../../lib/agentMap";
import { activateOnKey, LABEL_HALO } from "./SessionNode";

/**
 * A busy project's sessions folded into one donut, split by what they are
 * doing, with the count in the middle. Sessions that need the user are
 * never folded in. Clicking it, or Enter, unfolds the project.
 */
export default function ClusterNode({ projectKey, projectName, members, slot, hovered, lit, onHover, onExpand }: {
  projectKey: string;
  projectName: string;
  members: readonly MapSession[];
  slot: NodeSlot;
  hovered: boolean;
  lit: boolean;
  onHover: (hovered: boolean) => void;
  onExpand: () => void;
}) {
  const buckets = clusterBuckets(members);
  const subagents = members.reduce((n, s) => n + s.subagents.length, 0);
  const summary = buckets.map((b) => `${b.count} ${b.label}`).join(" · ");
  let angle = -90;
  return (
    <g
      role="button"
      tabIndex={0}
      aria-label={uiText("{0} sessions in {1}: {2}. Show them all", members.length, projectName, summary)}
      data-node-id={`cluster:${projectKey}`}
      transform={`translate(${slot.x} ${slot.y})`}
      className="cursor-pointer outline-none transition-opacity duration-200 motion-reduce:transition-none"
      opacity={lit ? 1 : 0.1}
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      onFocus={() => onHover(true)}
      onBlur={() => onHover(false)}
      onClick={(e) => {
        e.stopPropagation();
        onExpand();
      }}
      onKeyDown={(e) => activateOnKey(e, onExpand)}
    >
      <circle r={CLUSTER_R} fill="var(--bg-input)" stroke={hovered ? "var(--brand)" : "var(--border-strong)"} />
      {buckets.map((b) => {
        const span = (360 * b.count) / members.length;
        // A single bucket fills the ring: an arc cannot start and end at one point.
        const d = span >= 360 ? arc(33, angle + 2, angle + 358) : arc(33, angle + 2, angle + span - 2);
        angle += span;
        return <path key={b.label} d={d} fill="none" stroke={b.colour} strokeWidth={8} data-part="bucket" />;
      })}
      <g pointerEvents="none" aria-hidden="true">
        <text y={-3} textAnchor="middle" dominantBaseline="central" fontSize={20} fontWeight={700} fill="var(--text-base)">
          {members.length}
        </text>
        <text y={13} textAnchor="middle" fontSize={10} fill="var(--text-muted)">
          {uiText("sessions")}
        </text>
        <text y={56} textAnchor="middle" fontSize={10} fill="var(--text-muted)" style={LABEL_HALO}>
          {summary}
        </text>
        <text y={69} textAnchor="middle" fontSize={10} fill="var(--text-muted)" style={LABEL_HALO}>
          {uiText("{0} subagent{1} running · click to expand", subagents, subagents === 1 ? "" : uiText("s"))}
        </text>
      </g>
    </g>
  );
}
