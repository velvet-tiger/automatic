import { useMemo, type ComponentProps } from "react";
import { ChevronLeft } from "lucide-react";
import { mostUrgentState, sessionState, sessionsForProject, type SessionSummary } from "../../../lib/agentSessions";
import { useAgentSessionsEnabled } from "../../../lib/agentSessionsSetting";
import type { ProjectEditorTab } from "../../../lib/contextRail";
import { shownArea, type ProjectArea } from "../../../lib/projectAreas";
import { newSessionBlockedReason } from "../../../lib/workspaceSessions";
import AgentSessions from "../../utilities/AgentSessions";
import AreaSwitcher from "./AreaSwitcher";
import { ProjectEditor } from "./editor/ProjectEditor";

/** The editor props ProjectAreas passes through. It sets the switcher and the Sessions link itself. */
type EditorProps = Omit<ComponentProps<typeof ProjectEditor>, "titleAccessory" | "onShowAgentSessions">;

interface ProjectAreasProps {
  /** The open project's local_key, or null in the new project wizard, which has no areas. */
  projectKey: string | null;
  projectName: string;
  /** Whether the project has a folder. A session runs in it. */
  hasFolder: boolean;
  readOnly: boolean;
  /** The area chosen for the project. Sessions shows only while agents are on. */
  area: ProjectArea;
  /** Show `area` for this project. A Settings `tab` opens that editor tab. */
  onOpenArea: (area: ProjectArea, tab?: ProjectEditorTab) => void;
  /** Back to the Workspace front page. */
  onBack: () => void;
  /** Every saved session, for the dot on the Sessions button. Null while not read or agents are off. */
  sessions: readonly SessionSummary[] | null;
  editorProps: EditorProps;
}

/**
 * An open project in the Workspace: its Settings area (the project editor)
 * or its Sessions area (the project's agent sessions). A switcher beside
 * the title moves between them while agents are on. With agents off, or
 * while the setting loads, there is no switcher and Settings shows; the
 * chosen area is kept for when agents are on. The new project wizard
 * renders here too, Settings only, so the editor keeps its state once the
 * new project saves.
 *
 * The editor stays mounted while Sessions shows, so unsaved edits and the
 * open editor tab are kept.
 */
export default function ProjectAreas({
  projectKey,
  projectName,
  hasFolder,
  readOnly,
  area,
  onOpenArea,
  onBack,
  sessions,
  editorProps,
}: ProjectAreasProps) {
  const setting = useAgentSessionsEnabled();
  // The wizard has no Sessions area.
  const agentsEnabled = projectKey === null ? false : setting;
  const shown = shownArea(area, agentsEnabled);

  const state = useMemo(() => {
    if (sessions === null || projectKey === null || agentsEnabled !== true) return null;
    const mine = sessionsForProject(sessions, projectKey, projectName).filter((s) => s.onHold !== true);
    return mostUrgentState(mine.map(sessionState));
  }, [sessions, projectKey, projectName, agentsEnabled]);

  const switcher =
    agentsEnabled === true ? <AreaSwitcher area={shown} onChange={(next) => onOpenArea(next)} sessionState={state} /> : null;

  return (
    <div className="h-full w-full">
      <div className="h-full" hidden={shown !== "settings"}>
        <ProjectEditor
          {...editorProps}
          titleAccessory={switcher}
          onShowAgentSessions={agentsEnabled === true ? () => onOpenArea("sessions") : undefined}
        />
      </div>
      {shown === "sessions" && agentsEnabled === true && (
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
          <div className="flex flex-shrink-0 items-center gap-3 border-b border-border-strong/35 px-6 pt-4 pb-3">
            <h1 className="min-w-0 truncate text-[16px] font-semibold leading-snug text-text-base">{projectName}</h1>
            {switcher}
          </div>
          <div className="flex-1 min-h-0">
            <AgentSessions
              onOpenSettings={(_projectKey, tab) => onOpenArea("settings", tab)}
              newSessionBlocked={newSessionBlockedReason(hasFolder, readOnly)}
            />
          </div>
        </div>
      )}
    </div>
  );
}
