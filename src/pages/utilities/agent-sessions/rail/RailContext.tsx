import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import type { MemoryRecord } from "../../../../components/MemoryBrowser";
import type { McpConnectionStatus } from "../../../../components/McpConnectionBadge";
import type { DevServerStatus } from "../../../../plugins/dev-servers/types";
import type { Feature } from "../../../../plugins/build/Features";
import { usePlugin } from "../../../../plugins/usePlugin";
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
  useDevServerStatuses,
  useMcpLocalStatus,
  useProjectDocs,
  useProjectFeatures,
  useProjectMemoryRecord,
  type DocsIndex,
  type Loaded,
} from "./useRailSources";

/** How long a confirmation such as "Attached to the next message" stays on screen. */
const NOTICE_MS = 2_500;

/** What every rail chip, popover and pinned panel reads and does. */
export interface RailValue {
  sessionId: string;
  /** The project's local key or name. */
  projectKey: string;
  /** The project's folder. */
  directory: string;
  /** The worktree Automatic made for this session, when it runs in one. */
  worktree: { branch: string; folder: string } | null;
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
  /** True when the Dev Servers plugin is on. */
  serversOn: boolean;
  servers: Loaded<DevServerStatus[]>;
  reloadServers: () => Promise<void>;
  git: ProjectGitState;
  /** Add text to the message box. Nothing is sent. */
  insert: (text: string) => void;
  /** Attach files, by absolute path, to the next message. */
  attach: (paths: string[]) => void;
  /** Show a short confirmation in the rail. */
  notify: (text: string) => void;
  notice: string | null;
  openProject: (tab?: ProjectEditorTab) => void;
  /** Open the project's skills, to run one. */
  openSkills: () => void;
  pinned: RailChipId[];
  pin: (id: RailChipId) => void;
  unpin: (id: RailChipId) => void;
}

const RailCtx = createContext<RailValue | null>(null);

export interface RailProviderProps {
  sessionId: string;
  projectKey: string;
  directory: string;
  worktree: { branch: string; folder: string } | null;
  insert: (text: string) => void;
  attach: (paths: string[]) => void;
  openProject: (tab?: ProjectEditorTab) => void;
  openSkills: () => void;
  /** A panel was pinned. The session opens its sidebar to show it. */
  onPinned: () => void;
  children: ReactNode;
}

/**
 * Reads the project around a session once, for the rail and the panels
 * pinned in the sidebar. Pinned panels are remembered for every session.
 */
export function RailProvider(props: RailProviderProps) {
  const { projectKey, onPinned } = props;
  const project = useRailProject(projectKey);
  const docs = useProjectDocs(projectKey);
  const [memories, reloadMemories] = useProjectMemoryRecord(projectKey);
  const mcpStatus = useMcpLocalStatus(projectKey);
  const buildPlugin = usePlugin("build");
  const serversOn = usePlugin("dev-servers");
  // The feature tools refuse a project without the Build tool, so the chip
  // needs both the plugin and the project's tool.
  const buildOn = buildPlugin && (project.project?.tools ?? []).includes("build");
  const [features, reloadFeatures] = useProjectFeatures(projectKey, buildOn);
  const [servers, reloadServers] = useDevServerStatuses(projectKey, serversOn);
  const git = useProjectGitActivity(projectKey, undefined);
  const [pinned, setPinned] = useState<RailChipId[]>(savedPinnedPanels);
  const [featureChoice, setFeatureChoice] = useState<string | null>(() => savedFeatureChoice(props.sessionId));
  const feature = features.status === "loaded" ? pickFeature(features.value, featureChoice) : null;
  const [notice, setNotice] = useState<string | null>(null);
  const noticeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(
    () => () => {
      if (noticeTimer.current) clearTimeout(noticeTimer.current);
    },
    [],
  );

  const notify = useCallback((text: string) => {
    if (noticeTimer.current) clearTimeout(noticeTimer.current);
    setNotice(text);
    noticeTimer.current = setTimeout(() => setNotice(null), NOTICE_MS);
  }, []);

  const changePinned = useCallback((id: RailChipId, on: boolean) => {
    setPinned((current) => {
      const next = toggleId(current, id, on);
      savePinnedPanels(next);
      return next;
    });
  }, []);

  const value: RailValue = {
    sessionId: props.sessionId,
    projectKey,
    directory: props.directory,
    worktree: props.worktree,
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
      saveFeatureChoice(props.sessionId, featureId);
    },
    serversOn,
    servers,
    reloadServers,
    git,
    insert: props.insert,
    attach: props.attach,
    notify,
    notice,
    openProject: props.openProject,
    openSkills: props.openSkills,
    pinned,
    pin: (id) => {
      changePinned(id, true);
      onPinned();
    },
    unpin: (id) => changePinned(id, false),
  };

  return <RailCtx.Provider value={value}>{props.children}</RailCtx.Provider>;
}

/** The rail's state. Throws outside `RailProvider`. */
export function useRail(): RailValue {
  const value = useContext(RailCtx);
  if (!value) throw new Error("useRail must be used inside RailProvider");
  return value;
}

/** The rail's state, or null when the session has no rail. */
export function useOptionalRail(): RailValue | null {
  return useContext(RailCtx);
}
