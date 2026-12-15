import { useMemo } from "react";
import PullRequests from "../../plugins/github-prs/PullRequests";
import type { PullScope } from "../../plugins/github-prs/logic";
import type { ProjectArea } from "../../lib/projectAreas";
import { UNGROUPED_SCOPE, type SessionScope } from "../../lib/sessionScope";
import AreaSwitcher from "./projects/AreaSwitcher";

/**
 * The Pull Requests area of the Workspace's All, group and Other Projects
 * pages. `scope` is the sidebar's group filter: null shows every pull
 * request, with the project picker. A group or Other Projects shows only
 * pull requests tagged with one of its projects, `scopeKeys`. Those keys
 * are empty until the scope's projects are read, so no pull request
 * outside the scope shows meanwhile.
 *
 * The area switcher sits in the top bar, as on All sessions. Sessions shows
 * only while `onShowScopeSessions` is set (agents are on).
 * `onOpenScopeSettings` is its Settings: the Workspace front page, or a
 * group's settings page. `onOpenSession` shows a project's Sessions area
 * after "Review with agent" started a session in it.
 */
export default function AllPullRequests({
  scope,
  scopeKeys,
  onShowScopeSessions,
  onOpenScopeSettings,
  onOpenSession,
}: {
  scope: SessionScope;
  scopeKeys: ReadonlySet<string> | null;
  onShowScopeSessions?: () => void;
  onOpenScopeSettings: () => void;
  onOpenSession: (projectKey: string) => void;
}) {
  const pullScope = useMemo<PullScope | undefined>(
    () => (scope === null ? undefined : { kind: "keys", keys: scopeKeys ?? new Set<string>() }),
    [scope, scopeKeys],
  );
  const areas: ProjectArea[] = onShowScopeSessions ? ["sessions", "settings", "pulls"] : ["settings", "pulls"];
  const groupScope = scope !== null && scope !== UNGROUPED_SCOPE;
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0">
        <AreaSwitcher
          label={groupScope ? "Group area" : "Workspace area"}
          area="pulls"
          areas={areas}
          sessionState={null}
          onChange={(next) => {
            if (next === "sessions") onShowScopeSessions?.();
            else if (next === "settings") onOpenScopeSettings();
          }}
        />
      </div>
      <div className="flex flex-1 min-h-0">
        <PullRequests scope={pullScope} onOpenSession={onOpenSession} />
      </div>
    </div>
  );
}
