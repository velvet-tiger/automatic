import { uiText } from "../../lib/i18n";
import { useEffect, useMemo, useState } from "react";
import { buildMapModel, orchestratorsInScope, projectGroupOf, type MapProject } from "../../lib/agentMap";
import { mostUrgentState, sessionState, sessionsForProjects } from "../../lib/agentSessions";
import { projectKeyOf } from "../../lib/projectIdentity";
import { UNGROUPED_SCOPE, type SessionScope } from "../../lib/sessionScope";
import { useProjectGroups } from "../../lib/useProjectGroups";
import { useReducedMotion } from "../../lib/useReducedMotion";
import { useRunningSubagents } from "../../lib/useRunningSubagents";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import AgentMapView from "./agent-map/AgentMapView";
import AreaSwitcher, { type SwitcherArea } from "./projects/AreaSwitcher";

/** How often the map reads the clock, so sessions that ended a while ago leave it. */
const CLOCK_TICK_MS = 60_000;

/** The heading of the view for `scope`. It is for screen readers; the page shows no visible title. */
function scopeTitle(scope: SessionScope): string {
  if (scope === null) return "Agent map";
  if (scope === UNGROUPED_SCOPE) return "Other Projects agent map";
  return `${scope} agent map`;
}

/** Now, read again every CLOCK_TICK_MS. */
function useClock(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), CLOCK_TICK_MS);
    return () => window.clearInterval(id);
  }, []);
  return now;
}

/**
 * The Map area of the Workspace's All, group and Other Projects pages: a
 * live map of the scope's projects, orchestrators, sessions and running
 * subagents. `scope` is the sidebar's group filter, as on All sessions;
 * the provider narrows the sessions to it. The area switcher sits in the
 * top bar. `onShowScopeSessions` is its Sessions, and is also where Open
 * session and Open orchestrator go after opening the item.
 * `onOpenScopeSettings` is its Settings. `onShowScopeProjects` is its
 * Projects, shown only for a group. `onShowScopePulls` is its Pull
 * Requests, shown only while it is set.
 */
export default function AllAgentMap({ scope, onShowScopeSessions, onOpenScopeSettings, onShowScopeProjects, onShowScopePulls }: {
  scope: SessionScope;
  onShowScopeSessions: () => void;
  onOpenScopeSettings: () => void;
  onShowScopeProjects: () => void;
  onShowScopePulls?: () => void;
}) {
  const { sessions, orchestrators, orchestratorsOn, scopeFilter, projectName, open, openOrchestrator } = useAgentSessions();
  const { summaries, groups } = useProjectGroups();
  const runningSubagents = useRunningSubagents(sessions);
  const reducedMotion = useReducedMotion();
  const now = useClock();

  const shown = useMemo(
    () => (scopeFilter === null ? sessions : sessionsForProjects(sessions, scopeFilter, projectName)),
    [sessions, scopeFilter, projectName],
  );
  const state = mostUrgentState(shown.filter((s) => s.onHold !== true).map(sessionState));

  const model = useMemo(() => {
    const groupOf = projectGroupOf(groups);
    const projects: MapProject[] = summaries
      .map((s) => ({ key: projectKeyOf(s), name: s.name, group: groupOf.get(projectKeyOf(s)) ?? null }))
      .filter((p) => scopeFilter === null || scopeFilter.has(p.key));
    return buildMapModel({
      sessions: shown,
      orchestrators: orchestratorsOn ? orchestratorsInScope(orchestrators, scopeFilter, projectName) : [],
      projects,
      groups: groups.map((g) => g.name).sort((a, b) => a.localeCompare(b)),
      runningSubagents,
      now,
    });
  }, [summaries, groups, scopeFilter, shown, orchestratorsOn, orchestrators, projectName, runningSubagents, now]);

  const groupScope = scope !== null && scope !== UNGROUPED_SCOPE;
  const areas: SwitcherArea[] = [
    "sessions",
    "map",
    ...(groupScope ? (["projects"] as const) : []),
    "settings",
    ...(onShowScopePulls ? (["pulls"] as const) : []),
  ];
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0">
        <AreaSwitcher
          label={groupScope ? uiText("Group area") : uiText("Workspace area")}
          area="map"
          areas={areas}
          sessionState={state}
          onChange={(next) => {
            if (next === "sessions") onShowScopeSessions();
            else if (next === "projects") onShowScopeProjects();
            else if (next === "settings") onOpenScopeSettings();
            else if (next === "pulls") onShowScopePulls?.();
          }}
        />
      </div>
      {/* Screen readers only. The page shows no title row. */}
      <h1 className="sr-only">{scopeTitle(scope)}</h1>
      <div className="flex-1 min-h-0">
        <AgentMapView
          model={model}
          motion={!reducedMotion}
          onOpenSession={(id) => {
            void open(id);
            onShowScopeSessions();
          }}
          onOpenOrchestrator={(id) => {
            openOrchestrator(id);
            onShowScopeSessions();
          }}
        />
      </div>
    </div>
  );
}
