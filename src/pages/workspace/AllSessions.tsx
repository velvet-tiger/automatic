import { useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";
import type { ProjectEditorTab } from "../../lib/contextRail";
import {
  bulkConfirmText,
  isSetAside,
  mostUrgentState,
  pauseAllTargets,
  sessionState,
  sessionsForProjects,
  stopAllTargets,
  type BulkTargets,
} from "../../lib/agentSessions";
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
 * filter. The area switcher sits in the top bar, and Pause All and Stop All
 * sit at its right end. They act on the sessions this view shows.
 * `onShowScopeProjects` is its Projects: the scope's project list.
 * `onOpenScopeSettings` is its Settings, shown only for a group: the
 * group's settings page. All and Other Projects have no settings page.
 * `onShowScopeMap` is its Map, the Agent Map, shown only while it is set.
 * `onShowScopePulls` is its Pull Requests, shown only while it is set (the
 * GitHub plugin is on). `onOpenSettings` opens a session's project in its
 * Settings area. `onShowInProject` opens a session's project in its
 * Sessions area, where the same session stays open. `onOpenGit` opens a
 * session's project in its Git area, shown only while it is set (the Git
 * plugin is on). A session saved under a project name passes that
 * project's key.
 */
export default function AllSessions({ scope, onOpenScopeSettings, onShowScopeProjects, onShowScopeMap, onShowScopeQueues, onShowScopePulls, onOpenSettings, onShowInProject, onOpenGit, onOpenServer }: {
  scope: SessionScope;
  onOpenScopeSettings: () => void;
  onShowScopeProjects: () => void;
  onShowScopeMap?: () => void;
  /** Opens Queues. Set on the All page only. */
  onShowScopeQueues?: () => void;
  onShowScopePulls?: () => void;
  onOpenSettings: (projectKey: string, tab?: ProjectEditorTab) => void;
  onShowInProject: (projectKey: string) => void;
  onOpenGit?: (projectKey: string) => void;
  /** Shows a dev server in its project's Servers area. */
  onOpenServer?: (projectKey: string, serverId: string) => void;
}) {
  const { projects, sessions, scopeFilter, projectName, orchestrators, pauseAll, stopAll, bulkBusy } = useAgentSessions();
  const [bulkError, setBulkError] = useState<string | null>(null);

  const shown = scopeFilter === null ? sessions : sessionsForProjects(sessions, scopeFilter, projectName);
  const state = mostUrgentState(shown.filter((s) => !isSetAside(s)).map(sessionState));
  const pauseTargets = pauseAllTargets(shown, orchestrators, scopeFilter);
  const stopTargets = stopAllTargets(shown, orchestrators, scopeFilter);
  const pauseCount = pauseTargets.sessionIds.length + pauseTargets.orchestratorIds.length;
  const stopCount = stopTargets.sessionIds.length + stopTargets.orchestratorIds.length;

  /** Asks first, then runs the bulk action. A dialog that cannot open is an error, not a no. */
  const runBulk = async (action: "pause" | "stop", targets: BulkTargets) => {
    setBulkError(null);
    const text = bulkConfirmText(action, targets);
    let confirmed: boolean;
    try {
      confirmed = await ask(text.message, { title: text.title, kind: "warning", okLabel: text.okLabel, cancelLabel: "Cancel" });
    } catch (err: unknown) {
      setBulkError(`Could not show the confirmation: ${String(err)}`);
      return;
    }
    if (!confirmed) return;
    setBulkError(await (action === "pause" ? pauseAll(targets) : stopAll(targets)));
  };

  const groupScope = scope !== null && scope !== UNGROUPED_SCOPE;
  const areas: SwitcherArea[] = [
    "sessions",
    ...(onShowScopeMap ? (["map"] as const) : []),
    "projects",
    ...(groupScope ? (["settings"] as const) : []),
    ...(onShowScopeQueues ? (["queues"] as const) : []),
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
            else if (next === "queues") onShowScopeQueues?.();
            else if (next === "pulls") onShowScopePulls?.();
          }}
        />
        <div className="ml-auto flex items-center gap-2 min-w-0">
          {bulkError !== null && (
            <span role="alert" className="min-w-0 truncate text-[12px] text-danger">
              {bulkError}
            </span>
          )}
          <button
            type="button"
            disabled={pauseCount === 0 || bulkBusy}
            title={pauseCount === 0 ? "Nothing here can pause now" : "Pause the sessions and orchestrators shown here"}
            onClick={() => void runBulk("pause", pauseTargets)}
            className="px-2 py-0.5 rounded-md border border-border-strong/40 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-40 disabled:cursor-not-allowed"
          >
            Pause All
          </button>
          <button
            type="button"
            disabled={stopCount === 0 || bulkBusy}
            title={stopCount === 0 ? "Nothing here can stop now" : "Stop the sessions and orchestrators shown here"}
            onClick={() => void runBulk("stop", stopTargets)}
            className="px-2 py-0.5 rounded-md border border-border-strong/40 text-[12px] text-text-base hover:bg-surface-hover disabled:opacity-40 disabled:cursor-not-allowed"
          >
            Stop All
          </button>
        </div>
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
