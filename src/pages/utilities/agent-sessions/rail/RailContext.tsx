import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { MemoryRecord } from "../../../../components/MemoryBrowser";
import type { McpConnectionStatus } from "../../../../components/McpConnectionBadge";
import type { DevServerStatus } from "../../../../plugins/dev-servers/types";
import type { ScriptList } from "../../../../plugins/scripts/types";
import type { Feature } from "../../../../plugins/build/Features";
import { FULL_USAGE_SUPPORT, type AgentId, type SessionRepository, type SessionUsage, type TaskLink, type UsageSupport } from "../../../../lib/agentSessions";
import { usePlugin } from "../../../../plugins/usePlugin";
import { useSessionTask, type SessionTask } from "../../../../plugins/tasks/useSessionTask";
import { useInboxState } from "../../../../plugins/github-prs/inboxStore";
import { pullsForBranch } from "../../../../plugins/github-prs/logic";
import type { PullSummary } from "../../../../plugins/github-prs/types";
import {
  pickFeature,
  savedFeatureChoice,
  saveFeatureChoice,
  savedPinnedPanels,
  savePinnedPanels,
  toggleId,
  type ProjectEditorTab,
  type RailChipId,
} from "../../../../lib/contextRail";
import { useProjectGitActivity, type ProjectGitState } from "../../../workspace/projects/editor/useProjectGitActivity";
import { useRailProject, type RailProject } from "./useRailProject";
import {
  loadedValue,
  useDevServerStatuses,
  useMcpLocalStatus,
  useProjectDocs,
  useProjectFeatures,
  useProjectMemoryRecord,
  useProjectScripts,
  useWorktreeGitActivity,
  type DocsIndex,
  type Loaded,
} from "./useRailSources";

/**
 * The open pull requests from a session's worktree branch, read from the
 * shared pull request list that the Pull Requests plugin refreshes.
 */
export interface SessionPulls {
  /** The matching pull requests, newest update first. Empty before the list loads. */
  list: PullSummary[];
  /** Whether a pull request list has loaded, so an empty `list` means none. */
  loaded: boolean;
  /** When the list loaded, in ms since the epoch. */
  refreshedAt: number | null;
  loading: boolean;
  /** Why the last refresh failed. */
  error: string | null;
}

const NO_REPOSITORIES: readonly SessionRepository[] = [];

/** How long a confirmation such as "Attached to the next message" stays on screen. */
const NOTICE_MS = 2_500;

/** What every rail chip, popover and pinned panel reads and does. */
export interface RailValue {
  sessionId: string;
  /** The project's local key or name. */
  projectKey: string;
  /** The session's agent. Missing where no session names one. */
  agent?: AgentId;
  /** The project's folder. */
  directory: string;
  /** The worktree Automatic made for this session, when it runs in one. */
  worktree: { branch: string; folder: string } | null;
  /** The repositories the session works on, when it works on several. Empty for one checkout. */
  repositories: readonly SessionRepository[];
  project: RailProject;
  docs: Loaded<DocsIndex>;
  memories: Loaded<MemoryRecord>;
  reloadMemories: () => Promise<void>;
  mcpStatus: Loaded<Record<string, McpConnectionStatus>>;
  /** True when the Build plugin is on and the project uses it. */
  buildOn: boolean;
  features: Loaded<Feature[]>;
  reloadFeatures: () => Promise<void>;
  /** The feature the chip shows: the one picked for this session, else the newest in progress. */
  feature: Feature | null;
  /** Pick the feature this session works on. Remembered for the session. */
  chooseFeature: (featureId: string) => void;
  /** True when the Tasks plugin is on and the session can have a task. An orchestrator run cannot. */
  tasksOn: boolean;
  /** The tracker task the session is linked to. */
  task: SessionTask;
  /** True when the Dev Servers plugin is on. */
  serversOn: boolean;
  servers: Loaded<DevServerStatus[]>;
  reloadServers: () => Promise<void>;
  /** True when the Scripts plugin is on. */
  scriptsOn: boolean;
  /** The project's scripts, read in the session's own folder. */
  scripts: Loaded<ScriptList>;
  /** The worktree's git state for a worktree session, else the project folder's. "none" for a session over several repositories. */
  git: ProjectGitState;
  /** True when the Pull Requests plugin is on. */
  pullsOn: boolean;
  /** The open pull requests from this session's worktree branch. */
  pulls: SessionPulls;
  /** The session's plan and context reading, or null before the agent reports it. */
  usage: SessionUsage | null;
  /** The model the session uses now. Limits for other models are not shown. */
  selectedModel: string | null;
  /** The session's agent process is running. */
  running: boolean;
  /** False for an orchestrator run, which changes no project files. */
  changesOn: boolean;
  /** Compact the conversation. Absent while it cannot be compacted, such as during a turn. */
  compact?: () => void;
  /** What the session's agent reports about usage, and whether it compacts. */
  usageSupport: UsageSupport;
  /** Read the project, its docs, memories, features, scripts and git state again. */
  refresh: () => void;
  /**
   * True after a sync from the rail while the session ran. The session keeps
   * the config it started with until it starts again.
   */
  syncPending: boolean;
  /** Record a finished sync. Sets `syncPending` when the session is running. */
  markSynced: () => void;
  /** Add text to the message box. Nothing is sent. */
  insert: (text: string) => void;
  /**
   * Attach docs entry `docKey` to the next message. The backend resolves the
   * entry and offers the file only when it is safe. Rejects with the
   * backend's reason when it refuses; nothing is attached then.
   */
  attachProjectDoc: (docKey: string) => Promise<void>;
  /** Show a short confirmation in the rail. */
  notify: (text: string) => void;
  notice: string | null;
  openProject: (tab?: ProjectEditorTab) => void;
  /** Show a dev server in the project's Servers area. Undefined leaves the server names plain. */
  openServer?: (serverId: string) => void;
  /** Open the project's skills, to run one. */
  openSkills: () => void;
  pinned: RailChipId[];
  pin: (id: RailChipId) => void;
  unpin: (id: RailChipId) => void;
  /** The agent is working on a turn. Panels that read the session again when a turn ends use it. */
  turnActive: boolean;
  /**
   * Whether the rail names the worktree's branch, so the title line leaves it
   * out. The Git chip does when it is in the row. In UI 2.0 the rail shares the
   * title line, so the chip also counts when it moved into the menu for space.
   */
  gitInRail: boolean;
  setGitInRail: (shown: boolean) => void;
}

