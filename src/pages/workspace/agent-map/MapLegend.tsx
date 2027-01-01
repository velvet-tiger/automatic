import { activityColour, type MapActivity } from "../../../lib/agentMap";

const ACTIVITIES: readonly { activity: MapActivity; label: string }[] = [
  { activity: "working", label: "Working" },
  { activity: "waiting", label: "Your turn" },
  { activity: "onOthers", label: "Waiting on others" },
  { activity: "needsYou", label: "Needs you" },
  { activity: "onHold", label: "On hold" },
  { activity: "paused", label: "Paused" },
  { activity: "ended", label: "Ended" },
];

const SHAPES: readonly { mark: string; label: string }[] = [
  { mark: "⬡", label: "Orchestrator" },
  { mark: "◯", label: "Session" },
  { mark: "•", label: "Subagent" },
  { mark: "◔", label: "Stage ring" },
  { mark: "◍", label: "Cluster" },
];

/** The map key: what each colour and shape means. The toolbar shows it in a popover. `id` lets its button point at it. */
export default function MapLegend({ id }: { id?: string }) {
  return (
    <aside
      id={id}
      aria-label="Map key"
      className="grid grid-cols-2 gap-x-3.5 gap-y-1 px-2.5 py-2 text-[11px] text-text-muted"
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
