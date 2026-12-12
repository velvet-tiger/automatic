import type { ProjectEditorTab } from "../../lib/contextRail";
import { mostUrgentState, sessionState, sessionsForProjects } from "../../lib/agentSessions";
import { UNGROUPED_SCOPE, type SessionScope } from "../../lib/sessionScope";
import { sessionProjectKey } from "../../lib/workspaceSessions";
import AgentSessions from "../utilities/AgentSessions";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import SessionListLayout from "../utilities/agent-sessions/SessionListLayout";
import AreaSwitcher from "./projects/AreaSwitcher";

/** The heading of the view for `scope`. */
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
 * filter. The Sessions | Settings switcher sits in the top bar.
 * `onOpenScopeSettings` is its Settings: the Workspace front page, or a
 * group's settings page. `onOpenSettings` opens a session's project in its
 * Settings area. A session saved under a project name passes that
 * project's key.
 */
export default function AllSessions({ scope, onOpenScopeSettings, onOpenSettings }: {
  scope: SessionScope;
  onOpenScopeSettings: () => void;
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
          sessionState={state}
          onChange={(next) => {
            if (next === "settings") onOpenScopeSettings();
          }}
        />
      </div>
      <div className="flex-1 min-h-0">
        <SessionListLayout>
          <div className="flex flex-shrink-0 items-center gap-3 border-b border-border-strong/35 px-6 pt-4 pb-3">
            <h1 className="min-w-0 truncate text-[16px] font-semibold leading-snug text-text-base">{scopeTitle(scope)}</h1>
          </div>
          <div className="flex-1 min-h-0">
            <AgentSessions onOpenSettings={(project, tab) => onOpenSettings(sessionProjectKey(project, projects), tab)} />
          </div>
        </SessionListLayout>
      </div>
    </div>
  );
}