const RailCtx = createContext<RailValue | null>(null);

export interface RailProviderProps {
  sessionId: string;
  projectKey: string;
  /** The session's agent. Missing where no session names one. */
  agent?: AgentId;
  /** The project's folder, or null when the project is not known. Null reads nothing and shows no rail. */
  directory: string | null;
  worktree: { branch: string; folder: string } | null;
  /** The session's place in Tasks. Missing where it cannot be linked to a task, such as an orchestrator run. */
  task?: { projectKey: string; projectName: string; sessionTitle: string; link: TaskLink | null };
  /** See {@link RailValue.repositories}. */
  repositories?: readonly SessionRepository[];
  /** The agent is working on a turn. The rail reads again when a turn ends. */
  turnActive: boolean;
  /** The session's agent process is running. A sync applies when it starts again. */
  running: boolean;
  /** Whether the session has a Changes panel. Missing: it does. */
  changesOn?: boolean;
  /** The session's plan and context reading, for the Usage panel. */
  usage: SessionUsage | null;
  selectedModel: string | null;
  /** Compact the conversation. Absent while it cannot be compacted. */
  compact?: () => void;
  /** What the session's agent reports about usage. Missing: it reports usage and compacts. */
  usageSupport?: UsageSupport;
  insert: (text: string) => void;
  attach: (paths: string[]) => void;
  openProject: (tab?: ProjectEditorTab) => void;
  /** Show a dev server in the project's Servers area. Undefined leaves the server names plain. */
  openServer?: (serverId: string) => void;
  openSkills: () => void;
  /** A panel was pinned. The session opens its sidebar to show it. */
  onPinned: () => void;
  children: ReactNode;
}

/** A short message that clears itself after NOTICE_MS. */
function useNotice(): [string | null, (text: string) => void] {
  const [notice, setNotice] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const notify = useCallback((text: string) => {
    if (timer.current) clearTimeout(timer.current);
    setNotice(text);
    timer.current = setTimeout(() => setNotice(null), NOTICE_MS);
  }, []);
  return [notice, notify];
}

/**
 * Reads the project around a session once, for the rail and the panels
 * pinned in the sidebar, and reads it again when a turn ends or a panel
 * opens. Stays mounted while the project loads, so the session panel
 * inside it is never remounted. Pinned panels are remembered for every session.
 */
