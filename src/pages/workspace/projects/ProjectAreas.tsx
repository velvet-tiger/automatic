import { useCallback, useMemo, type ComponentProps } from "react";
import { isSetAside, mostUrgentState, savedDraft, sessionState, sessionsForProject, type SessionSummary, type TaskLink } from "../../../lib/agentSessions";
import { useAgentSessionsEnabled } from "../../../lib/agentSessionsSetting";
import { appendToMessage, type ProjectEditorTab } from "../../../lib/contextRail";
import { shownArea, type ProjectArea } from "../../../lib/projectAreas";
import { newSessionBlockedReason } from "../../../lib/workspaceSessions";
import ServersPanel from "../../../plugins/dev-servers/ServersPanel";
import ScriptsPanel from "../../../plugins/scripts/ScriptsPanel";
import PullRequests from "../../../plugins/github-prs/PullRequests";
import TasksArea, { type AreaSessions } from "../../../plugins/tasks/TasksArea";
import { usePlugin } from "../../../plugins/usePlugin";
import AgentSessions from "../../utilities/AgentSessions";
import { useAgentSessions } from "../../utilities/agent-sessions/AgentSessionsProvider";
import { useSessionList } from "../../utilities/agent-sessions/useSessionList";
import SessionListLayout from "../../utilities/agent-sessions/SessionListLayout";
import AreaSwitcher from "./AreaSwitcher";
import GitArea from "./git/GitArea";
import type { GitLinks } from "./git/links";
import { useAskAgent } from "./git/useAskAgent";
import { ProjectEditor } from "./editor/ProjectEditor";

/** The editor props ProjectAreas passes through. It sets the switcher and the session links itself. */
type EditorProps = Omit<ComponentProps<typeof ProjectEditor>, "topBarAccessory" | "areaContent" | "serversAreaShown" | "onShowAgentSessions" | "onSendToAgent">;

interface ProjectAreasProps {
  /** The open project's local_key, or null in the new project wizard, which has no areas. */
  projectKey: string | null;
  projectName: string;
  /** Whether the project has a folder. A session runs in it. */
  hasFolder: boolean;
  /** The project's folder, where its dev servers run. Null when it has none. */
  directory: string | null;
  readOnly: boolean;
  /**
   * The area chosen for the project. Sessions shows only while agents are
   * on, Servers only while the Dev Servers plugin is on, Scripts only while
   * the Scripts plugin is on, Pull Requests only while the GitHub plugin is on, Git only while the Git plugin is on, and Tasks only while the Tasks plugin is on.
   */
  area: ProjectArea;
  /** Show `area` for this project. A Settings `tab` opens that editor tab. */
  onOpenArea: (area: ProjectArea, tab?: ProjectEditorTab) => void;
  /** Shows where Linear API keys are managed, with a way back to this project's Tasks. */
  onManageLinearKeys: () => void;
  /** The dev server to show in the Servers area, once. */
  initialServerId?: string | null;
  onInitialServerConsumed?: () => void;
  /** Show one of this project's dev servers in its Servers area. */
  onOpenServer?: (serverId: string) => void;
  /** Show a project's Sessions area, after "Review with agent" started a session in it. */
  onOpenSession: (projectKey: string) => void;
  /** Every saved session, for the dot on the Sessions button. Null while not read or agents are off. */
  sessions: readonly SessionSummary[] | null;
  editorProps: EditorProps;
}

/**
 * An open project in the Workspace: its Settings area (the project editor),
 * its Sessions area (the project's agent sessions), its Servers area (the
 * project's dev servers), its Scripts area (the project's commands), its
 * Pull Requests area (the GitHub pull requests
 * tagged with the project), its Tasks area (the project's tasks in its
 * tracker, while the Tasks plugin is on) or its Git area (the project's repository). A
 * switcher beside the title moves between them. Sessions is in it while
 * agents are on, Servers while the Dev Servers plugin is on, Scripts while
 * the Scripts plugin is on, Pull Requests
 * while the GitHub plugin is on, and Git while the Git plugin is on. With
 * none on, or while the agents setting loads and every plugin is off, there
 * is no switcher and Settings shows; the chosen area is kept for when its
 * feature is on. The new project wizard renders here too,
 * Settings only, so the editor keeps its state once the new project saves.
 *
 * Sessions, Servers, Scripts, Pull Requests and Git show inside the editor, under its
 * top bar, so the project's actions (sync, rebuild, open in, remove) show
 * in every area. The editor body stays mounted meanwhile, so unsaved edits
 * and the open editor tab are kept.
 */
