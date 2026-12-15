import { SESSION_GROUPS, type SessionState } from "../../../lib/agentSessions";
import type { ProjectArea } from "../../../lib/projectAreas";
import SessionDot from "../../utilities/agent-sessions/SessionDot";

const LABELS: Readonly<Record<ProjectArea, string>> = {
  sessions: "Sessions",
  settings: "Settings",
  servers: "Servers",
  pulls: "Pull Requests",
};

/** The buttons the All and group pages show. */
const DEFAULT_AREAS: readonly ProjectArea[] = ["sessions", "settings"];

/**
 * The area switcher at the left of the Workspace top bar: an open
 * project's, and the All and group pages'. `areas` are the buttons, in
 * order; the default is Sessions and Settings. `sessionState` is the most
 * urgent state of the running sessions in view. It shows as a dot on
 * Sessions, with its name for screen readers. Null shows no dot.
 * `area` is the pressed button, or null for none (a group's overview,
 * whose Settings is a separate page). `label` names the group of buttons
 * for screen readers.
 */
export default function AreaSwitcher({ area, areas = DEFAULT_AREAS, onChange, sessionState, label = "Project area" }: {
  area: ProjectArea | null;
  areas?: readonly ProjectArea[];
  onChange: (area: ProjectArea) => void;
  sessionState: SessionState | null;
  label?: string;
}) {
  const stateTitle = sessionState === null ? null : SESSION_GROUPS.find((g) => g.key === sessionState)?.title ?? sessionState;
  return (
    <div
      role="group"
      aria-label={label}
      className="flex h-7 flex-shrink-0 items-stretch rounded-md border border-border-strong/50 bg-bg-input p-0.5"
    >
      {areas.map((id) => {
        const active = id === area;
        return (
          <button
            key={id}
            type="button"
            onClick={() => onChange(id)}
            aria-pressed={active}
            className={`flex items-center gap-1.5 rounded px-3 text-[12px] font-medium transition-colors focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50 ${
              active ? "bg-bg-sidebar text-text-base shadow-sm" : "text-text-muted hover:text-text-base"
            }`}
          >
            {LABELS[id]}
            {id === "sessions" && sessionState !== null && (
              <span className="relative text-[10px] leading-none">
                <SessionDot state={sessionState} />
                <span className="sr-only">{stateTitle}</span>
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