export function RailProvider(props: RailProviderProps) {
  const { projectKey, onPinned, sessionId, attach } = props;
  const enabled = props.directory !== null;
  const project = useRailProject(projectKey, enabled);
  const [docs, reloadDocs] = useProjectDocs(projectKey, enabled);
  const [memories, reloadMemories] = useProjectMemoryRecord(projectKey, enabled);
  const mcpStatus = useMcpLocalStatus(projectKey, enabled);
  const buildPlugin = usePlugin("build");
  const serversOn = usePlugin("dev-servers");
  const scriptsOn = usePlugin("scripts");
  const pullsOn = usePlugin("github_prs");
  const tasksPlugin = usePlugin("tasks");
  const tasksOn = enabled && tasksPlugin && props.task !== undefined;
  const task = useSessionTask(props.task ?? { projectKey, projectName: "", sessionTitle: "", link: null }, tasksOn);
  const repositories = props.repositories ?? NO_REPOSITORIES;
  const several = repositories.length > 0;
  const pulls = useSessionPulls(projectKey, pullsOn ? props.worktree?.branch ?? null : null, repositories);
  // The feature tools refuse a project without the Build tool, so the chip
  // needs both the plugin and the project's tool.
  const buildOn = enabled && buildPlugin && (project.project?.tools ?? []).includes("build");
  const [features, reloadFeatures] = useProjectFeatures(projectKey, buildOn);
  const [servers, reloadServers] = useDevServerStatuses(projectKey, enabled && serversOn);
  const [scripts, reloadScripts] = useProjectScripts(projectKey, props.worktree?.folder ?? null, enabled && scriptsOn);
  const [refreshKey, setRefreshKey] = useState(0);
  const inWorktree = props.worktree !== null;
  const projectGit = useProjectGitActivity(enabled && !inWorktree && !several ? projectKey : null, refreshKey);
  const worktreeGit = useWorktreeGitActivity(sessionId, enabled && inWorktree && !several, refreshKey);
  const [pinned, setPinned] = useState<RailChipId[]>(savedPinnedPanels);
  const [featureChoice, setFeatureChoice] = useState<string | null>(() => savedFeatureChoice(sessionId));
  const featureList = loadedValue(features);
  const feature = featureList ? pickFeature(featureList, featureChoice) : null;
  const [notice, notify] = useNotice();
  const [gitInRail, setGitInRail] = useState(false);

  const { reloadProject } = project;
  const refresh = useCallback(() => {
    void reloadProject();
    void reloadDocs();
    void reloadMemories();
    void reloadFeatures();
    void reloadScripts();
    setRefreshKey((k) => k + 1);
  }, [reloadProject, reloadDocs, reloadMemories, reloadFeatures, reloadScripts]);

  const [syncPending, setSyncPending] = useState(false);
  const runningRef = useRef(props.running);
  useEffect(() => {
    // A session that starts again reads the synced config.
    if (props.running && !runningRef.current) setSyncPending(false);
    runningRef.current = props.running;
  }, [props.running]);
  const markSynced = useCallback(() => {
    if (runningRef.current) setSyncPending(true);
  }, []);

  // The agent may change memories, features, scripts or files during a turn.
  const wasActive = useRef(props.turnActive);
  useEffect(() => {
    if (wasActive.current && !props.turnActive) refresh();
    wasActive.current = props.turnActive;
  }, [props.turnActive, refresh]);

  const changePinned = useCallback((id: RailChipId, on: boolean) => {
    setPinned((current) => {
      const next = toggleId(current, id, on);
      savePinnedPanels(next);
      return next;
    });
  }, []);

  const attachProjectDoc = useCallback(
    async (docKey: string) => {
      const path = await invoke<string>("agent_session_offer_project_doc", { sessionId, project: projectKey, docKey });
      attach([path]);
      notify("Attached to the next message");
    },
    [sessionId, projectKey, attach, notify],
  );

  const value: RailValue | null =
    props.directory === null
      ? null
      : {
          sessionId,
          projectKey,
          agent: props.agent,
          directory: props.directory,
          worktree: props.worktree,
          repositories,
          project,
          docs,
          memories,
          reloadMemories,
          mcpStatus,
          buildOn,
          features,
          reloadFeatures,
          feature,
          chooseFeature: (featureId) => {
            setFeatureChoice(featureId);
            saveFeatureChoice(sessionId, featureId);
          },
          tasksOn,
          task,
          serversOn,
          servers,
          reloadServers,
          scriptsOn,
          scripts,
          git: several ? { status: "none" } : inWorktree ? worktreeGit : projectGit,
          pullsOn,
          pulls,
          usage: props.usage,
          selectedModel: props.selectedModel,
          running: props.running,
          changesOn: props.changesOn ?? true,
          compact: props.compact,
          usageSupport: props.usageSupport ?? FULL_USAGE_SUPPORT,
          refresh,
          syncPending,
          markSynced,
          insert: props.insert,
          attachProjectDoc,
          notify,
          notice,
          openProject: props.openProject,
          openServer: props.openServer,
          openSkills: props.openSkills,
          pinned,
          pin: (id) => {
            changePinned(id, true);
            onPinned();
          },
          unpin: (id) => changePinned(id, false),
          turnActive: props.turnActive,
          gitInRail,
          setGitInRail,
        };

  return <RailCtx.Provider value={value}>{props.children}</RailCtx.Provider>;
}

/**
 * The open pull requests from `branch` in project `projectKey`, from the
 * shared pull request list. Starts no request of its own. A null branch,
 * such as a project-folder session or the plugin turned off, matches none.
 * With `repositories`, only pull requests of those count.
 */
function useSessionPulls(projectKey: string, branch: string | null, repositories: readonly SessionRepository[]): SessionPulls {
  const { inbox, refreshedAt, loading, error } = useInboxState();
  const list = useMemo(
    () => (inbox && branch ? pullsForBranch(inbox.pulls, branch, projectKey, repositories.map((r) => r.name)) : []),
    [inbox, branch, projectKey, repositories],
  );
  return { list, loaded: inbox !== null, refreshedAt, loading, error };
}

/** The rail's state. Throws outside `RailProvider` or in a session with no rail. */
export function useRail(): RailValue {
  const value = useContext(RailCtx);
  if (!value) throw new Error("useRail must be used inside RailProvider");
  return value;
}

/** The rail's state, or null when the session has no rail. */
export function useOptionalRail(): RailValue | null {
  return useContext(RailCtx);
}
