import { SESSION_GROUPS, type SessionState } from "../../../lib/agentSessions";
import type { ProjectArea } from "../../../lib/projectAreas";
import SessionDot from "../../utilities/agent-sessions/SessionDot";

/**
 * A button of the switcher. A project's areas, plus Projects: the project
 * list of the All and group pages, Map: the Agent Map of the All and
 * group pages, and Queues, on the All page only. None is a ProjectArea,
 * because a project never opens on them.
 */
export type SwitcherArea = ProjectArea | "projects" | "map" | "queues";

const LABELS: Readonly<Record<SwitcherArea, string>> = {
  sessions: "Sessions",
  map: "Map",
  projects: "Projects",
  queues: "Queues",
  tasks: "Tasks",
  settings: "Settings",
  servers: "Servers",
  scripts: "Scripts",
  pulls: "Pull Requests",
  git: "Git",
};

/**
 * The area switcher at the left of the Workspace top bar: an open
 * project's, and the All and group pages'. `areas` are the buttons, in
 * order. `sessionState` is the most urgent state of the running sessions
 * in view. It shows as a dot on Sessions, with its name for screen
 * readers. Null shows no dot. `area` is the pressed button, or null for
 * none. `label` names the group of buttons for screen readers. `A` is the
 * kind of button: a project passes ProjectArea, so its `onChange` never
 * receives Projects.
 */
export default function AreaSwitcher<A extends SwitcherArea = ProjectArea>({ area, areas, onChange, sessionState, label = "Project area" }: {
  area: A | null;
  areas: readonly A[];
  onChange: (area: A) => void;
  sessionState: SessionState | null;
  label?: string;
}) {
  const stateTitle = sessionState === null ? null : SESSION_GROUPS.find((g) => g.key === sessionState)?.title ?? sessionState;
  return (
    <div
      role="group"
      aria-label={label}
      className="flex h-7 flex-shrink-0 items-stretch rounded-md border border-border-strong/50 bg-bg-input p-0.5 ui2:gap-0.5 ui2:border-0 ui2:bg-transparent ui2:p-0"
    >
      {areas.map((id) => {
        const active = id === area;
        return (
          <button
            key={id}
            type="button"
            onClick={() => onChange(id)}
            aria-pressed={active}
            className={`flex items-center gap-1.5 rounded px-3 text-[12px] font-medium transition-colors focus:outline-hidden focus-visible:ring-2 focus-visible:ring-brand/50 ui2:rounded-md ${
              active ? "bg-bg-sidebar text-text-base shadow-sm ui2:bg-selected ui2:shadow-none" : "text-text-muted hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
            }`}
          >
            {LABELS[id]}
            {id === "sessions" && sessionState !== null && (
              <span className="relative text-[10px] leading-none ui2:flex">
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
