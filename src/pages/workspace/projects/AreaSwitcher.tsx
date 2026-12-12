import { SESSION_GROUPS, type SessionState } from "../../../lib/agentSessions";
import type { ProjectArea } from "../../../lib/projectAreas";
import SessionDot from "../../utilities/agent-sessions/SessionDot";

const AREAS: readonly { area: ProjectArea; label: string }[] = [
  { area: "sessions", label: "Sessions" },
  { area: "settings", label: "Settings" },
];

/**
 * The Sessions | Settings switcher at the left of an open project's top bar.
 * `sessionState` is the most urgent state of the project's running
 * sessions. It shows as a dot on Sessions, with its name for screen
 * readers. Null shows no dot.
 */
export default function AreaSwitcher({ area, onChange, sessionState }: {
  area: ProjectArea;
  onChange: (area: ProjectArea) => void;
  sessionState: SessionState | null;
}) {
  const stateTitle = sessionState === null ? null : SESSION_GROUPS.find((g) => g.key === sessionState)?.title ?? sessionState;
  return (
    <div
      role="group"
      aria-label="Project area"
      className="flex h-7 flex-shrink-0 items-stretch rounded-md border border-border-strong/50 bg-bg-input p-0.5"
    >
      {AREAS.map(({ area: id, label }) => {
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
            {label}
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
