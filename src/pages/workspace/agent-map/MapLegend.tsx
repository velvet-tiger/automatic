import { activityColour, type MapActivity } from "../../../lib/agentMap";

const ACTIVITIES: readonly { activity: MapActivity; label: string }[] = [
  { activity: "working", label: "Working" },
  { activity: "waiting", label: "Waiting" },
  { activity: "needsYou", label: "Needs you" },
  { activity: "onHold", label: "On hold" },
  { activity: "ended", label: "Ended" },
];

const SHAPES: readonly { mark: string; label: string }[] = [
  { mark: "⬡", label: "Orchestrator" },
  { mark: "◯", label: "Session" },
  { mark: "•", label: "Subagent" },
  { mark: "◔", label: "Stage ring" },
  { mark: "◍", label: "Cluster" },
];

/** The key over the map's top left: what each colour and shape means. */
export default function MapLegend() {
  return (
    <aside
      aria-label="Map key"
      className="absolute left-3 top-3 grid grid-cols-2 gap-x-3.5 gap-y-1 rounded-lg border border-border-strong/40 bg-bg-input/90 px-2.5 py-2 text-[11px] text-text-muted backdrop-blur-sm"
    >
      <b className="col-span-2 text-[10.5px] font-semibold uppercase tracking-wider text-text-base">Activity</b>
      {ACTIVITIES.map((a) => (
        <span key={a.activity} className="flex items-center">
          <i className="mr-1.5 inline-block h-2 w-2 rounded-full" style={{ background: activityColour(a.activity) }} aria-hidden="true" />
          {a.label}
        </span>
      ))}
      {ACTIVITIES.length % 2 === 1 && <span />}
      <b className="col-span-2 text-[10.5px] font-semibold uppercase tracking-wider text-text-base">Shapes</b>
      {SHAPES.map((s) => (
        <span key={s.label}>
          <span aria-hidden="true">{s.mark}</span> {s.label}
        </span>
      ))}
    </aside>
  );
}
