import { ChevronLeft } from "lucide-react";
import type { ProjectEditorTab } from "../../lib/contextRail";
import { sessionProjectKey } from "../../lib/workspaceSessions";
import AgentSessions from "../utilities/AgentSessions";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";
import SessionListLayout from "../utilities/agent-sessions/SessionListLayout";

/**
 * The All sessions view of the Workspace: every saved session, of every
 * project, including projects that were removed or are not registered.
 * The sidebar holds the project tree. This pane shows the session list in
 * its all-projects mode, then the open session, or the form to
 * start one in any project with a folder. Opened from the front page
 * strip's "Show all". `onBack` returns to the front page.
 * `onOpenSettings` opens a session's project in its Settings area. A
 * session saved under a project name passes that project's key.
 */
export default function AllSessions({ onBack, onOpenSettings }: {
  onBack: () => void;
  onOpenSettings: (projectKey: string, tab?: ProjectEditorTab) => void;
}) {
  const { projects } = useAgentSessions();
  return (
    <div className="flex h-full flex-col bg-bg-base">
      <div className="h-11 px-4 border-b border-border-strong/40 flex items-center flex-shrink-0">
        <button
          type="button"
          onClick={onBack}
          className="flex items-center gap-1 text-text-muted hover:text-text-base transition-colors px-2 py-1 rounded hover:bg-bg-sidebar"
          title="Back to all projects"
        >
          <ChevronLeft size={14} />
          <span className="text-[12px]">Workspace</span>
        </button>
      </div>
      <div className="flex-1 min-h-0">
        <SessionListLayout>
          <div className="flex flex-shrink-0 items-center gap-3 border-b border-border-strong/35 px-6 pt-4 pb-3">
            <h1 className="text-[16px] font-semibold leading-snug text-text-base">All sessions</h1>
          </div>
          <div className="flex-1 min-h-0">
            <AgentSessions onOpenSettings={(project, tab) => onOpenSettings(sessionProjectKey(project, projects), tab)} />
          </div>
        </SessionListLayout>
      </div>
    </div>
  );
}
