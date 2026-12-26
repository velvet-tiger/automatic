import type { ProjectEditorTab } from "../../lib/contextRail";
import { isSetAside, mostUrgentState, sessionState, sessionsForProjects } from "../../lib/agentSessions";
import { UNGROUPED_SCOPE, type SessionScope } from "../../lib/sessionScope";
import { sessionProjectKey } from "../../lib/workspaceSessions";
import AgentSessions from "../utilities/AgentSessions";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import SessionListLayout from "../utilities/agent-sessions/SessionListLayout";
import AreaSwitcher, { type SwitcherArea } from "./projects/AreaSwitcher";

/** The heading of the view for `scope`. It is for screen readers; the page shows no visible title. */
function scopeTitle(scope: SessionScope): string {
  if (scope === null) return "All sessions";
  if (scope === UNGROUPED_SCOPE) return "Other Projects sessions";
  return `${scope} sessions`;
}

/**
 * The Sessions area of the Workspace's All, group and Other Projects
 * pages. The sidebar holds the project tree. This pane shows the session
 * list, then the open session, or the form to start one. `scope` is the
 * sidebar's group filter: null shows every saved session, including those
 * of projects that were removed or are not registered. A group or Other
 * Projects shows only its projects' sessions; the provider applies that
 * filter. The area switcher sits in the top bar. `onOpenScopeSettings` is
 * its Settings: the Workspace front page, or a group's settings page.
 * `onShowScopeProjects` is its Projects, shown only for a group: the
 * group's project list. All and Other Projects have no Projects button,
 * because their Settings is already their project list.
 * `onShowScopeMap` is its Map, the Agent Map, shown only while it is set.
 * `onShowScopePulls` is its Pull Requests, shown only while it is set (the
 * GitHub plugin is on). `onOpenSettings` opens a session's project in its
 * Settings area. `onShowInProject` opens a session's project in its
 * Sessions area, where the same session stays open. `onOpenGit` opens a
 * session's project in its Git area, shown only while it is set (the Git
 * plugin is on). A session saved under a project name passes that
 * project's key.
 */
export default function AllSessions({ scope, onOpenScopeSettings, onShowScopeProjects, onShowScopeMap, onShowScopePulls, onOpenSettings, onShowInProject, onOpenGit, onOpenServer }: {
  scope: SessionScope;
  onOpenScopeSettings: () => void;
  onShowScopeProjects: () => void;
  onShowScopeMap?: () => void;
  onShowScopePulls?: () => void;
  onOpenSettings: (projectKey: string, tab?: ProjectEditorTab) => void;
  onShowInProject: (projectKey: string) => void;
  onOpenGit?: (projectKey: string) => void;
  /** Shows a dev server in its project's Servers area. */
  onOpenServer?: (projectKey: string, serverId: string) => void;
}) {
  const { projects, sessions, scopeFilter, projectName } = useAgentSessions();

  const shown = scopeFilter === null ? sessions : sessionsForProjects(sessions, scopeFilter, projectName);
  const state = mostUrgentState(shown.filter((s) => !isSetAside(s)).map(sessionState));

  const groupScope = scope !== null && scope !== UNGROUPED_SCOPE;
  const areas: SwitcherArea[] = [
    "sessions",
    ...(onShowScopeMap ? (["map"] as const) : []),
    ...(groupScope ? (["projects"] as const) : []),
    "settings",
    ...(onShowScopePulls ? (["pulls"] as const) : []),
  ];
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0 ui2:border-line ui2:px-2">
        <AreaSwitcher
          label={groupScope ? "Group area" : "Workspace area"}
          area="sessions"
          areas={areas}
          sessionState={state}
          onChange={(next) => {
            if (next === "map") onShowScopeMap?.();
            else if (next === "projects") onShowScopeProjects();
            else if (next === "settings") onOpenScopeSettings();
            else if (next === "pulls") onShowScopePulls?.();
          }}
        />
      </div>
      <div className="flex-1 min-h-0">
        <SessionListLayout>
          {/* Screen readers only. The page shows no title row. */}
          <h1 className="sr-only">{scopeTitle(scope)}</h1>
          <div className="flex-1 min-h-0">
            <AgentSessions
              onOpenSettings={(project, tab) => onOpenSettings(sessionProjectKey(project, projects), tab)}
              onShowInProject={(project) => onShowInProject(sessionProjectKey(project, projects))}
              onOpenGit={onOpenGit ? (project) => onOpenGit(sessionProjectKey(project, projects)) : undefined}
              onOpenServer={onOpenServer ? (project, serverId) => onOpenServer(sessionProjectKey(project, projects), serverId) : undefined}
            />
          </div>
        </SessionListLayout>
      </div>
    </div>
  );
}
