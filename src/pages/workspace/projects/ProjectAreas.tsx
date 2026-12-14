import { useMemo, type ComponentProps } from "react";
import { mostUrgentState, sessionState, sessionsForProject, type SessionSummary } from "../../../lib/agentSessions";
import { useAgentSessionsEnabled } from "../../../lib/agentSessionsSetting";
import type { ProjectEditorTab } from "../../../lib/contextRail";
import { shownArea, type ProjectArea } from "../../../lib/projectAreas";
import { newSessionBlockedReason } from "../../../lib/workspaceSessions";
import AgentSessions from "../../utilities/AgentSessions";
import { useAgentSessions } from "../../utilities/agent-sessions/AgentSessionsProvider";
import SessionListLayout from "../../utilities/agent-sessions/SessionListLayout";
import AreaSwitcher from "./AreaSwitcher";
import { ProjectEditor } from "./editor/ProjectEditor";

/** The editor props ProjectAreas passes through. It sets the switcher and the Sessions link itself. */
type EditorProps = Omit<ComponentProps<typeof ProjectEditor>, "topBarAccessory" | "onShowAgentSessions">;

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
 * Sessions shows inside the editor, under its top bar, so the project's
 * actions (sync, rebuild, open in, remove) show in both areas. The editor
 * body stays mounted while Sessions shows, so unsaved edits and the open
 * editor tab are kept.
 */
export default function ProjectAreas({
  projectKey,
  projectName,
  hasFolder,
  readOnly,
  area,
  onOpenArea,
  sessions,
  editorProps,
}: ProjectAreasProps) {
  const setting = useAgentSessionsEnabled();
  const { projectFilter } = useAgentSessions();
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

  // The provider takes the open project from App, which hears of it after
  // this project opens. Until then its list and open session are the
  // previous project's, so the area stays empty rather than show them.
  const sessionsArea =
    shown === "sessions" && agentsEnabled === true ? (
      projectFilter !== projectKey ? (
        <div className="h-full" />
      ) : (
      <SessionListLayout>
        {/* Screen readers only. The page shows no title row. */}
        <h1 className="sr-only">{projectName}</h1>
        <div className="flex-1 min-h-0">
          <AgentSessions
            onOpenSettings={(_projectKey, tab) => onOpenArea("settings", tab)}
            newSessionBlocked={newSessionBlockedReason(hasFolder, readOnly)}
          />
        </div>
      </SessionListLayout>
      )
    ) : undefined;

  return (
    <div className="h-full w-full">
      <ProjectEditor
        {...editorProps}
        topBarAccessory={switcher}
        areaContent={sessionsArea}
        onShowAgentSessions={agentsEnabled === true ? () => onOpenArea("sessions") : undefined}
      />
    </div>
  );
}
