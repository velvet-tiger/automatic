import type { ProjectEditorTab } from "../../lib/contextRail";
import { mostUrgentState, sessionState, sessionsForProjects } from "../../lib/agentSessions";
import { UNGROUPED_SCOPE, type SessionScope } from "../../lib/sessionScope";
import { sessionProjectKey } from "../../lib/workspaceSessions";
import AgentSessions from "../utilities/AgentSessions";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import SessionListLayout from "../utilities/agent-sessions/SessionListLayout";
import AreaSwitcher from "./projects/AreaSwitcher";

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
 * `onShowScopePulls` is its Pull Requests, shown only while it is set (the
 * GitHub plugin is on). `onOpenSettings` opens a session's project in its
 * Settings area. A session saved under a project name passes that
 * project's key.
 */
export default function AllSessions({ scope, onOpenScopeSettings, onShowScopePulls, onOpenSettings }: {
  scope: SessionScope;
  onOpenScopeSettings: () => void;
  onShowScopePulls?: () => void;
  onOpenSettings: (projectKey: string, tab?: ProjectEditorTab) => void;
}) {
  const { projects, sessions, scopeFilter, projectName } = useAgentSessions();

  const shown = scopeFilter === null ? sessions : sessionsForProjects(sessions, scopeFilter, projectName);
  const state = mostUrgentState(shown.filter((s) => s.onHold !== true).map(sessionState));

  const groupScope = scope !== null && scope !== UNGROUPED_SCOPE;
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0">
        <AreaSwitcher
          label={groupScope ? "Group area" : "Workspace area"}
          area="sessions"
          areas={onShowScopePulls ? ["sessions", "settings", "pulls"] : ["sessions", "settings"]}
          sessionState={state}
          onChange={(next) => {
            if (next === "settings") onOpenScopeSettings();
            else if (next === "pulls") onShowScopePulls?.();
          }}
        />
      </div>
      <div className="flex-1 min-h-0">
        <SessionListLayout>
          {/* Screen readers only. The page shows no title row. */}
          <h1 className="sr-only">{scopeTitle(scope)}</h1>
          <div className="flex-1 min-h-0">
            <AgentSessions onOpenSettings={(project, tab) => onOpenSettings(sessionProjectKey(project, projects), tab)} />
          </div>
        </SessionListLayout>
      </div>
    </div>
  );
}