export default function ProjectAreas({
  projectKey,
  projectName,
  hasFolder,
  directory,
  readOnly,
  area,
  onOpenArea,
  onManageLinearKeys,
  initialServerId,
  onInitialServerConsumed,
  onOpenServer,
  onOpenSession,
  sessions,
  editorProps,
}: ProjectAreasProps) {
  const setting = useAgentSessionsEnabled();
  const { projectFilter, open: openSession, startDraft } = useAgentSessions();
  // The wizard has no Sessions area.
  const agentsEnabled = projectKey === null ? false : setting;
  const pluginServers = usePlugin("dev-servers");
  // The wizard has no Servers area either.
  const serversEnabled = projectKey !== null && pluginServers;
  const pluginPulls = usePlugin("github_prs");
  // Nor a Pull Requests area.
  const pullsEnabled = projectKey !== null && pluginPulls;
  const pluginGit = usePlugin("git");
  // Nor a Git area.
  const gitEnabled = projectKey !== null && pluginGit;
  const pluginScripts = usePlugin("scripts");
  // Nor a Scripts area.
  const scriptsEnabled = projectKey !== null && pluginScripts;
  const pluginTasks = usePlugin("tasks");
  // Nor a Tasks area.
  const tasksEnabled = projectKey !== null && pluginTasks;
  const shown = shownArea(area, agentsEnabled, serversEnabled, pullsEnabled, gitEnabled, scriptsEnabled, tasksEnabled);

  const state = useMemo(() => {
    if (sessions === null || projectKey === null || agentsEnabled !== true) return null;
    const mine = sessionsForProject(sessions, projectKey, projectName).filter((s) => !isSetAside(s));
    return mostUrgentState(mine.map(sessionState));
  }, [sessions, projectKey, projectName, agentsEnabled]);

  const areas = useMemo(() => {
    const list: ProjectArea[] = [];
    if (agentsEnabled === true) list.push("sessions");
    if (tasksEnabled) list.push("tasks");
    list.push("settings");
    if (serversEnabled) list.push("servers");
    if (scriptsEnabled) list.push("scripts");
    if (pullsEnabled) list.push("pulls");
    if (gitEnabled) list.push("git");
    return list;
  }, [agentsEnabled, serversEnabled, scriptsEnabled, pullsEnabled, gitEnabled, tasksEnabled]);

  const switcher =
    areas.length > 1 ? (
      <AreaSwitcher area={shown} areas={areas} onChange={(next) => onOpenArea(next)} sessionState={state} />
    ) : null;

  const newSessionBlocked = newSessionBlockedReason(hasFolder, readOnly);
  /** Opens a new session with `message` in its message box, after any unsent text already there. */
  const sendToAgent =
    agentsEnabled === true && projectKey !== null && newSessionBlocked === null
      ? (message: string) => {
          startDraft(projectKey, appendToMessage(savedDraft(projectKey).text, message));
          onOpenArea("sessions");
        }
      : undefined;

  const serversArea =
    shown === "servers" && projectKey !== null ? (
      <div className="h-full overflow-hidden">
        {/* Screen readers only. The page shows no title row. */}
        <h1 className="sr-only">{projectName}</h1>
        {directory === null ? (
          <p className="p-6 text-[13px] text-text-muted">This project has no folder, so it cannot run dev servers.</p>
        ) : (
          <ServersPanel
            projectKey={projectKey}
            projectDirectory={directory}
            onSendToAgent={sendToAgent}
            initialServerId={initialServerId}
            onInitialServerConsumed={onInitialServerConsumed}
          />
        )}
      </div>
    ) : undefined;

  const scriptsArea =
    shown === "scripts" && projectKey !== null ? (
      <div className="h-full overflow-hidden">
        {/* Screen readers only. The page shows no title row. */}
        <h1 className="sr-only">{projectName}</h1>
        {directory === null ? (
          <p className="p-6 text-[13px] text-text-muted">This project has no folder, so it cannot run scripts.</p>
        ) : (
          <ScriptsPanel key={projectKey} projectKey={projectKey} />
        )}
      </div>
    ) : undefined;

  const pullsScope = useMemo(() => (projectKey === null ? undefined : { kind: "project" as const, key: projectKey }), [projectKey]);
  const pullsArea =
    shown === "pulls" && pullsScope !== undefined ? (
      <div className="flex h-full overflow-hidden">
        <PullRequests scope={pullsScope} onOpenSession={onOpenSession} />
      </div>
    ) : undefined;

  // With agents off App reads no sessions. Their links still show in Tasks.
  const { sessions: savedSessions, error: savedSessionsError } = useSessionList(shown === "tasks" && setting === false);
  const areaSessions = useMemo((): AreaSessions => {
    const all = setting === false ? savedSessions : sessions;
    const list = all === null || projectKey === null ? null : sessionsForProject(all, projectKey, projectName);
    if (agentsEnabled !== true || projectKey === null) return { list, error: setting === false ? savedSessionsError : null, agentsOn: false };
    return {
      list,
      agentsOn: true,
      open: (id) => {
        void openSession(id);
        onOpenArea("sessions");
      },
      start:
        newSessionBlocked === null
          ? (link: TaskLink) => {
              startDraft(projectKey, "", link);
              onOpenArea("sessions");
            }
          : undefined,
    };
  }, [setting, savedSessions, savedSessionsError, sessions, projectKey, projectName, agentsEnabled, newSessionBlocked, openSession, startDraft, onOpenArea]);
  const tasksArea =
    shown === "tasks" && projectKey !== null ? (
      <div className="h-full overflow-hidden">
        {/* Screen readers only. The page shows no title row. */}
        <h1 className="sr-only">{projectName}</h1>
        <TasksArea
          key={projectKey}
          projectKey={projectKey}
          projectName={projectName}
          onOpenIntegrations={onManageLinearKeys}
          sessions={areaSessions}
        />
      </div>
    ) : undefined;

  const openSessions = useCallback(() => onOpenArea("sessions"), [onOpenArea]);
  const askAgent = useAskAgent(projectKey ?? "", openSessions);
  const gitLinks = useMemo((): GitLinks => {
    const links: GitLinks = {};
    if (agentsEnabled === true && sessions !== null && projectKey !== null) {
      links.sessions = sessionsForProject(sessions, projectKey, projectName).map((s) => ({
        id: s.id,
        folder: s.folder,
        worktreeBranch: s.worktreeBranch ?? null,
        repositories: s.repositories,
        updatedAt: s.updatedAt,
      }));
      links.openSession = (id) => {
        void openSession(id);
        onOpenArea("sessions");
      };
    }
    if (agentsEnabled === true && projectKey !== null) links.askAgent = askAgent;
    if (pullsEnabled) links.openPulls = () => onOpenArea("pulls");
    return links;
  }, [agentsEnabled, sessions, projectKey, projectName, openSession, onOpenArea, pullsEnabled, askAgent]);

  const gitArea =
    shown === "git" && projectKey !== null ? (
      <div className="flex h-full overflow-hidden">
        {/* Screen readers only. The page shows no title row. */}
        <h1 className="sr-only">{projectName}</h1>
        {directory === null ? (
          <p className="p-6 text-[13px] text-text-muted">This project has no folder, so it has no repository to show.</p>
        ) : (
          <GitArea projectKey={projectKey} links={gitLinks} />
        )}
      </div>
    ) : undefined;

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
            onOpenGit={gitEnabled ? () => onOpenArea("git") : undefined}
            onOpenServer={serversEnabled && onOpenServer ? (_projectKey, serverId) => onOpenServer(serverId) : undefined}
            newSessionBlocked={newSessionBlocked}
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
        areaContent={sessionsArea ?? tasksArea ?? serversArea ?? scriptsArea ?? pullsArea ?? gitArea}
        serversAreaShown={serversArea !== undefined}
        onShowAgentSessions={agentsEnabled === true ? () => onOpenArea("sessions") : undefined}
        onSendToAgent={sendToAgent}
      />
    </div>
  );
}
