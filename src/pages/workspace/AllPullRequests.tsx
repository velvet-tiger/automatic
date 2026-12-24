import { uiText } from "../../lib/i18n";
import { useMemo } from "react";
import PullRequests from "../../plugins/github-prs/PullRequests";
import type { PullScope } from "../../plugins/github-prs/logic";
import { mostUrgentState, sessionState, sessionsForProjects, type SessionSummary } from "../../lib/agentSessions";
import { UNGROUPED_SCOPE, type ScopeKeysState, type SessionScope } from "../../lib/sessionScope";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import AreaSwitcher, { type SwitcherArea } from "./projects/AreaSwitcher";

const NO_KEYS: ReadonlySet<string> = new Set();

/**
 * The Pull Requests area of the Workspace's All, group and Other Projects
 * pages. `scope` is the sidebar's group filter: null shows every pull
 * request, with the project picker. A group or Other Projects shows only
 * pull requests tagged with one of its projects, from `scopeKeys`. Until
 * those are read the list says so, and a failed read shows its error, so
 * an unread scope never looks empty or shows pull requests outside it.
 *
 * The area switcher sits in the top bar, as on All sessions. Sessions shows
 * only while `onShowScopeSessions` is set (agents are on), with the dot of
 * the scope's most urgent running session from `sessions`.
 * This page opens the pull requests asked for from a session's chat, in
 * any scope (see `requestOpenPull`). Map, the Agent
 * Map, shows only while `onShowScopeMap` is set.
 * `onOpenScopeSettings` is its Settings: the Workspace front page, or a
 * group's settings page. `onShowScopeProjects` is its Projects, shown
 * only for a group: the group's project list. `onOpenSession` shows a
 * project's Sessions area after "Review with agent" started a session in
 * it.
 */
export default function AllPullRequests({
  scope,
  scopeKeys,
  sessions,
  onShowScopeSessions,
  onShowScopeMap,
  onOpenScopeSettings,
  onShowScopeProjects,
  onOpenSession,
}: {
  scope: SessionScope;
  scopeKeys: ScopeKeysState;
  sessions: readonly SessionSummary[] | null;
  onShowScopeSessions?: () => void;
  onShowScopeMap?: () => void;
  onOpenScopeSettings: () => void;
  onShowScopeProjects: () => void;
  onOpenSession: (projectKey: string) => void;
}) {
  const { projectName } = useAgentSessions();
  const keys = scopeKeys.status === "ready" ? scopeKeys.keys : NO_KEYS;
  const pullScope = useMemo<PullScope | undefined>(
    () => (scope === null ? undefined : { kind: "keys", keys }),
    [scope, keys],
  );
  const notice =
    scopeKeys.status === "loading"
      ? ({ kind: "loading" } as const)
      : scopeKeys.status === "error"
        ? ({ kind: "error", message: scopeKeys.error } as const)
        : undefined;

  const state = useMemo(() => {
    if (sessions === null || onShowScopeSessions === undefined) return null;
    const inScope = scopeKeys.status === "all" ? sessions : sessionsForProjects(sessions, keys, projectName);
    return mostUrgentState(inScope.filter((s) => s.onHold !== true).map(sessionState));
  }, [sessions, onShowScopeSessions, scopeKeys.status, keys, projectName]);

  const groupScope = scope !== null && scope !== UNGROUPED_SCOPE;
  const areas: SwitcherArea[] = [
    ...(onShowScopeSessions ? (["sessions"] as const) : []),
    ...(onShowScopeMap ? (["map"] as const) : []),
    ...(groupScope ? (["projects"] as const) : []),
    "settings",
    "pulls",
  ];
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0">
        <AreaSwitcher
          label={groupScope ? uiText("Group area") : uiText("Workspace area")}
          area="pulls"
          areas={areas}
          sessionState={state}
          onChange={(next) => {
            if (next === "sessions") onShowScopeSessions?.();
            else if (next === "map") onShowScopeMap?.();
            else if (next === "projects") onShowScopeProjects();
            else if (next === "settings") onOpenScopeSettings();
          }}
        />
      </div>
      <div className="flex flex-1 min-h-0">
        <PullRequests scope={pullScope} scopeNotice={notice} onOpenSession={onOpenSession} takesOpenRequests />
      </div>
    </div>
  );
}
