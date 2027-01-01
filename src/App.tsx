import { useEffect, useRef, useState, useCallback, type RefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { applyTheme, getStoredTheme, retireOutOfSeasonTheme } from "./lib/theme";
import { applyStoredFonts } from "./lib/typography";
import { useUi2 } from "./lib/ui2";
import { groupRenamedIn } from "./lib/groupEvents";
import { SidebarThemeSwitcher } from "./components/SidebarThemeSwitcher";
import { Snowfall, SnowButton } from "./components/Snowfall";
import { ProfileProvider } from "./contexts/ProfileContext";
import { useCurrentUser } from "./contexts/ProfileContext";
import { initAnalytics, setAnalyticsEnabled, trackNavigation } from "./lib/analytics";

import Skills from "./pages/workspace/Skills";
import SkillStore from "./pages/discover/SkillStore";
import Projects from "./pages/workspace/Projects";
import ProjectGroups from "./pages/workspace/ProjectGroups";
import Templates from "./pages/workspace/Templates";
import Profiles from "./pages/workspace/Profiles";
import Contexts from "./pages/workspace/Contexts";
import Integrations from "./pages/workspace/Integrations";
import McpServers from "./pages/workspace/McpServers";
import Instructions from "./pages/workspace/Instructions";
import Rules from "./pages/workspace/Rules";
import Subagents from "./pages/workspace/Subagents";
import Commands from "./pages/workspace/Commands";
import Hooks from "./pages/workspace/Hooks";
import Providers from "./pages/workspace/Providers";
import LibraryTools from "./pages/workspace/Tools";
import ToolsHome from "./pages/tools/ToolsHome";
import LibraryGenerator from "./pages/tools/LibraryGenerator";
import McpSetup from "./pages/tools/McpSetup";
import Usage from "./pages/tools/Usage";
import TokenEstimator from "./pages/utilities/TokenEstimator";
import AiPlayground from "./pages/utilities/AiPlayground";
import { AgentSessionsProvider } from "./pages/utilities/agent-sessions/AgentSessionsProvider";
import { useAgentSessions } from "./pages/utilities/agent-sessions/AgentSessionsProvider";
import { useNewSessionShortcut } from "./pages/utilities/agent-sessions/useNewSessionShortcut";
import { useSessionList } from "./pages/utilities/agent-sessions/useSessionList";
import Recommendations from "./pages/Recommendations";
import Settings from "./pages/Settings";
import Library from "./pages/library/Library";
import { LIBRARY_GROUPS } from "./lib/libraryGroups";
import Discover from "./pages/discover/Discover";
import DiscoverTemplates from "./pages/discover/DiscoverTemplates";
import DiscoverIntegrations from "./pages/discover/DiscoverIntegrations";
import DiscoverMcp from "./pages/discover/DiscoverMcp";
import FirstRunWizard from "./pages/FirstRunWizard";
import { TaskLogProvider, useTaskLog } from "./contexts/TaskLogContext";
import TaskLog from "./components/TaskLog";
import { UpdateProvider } from "./contexts/UpdateContext";
import UpdateToast from "./components/UpdateToast";
import SettingsFileBanner from "./components/SettingsFileBanner";
import WhatsNewModal from "./components/WhatsNewModal";
import RemoteInstallDialog from "./components/RemoteInstallDialog";
import WorkspaceSidebar from "./components/WorkspaceSidebar";
import { AgentCommandsProvider } from "./components/terminal/AgentCommands";
import { TerminalProvider, useTerminal } from "./components/terminal/TerminalContext";
import { TerminalToggleButton, useTerminalShortcut } from "./components/terminal/TerminalPanel";
import { TerminalDock, TerminalDockProvider } from "./components/terminal/TerminalDock";
import { RightPanelProvider, useRightPanel } from "./components/rightPanel/RightPanelContext";
import RightPanel, { RightPanelToggleButton, useRightPanelShortcut } from "./components/rightPanel/RightPanel";
import { LINEAR_ID } from "./lib/integrations";
import { loadProjectSummaries, projectKeyOf } from "./lib/projectIdentity";
import { sessionShellFolder, shellFolderFor } from "./lib/terminal";
import { sessionProjectKey } from "./lib/workspaceSessions";
import ColumnResizeHandle from "./components/ColumnResizeHandle";
import Featured from "./pages/community/Featured";
import DevServersOverview from "./plugins/dev-servers/DevServersOverview";
import MaildevOverview from "./plugins/maildev/MaildevOverview";
import PullRequests from "./plugins/github-prs/PullRequests";
import { InboxPoller } from "./plugins/github-prs/useInboxPoller";
import { onShowTaskRequested } from "./plugins/tasks/showTask";
import { TaskLinkToast } from "./plugins/tasks/TaskLinkToast";
import { useForgetTasksWhenOff } from "./plugins/tasks/useTasksRefresh";
import { InboxTaskLog } from "./plugins/github-prs/InboxTaskLog";
import { clearInbox } from "./plugins/github-prs/inboxStore";
import { onOpenPullRequested } from "./plugins/github-prs/openPull";
import { usePlugin, usePluginState } from "./plugins/usePlugin";
import { ClipboardList, Code, Server, ServerCog, LayoutTemplate, Bot, Layers, BookMarked, Library as LibraryIcon, Store, Settings as SettingsIcon, ScrollText, Sparkles, Plug, Puzzle, Lightbulb, List, Wrench, MessagesSquare, Terminal, Webhook, PanelLeft, Star, RefreshCw, Hash, FlaskConical, Gauge, Mail, GitPullRequest } from "lucide-react";
import { flag } from "./lib/flags";
import { useAgentSessionsEnabled } from "./lib/agentSessionsSetting";
import { useAgentMapEnabled } from "./lib/agentMapSetting";
import { useOpenSettingsPageEvents } from "./lib/settingsNavigation";
import { migrateSavedSection, migrateSavedTab, migrateSidebarStates } from "./lib/savedNavigation";
import { clampProjectWidth } from "./lib/sessionColumns";
import { useSessionColumnWidths } from "./lib/useSessionColumnWidths";
import { ALL_MAP_TAB, ALL_PULLS_TAB, ALL_QUEUES_TAB, ALL_SESSIONS_TAB, DEFAULT_TAB, SECTION_LABELS, SECTIONS, knownTabs, sectionForTab, type Section } from "./lib/sections";
import AllSessions from "./pages/workspace/AllSessions";
import AllPullRequests from "./pages/workspace/AllPullRequests";
import AllAgentMap from "./pages/workspace/AllAgentMap";
import AllQueues from "./pages/workspace/AllQueues";
import { UNGROUPED_SCOPE, useScopeProjectKeys, useScopeProjectKeysState } from "./lib/sessionScope";
import { shownArea, type ProjectArea } from "./lib/projectAreas";
import { useProjectArea } from "./lib/useProjectArea";
import type { ProjectEditorTab } from "./lib/contextRail";
import CloudSync from "./pages/CloudSync";
import graphLogo from "../logos/graph_5.svg";
import "./App.css";

// ── Section / Tab mapping ────────────────────────────────────────────────────

/** Every tab the content area renders. Saved navigation is read against these. */
const ALL_TABS = knownTabs(SECTIONS);

// ── Small helper components ──────────────────────────────────────────────────

/**
 * Small icon button that toggles the Task Log panel open/closed.
 * Must be rendered inside TaskLogProvider.
 */
function TaskLogToggleButton() {
  const { isVisible, show, dismiss } = useTaskLog();

  return (
    <button
      onClick={isVisible ? dismiss : show}
      className="flex items-center justify-center w-[26px] h-[26px] rounded-md text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base transition-colors"
      aria-label={isVisible ? "Close task log" : "Open task log"}
      title={isVisible ? "Close task log" : "Open task log"}
    >
      <List size={14} />
    </button>
  );
}

/**
 * The class of the top bar's links from a Library page to its Discover page.
 * UI 2.0 draws them quiet. It leaves out `bg-brand` rather than cover it,
 * because some themes recolour the text of every `.bg-brand` element.
 */
function discoverButtonClass(ui2: boolean): string {
  return ui2
    ? "flex h-[26px] items-center gap-1.5 px-2.5 rounded-md text-[11px] font-medium text-text-base hover:bg-hovered transition-colors border border-line"
    : "flex h-[26px] items-center gap-1.5 px-2.5 rounded-md text-[11px] font-medium bg-brand hover:bg-brand-hover text-white shadow-sm transition-colors border border-transparent";
}

/**
 * Bootstraps Amplitude analytics once the user profile and settings are loaded.
 * Rendered inside ProfileProvider so it can access useCurrentUser().
 */
function AnalyticsBootstrap() {
  const { userId, isLoaded } = useCurrentUser();
  const initialised = useRef(false);

  useEffect(() => {
    if (!isLoaded || initialised.current) return;
    initialised.current = true;

    async function boot() {
      try {
        const settings: any = await invoke("read_settings");
        const enabled: boolean = settings?.analytics_enabled ?? true;
        await initAnalytics(userId ?? "anonymous", enabled);
      } catch (e) {
        console.error("[analytics] Failed to read settings for analytics init:", e);
        await initAnalytics(userId ?? "anonymous", false);
      }
    }

    boot();
  }, [isLoaded, userId]);

  return null;
}

/**
 * Starts a new agent session on ⌘N (Ctrl+N off macOS) while `enabled`
 * (a project's Sessions area shows). It does what the sidebar's "New
 * session" button does. Rendered inside AgentSessionsProvider so it can
 * reach `showNew`.
 */
function NewSessionShortcut({ enabled }: { enabled: boolean }) {
  const { showNew } = useAgentSessions();
  useNewSessionShortcut(enabled, showNew);
  return null;
}

/**
 * Keeps `folderRef` set to the folder a new terminal tab should start in
 * for the open session, or null when none is open. Rendered inside
 * AgentSessionsProvider, which TerminalProvider wraps, so the terminal's
 * folder callback reads the ref instead of the sessions context.
 */
function TerminalSessionFolder({ folderRef }: { folderRef: RefObject<string | null> }) {
  const { feed, sessions, projects, projectDirectory } = useAgentSessions();
  const openSessionId = feed?.sessionId ?? null;
  useEffect(() => {
    folderRef.current = sessionShellFolder(openSessionId, sessions, (project) =>
      projectDirectory(sessionProjectKey(project, projects)),
    );
  }, [folderRef, openSessionId, sessions, projects, projectDirectory]);
  return null;
}

/** Toggles the terminal panel on Ctrl+`. Rendered inside TerminalProvider. */
function TerminalShortcut() {
  const { toggle } = useTerminal();
  useTerminalShortcut(toggle);
  return null;
}

/** Toggles the right panel on its shortcut. Rendered inside RightPanelProvider. */
function RightPanelShortcut() {
  const { toggle } = useRightPanel();
  useRightPanelShortcut(toggle);
  return null;
}

function App() {
  const ui2 = useUi2();
  const devServersEnabled = usePlugin("dev-servers");
  // null until settings.json is read.
  const agentSessionsEnabled = useAgentSessionsEnabled();
  const agentMapSetting = useAgentMapEnabled();
  /** The Agent Map needs agents and its own setting. Null while it is not yet known. */
  const agentMapEnabled =
    agentSessionsEnabled === false || agentMapSetting === false
      ? false
      : agentSessionsEnabled === true && agentMapSetting === true
        ? true
        : null;
  const maildevEnabled = usePlugin("maildev");
  // The right panel measures the room it shares with the main content.
  const mainRef = useRef<HTMLElement>(null);
  // null until plugin state is read.
  const githubPrsState = usePluginState("github_prs");
  const githubPrsEnabled = githubPrsState === true;
  const gitAreaEnabled = usePlugin("git");
  const scriptsEnabled = usePlugin("scripts");
  const tasksEnabled = usePlugin("tasks");
  useForgetTasksWhenOff(tasksEnabled);

  // ── Active tab + section state ───────────────────────────────────────────
  const [activeTab, setActiveTab] = useState(() => {
    // Migrate legacy "nexus." localStorage keys to "automatic." prefix
    const legacy = localStorage.getItem("nexus.activeTab");
    if (legacy) {
      localStorage.setItem("automatic.activeTab", legacy);
      localStorage.removeItem("nexus.activeTab");
    }
    const saved = localStorage.getItem("automatic.activeTab") || legacy;
    return migrateSavedTab(saved, ALL_TABS);
  });

  const [activeSection, setActiveSection] = useState<Section>(() => {
    if (activeTab === "settings") {
      // When settings is active, restore last real section for the sidebar
      return migrateSavedSection(localStorage.getItem("automatic.activeSection"), SECTIONS);
    }
    return sectionForTab(activeTab);
  });

  // ── Per-section sidebar collapsed state ────────────────────────────────────
  const SIDEBAR_COLLAPSED_DEFAULTS: Record<Section, boolean> = {
    projects: false,
    library: false,
    discover: false,
    tools: false,
  };

  const [sidebarBySection, setSidebarBySection] = useState<Record<Section, boolean>>(() => {
    try {
      const saved = localStorage.getItem("automatic.sidebarBySection");
      if (saved) {
        const parsed = JSON.parse(saved) as Record<string, boolean>;
        // Merge with defaults so new sections get their default value.
        return { ...SIDEBAR_COLLAPSED_DEFAULTS, ...migrateSidebarStates(parsed, SECTIONS) };
      }
    } catch { /* ignore parse errors */ }
    // Migrate legacy single-value setting
    const legacy = localStorage.getItem("automatic.sidebarCollapsed");
    if (legacy !== null) {
      const val = legacy === "true";
      return { projects: val, library: val, discover: val, tools: val };
    }
    return { ...SIDEBAR_COLLAPSED_DEFAULTS };
  });

  const sidebarCollapsed = sidebarBySection[activeSection] ?? false;

  // ── Open project and its area (Settings, Sessions, Tasks, Servers, Scripts, Pull Requests or Git)
  const projectPageShown = activeTab === "projects";
  const {
    openKey: activeProjectKey,
    area: projectArea,
    projectOpened,
    requestArea,
  } = useProjectArea(projectPageShown, agentSessionsEnabled, devServersEnabled, githubPrsEnabled, gitAreaEnabled, scriptsEnabled, tasksEnabled);
  // A new terminal tab starts in the open session's folder while a sessions
  // view shows one, else in the selected project's folder. Read when the tab opens.
  const activeProjectKeyRef = useRef(activeProjectKey);
  activeProjectKeyRef.current = activeProjectKey;
  const sessionFolderRef = useRef<string | null>(null);
  const sessionsColumnShownRef = useRef(false);
  const terminalFolder = useCallback(async (): Promise<string | null> => {
    if (sessionsColumnShownRef.current && sessionFolderRef.current !== null) return sessionFolderRef.current;
    const key = activeProjectKeyRef.current;
    if (key === null) return null;
    const projects = (await loadProjectSummaries()).map((summary) => ({ key: projectKeyOf(summary), directory: summary.directory }));
    return shellFolderFor(key, projects);
  }, []);
  /** A project's Sessions area is in front. */
  const sessionsAreaShown =
    agentSessionsEnabled === true &&
    projectPageShown &&
    activeProjectKey !== null &&
    shownArea(projectArea, agentSessionsEnabled, devServersEnabled, githubPrsEnabled, gitAreaEnabled, scriptsEnabled, tasksEnabled) === "sessions";
  /** A project's Pull Requests area is in front. */
  const pullsAreaShown =
    githubPrsEnabled &&
    projectPageShown &&
    activeProjectKey !== null &&
    shownArea(projectArea, agentSessionsEnabled, devServersEnabled, githubPrsEnabled, gitAreaEnabled, scriptsEnabled, tasksEnabled) === "pulls";
  /** A project's Git area is in front. */
  const gitAreaShown =
    gitAreaEnabled &&
    projectPageShown &&
    activeProjectKey !== null &&
    shownArea(projectArea, agentSessionsEnabled, devServersEnabled, githubPrsEnabled, gitAreaEnabled, scriptsEnabled, tasksEnabled) === "git";
  /** The All pull requests view (every project's, or a group's) is in front. */
  const allPullsShown = githubPrsEnabled && activeTab === ALL_PULLS_TAB;
  /** The All sessions view (every project's sessions) is in front. */
  const allSessionsShown = agentSessionsEnabled === true && activeTab === ALL_SESSIONS_TAB;
  /** The Agent Map (every project's, or a group's) is in front. */
  const allMapShown = agentMapEnabled === true && activeTab === ALL_MAP_TAB;
  /** Queues is in front. */
  const allQueuesShown = agentSessionsEnabled === true && activeTab === ALL_QUEUES_TAB;
  /** A Sessions area or All sessions is in front: the session list shows, under the top bar. */
  const sessionsColumnShown = sessionsAreaShown || allSessionsShown;
  sessionsColumnShownRef.current = sessionsColumnShown;
  /**
   * Every saved session, read once here: the project tree's dots, the
   * cards and the switcher dot all use it.
   */
  const { sessions: sessionList } = useSessionList(agentSessionsEnabled === true);
  const sidebarHidden = sidebarCollapsed || activeTab === "settings" || activeTab === "sync";
  /** The project tree width (the Workspace sidebar), and whether its divider is being dragged. */
  const [columnWidths, setColumnWidths] = useSessionColumnWidths();
  const [columnDragging, setColumnDragging] = useState(false);
  /** The Workspace sidebar is the project tree, the same resizable width in every area. */
  const treeSidebarShown = activeSection === "projects" && !sidebarHidden;

  const setSidebarCollapsed = useCallback((valueOrFn: boolean | ((prev: boolean) => boolean)) => {
    setSidebarBySection((prev) => {
      const current = prev[activeSection] ?? false;
      const next = typeof valueOrFn === "function" ? valueOrFn(current) : valueOrFn;
      return { ...prev, [activeSection]: next };
    });
  }, [activeSection]);

  useEffect(() => {
    localStorage.setItem("automatic.sidebarBySection", JSON.stringify(sidebarBySection));
  }, [sidebarBySection]);

  // ── Group filter for Projects page ────────────────────────────────────────
  const [activeGroupFilter, setActiveGroupFilter] = useState<string | null>(null);

  // A renamed group stays the active filter under its new name.
  useEffect(() => {
    const handler = (event: Event) => {
      const renamed = groupRenamedIn(event);
      if (!renamed) return;
      setActiveGroupFilter((current) => (current === renamed.from ? renamed.to : current));
    };
    window.addEventListener("groups-updated", handler);
    return () => window.removeEventListener("groups-updated", handler);
  }, []);

  /** The projects whose sessions All sessions and the Agent Map show: the group filter's, or null for every project. */
  const sessionScopeKeys = useScopeProjectKeys(allSessionsShown || allMapShown ? activeGroupFilter : null);
  /** The projects whose pull requests All pull requests shows, with their read state. */
  const pullScopeKeys = useScopeProjectKeysState(allPullsShown ? activeGroupFilter : null);

  /** The project last open on the Projects page, or null for its list. Kept after the page unmounts. */
  const projectsPageKeyRef = useRef<string | null>(null);

  const handleProjectsPageProject = useCallback((key: string | null) => {
    projectsPageKeyRef.current = key;
    projectOpened(key);
  }, [projectOpened]);

  // ── Pending navigation state ─────────────────────────────────────────────
  /** local_key (or, for an orphan row, the name) of the project to open. */
  const [pendingProjectKey, setPendingProjectKey] = useState<string | null>(null);
  const [pendingProjectTab, setPendingProjectTab] = useState<string | null>(null);
  /** The dev server to show once its project's Servers area opens. */
  const [pendingServerId, setPendingServerId] = useState<string | null>(null);
  const [pendingTemplate, setPendingTemplate] = useState<string | null>(null);
  const [pendingSkill, setPendingSkill] = useState<string | null>(null);
  const [pendingCreateWithTemplate, setPendingCreateWithTemplate] = useState<string | null>(null);
  const [projectsResetKey, setProjectsResetKey] = useState(0);
  const [skillStoreResetKey, setSkillStoreResetKey] = useState(0);
  const [discoverTemplatesResetKey, setDiscoverTemplatesResetKey] = useState(0);
  const [discoverIntegrationsResetKey, setDiscoverIntegrationsResetKey] = useState(0);
  const [discoverMcpResetKey, setDiscoverMcpResetKey] = useState(0);
  const [pendingSkillStoreId, setPendingSkillStoreId] = useState<string | null>(null);
  const [pendingSkillStoreQuery, setPendingSkillStoreQuery] = useState<string | null>(null);
  const [pendingSkillStoreResult, setPendingSkillStoreResult] = useState<{ id: string; name: string; source: string; installs: number } | null>(null);
  const [pendingMcpSlug, setPendingMcpSlug] = useState<string | null>(null);
  const [pendingMcpQuery, setPendingMcpQuery] = useState<string | null>(null);
  const [pendingDiscoverTemplate, setPendingDiscoverTemplate] = useState<string | null>(null);
  const [pendingIntegration, setPendingIntegration] = useState<string | null>(null);
  /** The project whose Tasks area sent the user to Integrations. In memory only, until they leave that page. */
  const [tasksProject, setTasksProject] = useState<string | null>(null);
  useEffect(() => {
    if (activeTab !== "integrations") setTasksProject(null);
  }, [activeTab]);
  const [pendingDiscoverIntegration, setPendingDiscoverIntegration] = useState<string | null>(null);
  const [pendingMcpServer, setPendingMcpServer] = useState<string | null>(null);
  const [pendingGroup, setPendingGroup] = useState<string | null>(null);
  const [pendingCommand, setPendingCommand] = useState<string | null>(null);
  const [pendingRule, setPendingRule] = useState<string | null>(null);
  const [pendingSettingsPage, setPendingSettingsPage] = useState<string | null>(null);

  // ── Deep-link install dialog ────────────────────────────────────────────
  const [deepLinkInstall, setDeepLinkInstall] = useState<{
    repo: string;
    git_ref: string | null;
    directory: string | null;
  } | null>(null);

  useEffect(() => {
    // The app keeps a link until this page collects it, because one can
    // arrive before the page listens. The event only says to ask again.
    const collect = () => {
      invoke<{ repo: string; git_ref: string | null; directory: string | null } | null>("take_install_link")
        .then((link) => {
          if (link) setDeepLinkInstall(link);
        })
        .catch((e) => console.error("Could not read the install link:", e));
    };
    const unlisten = listen("deep-link://install", collect);
    unlisten.then(collect);
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  // ── App version ──────────────────────────────────────────────────────────
  const [appVersion, setAppVersion] = useState<string>("");
  useEffect(() => { getVersion().then(setAppVersion).catch(() => {}); }, []);

  // ── Theme Init ───────────────────────────────────────────────────────────
  useEffect(() => {
    retireOutOfSeasonTheme(new Date());
    applyTheme(getStoredTheme());
    applyStoredFonts();
  }, []);

  // A seasonal theme ends while the app may be open, so check again on focus and every hour.
  useEffect(() => {
    const check = () => {
      retireOutOfSeasonTheme(new Date());
    };
    const timer = window.setInterval(check, 60 * 60 * 1000);
    window.addEventListener("focus", check);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", check);
    };
  }, []);

  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const handleChange = () => {
      if (getStoredTheme() === "system") {
        applyTheme("system");
      }
    };
    mq.addEventListener("change", handleChange);
    return () => mq.removeEventListener("change", handleChange);
  }, []);

  // ── First-run wizard ─────────────────────────────────────────────────────
  const [showWizard, setShowWizard] = useState<boolean | null>(null);
  const [wizardIsReopen, setWizardIsReopen] = useState(false);

  // Settings that cannot be read hide the wizard: it could not save its
  // answers. SettingsFileBanner offers Reset, which runs this check again.
  const checkWizard = useCallback(async () => {
    try {
      const settings: any = await invoke("read_settings");
      setShowWizard(!(settings?.wizard_completed ?? false));
    } catch {
      setShowWizard(false);
    }
  }, []);

  useEffect(() => {
    checkWizard();
  }, [checkWizard]);

  const handleWizardComplete = (answers: { analyticsEnabled: boolean; createdProjectName?: string }) => {
    setAnalyticsEnabled(answers.analyticsEnabled);
    setShowWizard(false);
    if (answers.createdProjectName) {
      navigateToProject(answers.createdProjectName);
    } else {
      setActiveTabWithSection("projects");
    }
  };

  // ── Persist active tab + section ─────────────────────────────────────────
  useEffect(() => {
    localStorage.setItem("automatic.activeTab", activeTab);
  }, [activeTab]);

  useEffect(() => {
    localStorage.setItem("automatic.activeSection", activeSection);
  }, [activeSection, activeTab]);

  const activeTabRef = useRef(activeTab);
  activeTabRef.current = activeTab;

  // All sessions and Queues need agents, and the Agent Map needs agents and
  // its own setting. Once a needed setting reads as off, a saved tab goes to
  // the front page. While they load, nothing moves.
  useEffect(() => {
    if (agentSessionsEnabled === false && activeTab === ALL_SESSIONS_TAB) setActiveTab("projects");
    if (agentSessionsEnabled === false && activeTab === ALL_QUEUES_TAB) setActiveTab("projects");
    if (agentMapEnabled === false && activeTab === ALL_MAP_TAB) setActiveTab("projects");
  }, [agentSessionsEnabled, agentMapEnabled, activeTab]);

  // Queues covers every project. A group filter leaves it for the group's sessions.
  useEffect(() => {
    if (activeTab === ALL_QUEUES_TAB && activeGroupFilter !== null) setActiveTab(ALL_SESSIONS_TAB);
  }, [activeTab, activeGroupFilter]);

  // All pull requests needs the GitHub plugin. Once plugin state reads it
  // as off, a saved All pull requests tab goes to the front page.
  useEffect(() => {
    if (githubPrsState === false && activeTab === ALL_PULLS_TAB) setActiveTab("projects");
  }, [githubPrsState, activeTab]);

  // With the GitHub plugin off, the stored pull request list (private
  // titles and logins) is forgotten. Not while plugin state is unread.
  useEffect(() => {
    if (githubPrsState === false) clearInbox();
  }, [githubPrsState]);

  /**
   * The Projects page unmounts when the user leaves it. On the way back it
   * reopens its last project, on that project's last area. A project a
   * caller already asked to open wins.
   */
  const reopenProjectOnEntry = useCallback((tabId: string) => {
    if (tabId !== "projects" || activeTabRef.current === "projects") return;
    const key = projectsPageKeyRef.current;
    if (key !== null) setPendingProjectKey((pending) => pending ?? key);
  }, []);

  // ── Section-aware tab setter ─────────────────────────────────────────────
  const setActiveTabWithSection = useCallback((tabId: string) => {
    reopenProjectOnEntry(tabId);
    const section = sectionForTab(tabId);
    setActiveSection(section);
    setActiveTab(tabId);
  }, [reopenProjectOnEntry]);

  // A pull request link in a session's chat opens the Workspace's Pull
  // Requests area, in the current group, which takes the request when it
  // mounts.
  useEffect(() => onOpenPullRequested(() => setActiveTabWithSection(ALL_PULLS_TAB)), [setActiveTabWithSection]);

  /** Opens the Agent Map. Undefined while the map is off, so no Map button shows. */
  const showScopeMap = agentMapEnabled === true ? () => setActiveTabWithSection(ALL_MAP_TAB) : undefined;

  /** Opens Queues. Undefined while agents are off and for a group, so no Queues button shows. */
  const showScopeQueues =
    agentSessionsEnabled === true && activeGroupFilter === null ? () => setActiveTabWithSection(ALL_QUEUES_TAB) : undefined;

  // ── Navigation helpers ───────────────────────────────────────────────────
  /**
   * Open a project. `projectKey` is the project's local_key; a name is
   * accepted too and resolved by the Projects page (used for rows that name
   * a project with no key). `area` picks the area to show; null opens the
   * project's last area. `tab` opens that editor tab in Settings.
   */
  const openProject = (projectKey: string, area: ProjectArea | null, tab: string | null) => {
    if (area !== null) requestArea(projectKey, area);
    setPendingProjectKey(projectKey);
    setPendingProjectTab(tab);
    setPendingServerId(null);
    setActiveTabWithSection("projects");
  };

  /** Open a project on its last area, or on Settings at `tab` when given. */
  const navigateToProject = (projectKey: string, tab?: string) => {
    openProject(projectKey, tab ? "settings" : null, tab ?? null);
  };

  /** Open a project on `area`, at an editor `tab` for Settings. */
  const openProjectArea = (projectKey: string, area: ProjectArea, tab?: ProjectEditorTab) => {
    openProject(projectKey, area, tab ?? null);
  };

  // A session's Task panel asks for its task. Runs after every render, because
  // `openProjectArea` is a new function each time.
  useEffect(() => onShowTaskRequested(({ project }) => openProjectArea(project, "tasks")));

  /** Open a project on its Servers area, with one dev server shown. */
  const openProjectServer = (projectKey: string, serverId: string) => {
    openProject(projectKey, "servers", null);
    setPendingServerId(serverId);
  };

  /**
   * From All sessions or All pull requests to the scope's project list: the
   * Workspace front page (its Settings), or a group's Projects. The group
   * filter stays. The project page mounts on its list: no project is
   * reopened.
   */
  const leaveAllSessions = () => {
    projectsPageKeyRef.current = null;
    setActiveTab("projects");
  };

  /**
   * A project picked in the tree. In a Sessions area the next project opens
   * on Sessions too. From a Pull Requests area or All pull requests it opens
   * on Pull Requests, and from a Git area on Git.
   */
  const openProjectFromTree = (projectKey: string) => {
    const area: ProjectArea | null = sessionsAreaShown
      ? "sessions"
      : pullsAreaShown || allPullsShown
        ? "pulls"
        : gitAreaShown
          ? "git"
          : null;
    openProject(projectKey, area, null);
  };

  /** Settings of the All sessions and All pull requests views: the group's settings page, or the front page. */
  const openScopeSettings = () => {
    if (activeGroupFilter !== null && activeGroupFilter !== UNGROUPED_SCOPE) navigateToGroup(activeGroupFilter);
    else leaveAllSessions();
  };

  const navigateToTemplate = (templateName: string) => {
    setPendingTemplate(templateName);
    setActiveTabWithSection("templates");
  };

  const navigateToSkill = (skillName: string) => {
    setPendingSkill(skillName);
    setActiveTabWithSection("skills");
  };

  const navigateToCreateWithTemplate = (templateName: string) => {
    setPendingCreateWithTemplate(templateName);
    setActiveTabWithSection("projects");
  };

  const navigateToMcpServer = (serverName: string) => {
    setPendingMcpServer(serverName);
    setActiveTabWithSection("mcp");
  };

  const navigateToIntegration = (id: string) => {
    setTasksProject(null);
    setPendingIntegration(id);
    setActiveTabWithSection("integrations");
  };

  /** From a project's Tasks area to Linear's API keys, with a way back. */
  const manageLinearKeys = (projectKey: string) => {
    navigateToIntegration(LINEAR_ID);
    setTasksProject(projectKey);
  };

  /** Null opens the grid of integrations. */
  const navigateToDiscoverIntegration = (id: string | null) => {
    setPendingDiscoverIntegration(id);
    setActiveTabWithSection("discover-integrations");
  };

  const navigateToGroup = (groupName: string) => {
    setPendingGroup(groupName);
    setActiveTabWithSection("project-groups");
  };

  const navigateToCommand = (commandId: string) => {
    setPendingCommand(commandId);
    setActiveTabWithSection("commands");
  };

  const navigateToRule = (ruleId: string) => {
    setPendingRule(ruleId);
    setActiveTabWithSection("rules");
  };

  const navigateToSettings = (page: string) => {
    setPendingSettingsPage(page);
    setActiveTab("settings");
  };

  // Screens deep in the tree, such as New session, open a Settings page by event.
  useOpenSettingsPageEvents(navigateToSettings);

  const navigateToSkillStore = (skillId: string) => {
    setPendingSkillStoreId(skillId);
    const bareName = skillId.includes("/") ? skillId.split("/").pop()! : skillId;
    setPendingSkillStoreQuery(bareName);
    setPendingSkillStoreResult(null);
    setActiveTabWithSection("skill-store");
  };

  const navigateToSkillStoreWithResult = (result: { id: string; name: string; source: string; installs: number }) => {
    setPendingSkillStoreResult(result);
    setPendingSkillStoreId(null);
    setPendingSkillStoreQuery(null);
    setActiveTabWithSection("skill-store");
  };

  const navigateToDiscoverMcp = (slug: string) => {
    setPendingMcpSlug(slug);
    setPendingMcpQuery(slug);
    setActiveTabWithSection("discover-mcp");
  };

  const navigateToDiscoverTemplates = (templateName: string) => {
    setPendingDiscoverTemplate(templateName);
    setActiveTabWithSection("discover-templates");
  };

  // ── Tab click + double-click refresh ─────────────────────────────────────
  const REFRESHABLE_TABS: Record<string, () => void> = {
    "projects": () => setProjectsResetKey((k) => k + 1),
    "skill-store": () => setSkillStoreResetKey((k) => k + 1),
    "discover-templates": () => setDiscoverTemplatesResetKey((k) => k + 1),
    "discover-integrations": () => setDiscoverIntegrationsResetKey((k) => k + 1),
    "discover-mcp": () => setDiscoverMcpResetKey((k) => k + 1),
  };

  const handleTabClick = (id: string) => {
    if (activeTab === id && REFRESHABLE_TABS[id]) {
      REFRESHABLE_TABS[id]!();
    }
    reopenProjectOnEntry(id);
    setActiveTab(id);
    trackNavigation(id);
  };

  const handleSectionClick = (section: Section) => {
    const tab = DEFAULT_TAB[section];
    // If we're already on the destination tab, reset its internal state so
    // e.g. clicking "Projects" while inside a project returns to the project
    // list rather than no-opping.
    if (section === activeSection && activeTab === tab) {
      REFRESHABLE_TABS[tab]?.();
      return;
    }
    reopenProjectOnEntry(tab);
    setActiveSection(section);
    setActiveTab(tab);
    trackNavigation(tab);
  };

  // ── Sidebar NavItem ──────────────────────────────────────────────────────
  const NavItem = ({ id, icon: Icon, label, count }: { id: string; icon: React.ComponentType<{ size?: number; className?: string }>; label: string; count?: number }) => {
    const isActive = activeTab === id;
    return (
      <button
        onClick={() => handleTabClick(id)}
        className={`w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium transition-colors ${
          isActive
            ? "bg-bg-sidebar text-text-base ui2:bg-selected"
            : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:font-normal ui2:hover:bg-hovered"
        }`}
      >
        <Icon size={14} className={`shrink-0 ${isActive ? "text-text-base" : "text-text-muted"}`} />
        <span className="flex-1 text-left">{label}</span>
        {count != null && (
          <span className="text-[11px] bg-bg-sidebar text-text-muted px-1.5 rounded-sm">
            {count}
          </span>
        )}
      </button>
    );
  };

  // The Workspace project tree. In a Sessions area it is the first of two sidebar columns.
  const projectTree = (
    <WorkspaceSidebar
      activeTab={activeTab}
      onTabClick={handleTabClick}
      onNavigateToProject={openProjectFromTree}
      activeGroupFilter={activeGroupFilter}
      onFilterByGroup={setActiveGroupFilter}
      activeProjectKey={activeProjectKey}
      sessions={agentSessionsEnabled === true ? sessionList : null}
      projectSessionsShown={sessionsAreaShown}
      projectPullsShown={pullsAreaShown}
    />
  );

  // Theme switcher and app version, at the foot of the sidebar.
  const sidebarFooter = ui2 ? (
    // The theme list opens over this row, so the row is its positioning box.
    <div className="relative flex items-center gap-2 px-4 pt-2 pb-3 text-[13px] font-semibold text-text-base">
      {/* The logo file is white. Used as a mask, it takes the text colour and shows on light themes too. */}
      <span aria-hidden="true" className="h-4 w-4 shrink-0 bg-text-base" style={{ mask: `url("${graphLogo}") center / contain no-repeat` }} />
      <span className="min-w-0 truncate">Automatic</span>
      {appVersion && <span className="shrink-0 text-[11px] font-normal text-text-subtle">v{appVersion}</span>}
      <SidebarThemeSwitcher />
    </div>
  ) : (
    <>
      <SidebarThemeSwitcher />
      <div className="px-3 py-3 border-t border-border-strong/60">
        <div className="flex items-center gap-2 px-3 py-1.5 text-[14px] font-semibold text-text-base">
          <img src={graphLogo} width="16" height="16" alt="Automatic" className="shrink-0" />
          <span className="min-w-0 truncate">Automatic</span>
          {appVersion && <span className="ml-auto shrink-0 text-[11px] font-normal text-text-muted">v{appVersion}</span>}
        </div>
      </div>
    </>
  );

  // ── Render ───────────────────────────────────────────────────────────────
  return (
    <UpdateProvider>
    <TaskLogProvider>
    <ProfileProvider>
    <TerminalProvider defaultFolder={terminalFolder}>
    <AgentCommandsProvider>
    <TerminalDockProvider>
    <TerminalShortcut />
    <AgentSessionsProvider
      active={sessionsColumnShown || allMapShown || allQueuesShown}
      project={allSessionsShown || allMapShown || allQueuesShown ? null : activeProjectKey}
      scope={sessionScopeKeys}
    >
    <RightPanelProvider>
    <RightPanelShortcut />
    <AnalyticsBootstrap />
    <Snowfall />
    {tasksEnabled && <TaskLinkToast />}
    {githubPrsEnabled && <InboxPoller />}
    {githubPrsEnabled && <InboxTaskLog />}
    <NewSessionShortcut enabled={sessionsColumnShown} />
    <TerminalSessionFolder folderRef={sessionFolderRef} />
    {showWizard === true && (
      <FirstRunWizard
        onComplete={handleWizardComplete}
        onCancel={wizardIsReopen ? () => { setShowWizard(false); setWizardIsReopen(false); } : undefined}
      />
    )}
    <WhatsNewModal ready={showWizard !== null} hidden={showWizard === true} />
    <RemoteInstallDialog
      isOpen={deepLinkInstall !== null}
      repo={deepLinkInstall?.repo ?? ""}
      gitRef={deepLinkInstall?.git_ref}
      directory={deepLinkInstall?.directory}
      onClose={() => setDeepLinkInstall(null)}
      onInstalled={() => setDeepLinkInstall(null)}
    />
    <div
      className="relative flex flex-col h-screen w-screen overflow-hidden bg-bg-base text-[#fafafa] selection:bg-brand/30 ui2:bg-bg-sidebar"
      aria-hidden={showWizard === true}
    >
      {/* ── Top bar — drag region with section toggle and actions ───── */}
      <div
        data-tauri-drag-region
        className="h-11 flex-shrink-0 flex items-center border-b border-border-strong/40 bg-bg-base select-none relative ui2:border-b-0 ui2:bg-transparent"
      >
        {/* Left: sidebar toggle (after traffic-light clearance) */}
        <div className="pl-24 relative z-10">
          {activeTab !== "settings" && activeTab !== "sync" && (
            <button
              onClick={() => setSidebarCollapsed((c) => !c)}
              className="flex items-center justify-center w-[26px] h-[26px] rounded-md transition-colors text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
              aria-label={sidebarCollapsed ? "Show sidebar" : "Hide sidebar"}
              title={sidebarCollapsed ? "Show sidebar" : "Hide sidebar"}
            >
              <PanelLeft size={14} />
            </button>
          )}
        </div>

        {/* Center: section toggle pill */}
        <div className="absolute left-0 right-0 flex items-center justify-center pointer-events-none z-0">
          <div className="flex items-center bg-bg-input border border-border-strong/40 rounded-lg p-0.5 pointer-events-auto ui2:gap-0.5 ui2:border-transparent ui2:bg-transparent">
            {SECTIONS.map((section) => {
              const isActive = activeSection === section && activeTab !== "settings" && activeTab !== "sync";
              return (
                <button
                  key={section}
                  onClick={() => handleSectionClick(section)}
                  className={`px-3 py-1 rounded-md text-[12px] font-medium transition-all ${
                    isActive
                      ? "text-text-base bg-bg-sidebar shadow-sm ui2:bg-selected ui2:shadow-none"
                      : "text-text-muted hover:text-text-base ui2:text-text-subtle ui2:hover:text-text-base"
                  }`}
                >
                  {SECTION_LABELS[section]}
                </button>
              );
            })}
          </div>
        </div>

        {/* Right: contextual actions + task log toggle + settings cog */}
        <div className="ml-auto pr-4 flex items-center gap-2 relative z-10">
          {activeTab === "skills" && (
            <button
              onClick={() => setActiveTabWithSection("skill-store")}
              className={discoverButtonClass(ui2)}
            >
              <Store size={13} />
              Skill Store
            </button>
          )}
          {activeTab === "templates" && (
            <button
              onClick={() => setActiveTabWithSection("discover-templates")}
              className={discoverButtonClass(ui2)}
            >
              <Store size={13} />
              Discover Templates
            </button>
          )}
          {activeTab === "integrations" && (
            <button onClick={() => navigateToDiscoverIntegration(null)} className={discoverButtonClass(ui2)}>
              <Store size={13} />
              Discover Integrations
            </button>
          )}
          {activeTab === "mcp" && (
            <button
              onClick={() => setActiveTabWithSection("discover-mcp")}
              className={discoverButtonClass(ui2)}
            >
              <Store size={13} />
              Discover MCP Servers
            </button>
          )}
          <SnowButton />
          <TerminalToggleButton />
          <RightPanelToggleButton />
          <TaskLogToggleButton />
          {flag("cloud_sync") && (
            <button
              onClick={() => setActiveTab("sync")}
              className={`flex items-center justify-center w-[26px] h-[26px] rounded-md transition-colors ${
                activeTab === "sync"
                  ? "bg-bg-sidebar text-text-base ui2:bg-selected"
                  : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
              }`}
              aria-label="Cloud Sync"
              title="Cloud Sync"
            >
              <RefreshCw size={14} />
            </button>
          )}
          <button
            onClick={() => setActiveTab("settings")}
            className={`flex items-center justify-center w-[26px] h-[26px] rounded-md transition-colors ${
              activeTab === "settings"
                ? "bg-bg-sidebar text-text-base ui2:bg-selected"
                : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
            }`}
            aria-label="Settings"
            title="Settings"
          >
            <SettingsIcon size={14} />
          </button>
        </div>
      </div>

      {/* ── Sidebar + Main content ────────────────────────────────────── */}
      <div className="flex flex-1 min-h-0 overflow-hidden">
      {/* ── Sidebar ─────────────────────────────────────────────────────── */}
      <aside
        className={`flex-shrink-0 bg-bg-input border-r border-border-strong/40 flex flex-col overflow-hidden ui2:border-r-0 ui2:bg-transparent ${columnDragging ? "" : "transition-all duration-200"} ${sidebarHidden ? "w-0 border-r-0" : treeSidebarShown ? "" : "w-[270px]"}`}
        style={treeSidebarShown ? { width: columnWidths.projects } : undefined}
      >

        {/* Section-specific navigation */}
        <nav className={`flex-1 min-h-0 flex flex-col ${activeSection === "projects" ? "" : "overflow-y-auto py-3 px-3 custom-scrollbar ui2:px-2 ui2:pt-1"}`}>

          {/* ── Workspace sidebar: the project tree. It keeps one place in
                the tree of elements, so switching areas does not remount it. ── */}
          {activeSection === "projects" && (
            <div className="flex-1 min-h-0 overflow-y-auto custom-scrollbar py-3 px-3 ui2:px-2 ui2:pt-1">
              {projectTree}
            </div>
          )}

          {/* ── Library sidebar ─────────────────────────────────────────── */}
          {activeSection === "library" && ui2 && (
            <div className="space-y-3">
              <ul>
                <NavItem id="library-home" icon={LibraryIcon} label="Overview" />
              </ul>
              {LIBRARY_GROUPS.map((group) => (
                <div key={group.title}>
                  <p className="px-3 mb-1 text-[11px] font-medium text-text-subtle">{group.title}</p>
                  <ul className="space-y-0.5">
                    {group.sections.map((section) => (
                      <NavItem key={section.tab} id={section.tab} icon={section.icon} label={section.title} />
                    ))}
                  </ul>
                </div>
              ))}
            </div>
          )}
          {activeSection === "library" && !ui2 && (
            <div className="space-y-3">
              <div>
                <ul className="space-y-0.5 mb-2">
                  <NavItem id="library-home" icon={LibraryIcon} label="Overview" />
                </ul>
                <p className="px-3 mb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted">My Library</p>
                <ul className="space-y-0.5">
                  <NavItem id="templates" icon={LayoutTemplate} label="Templates" />
                  <NavItem id="profiles" icon={Layers} label="Profiles" />
                  <NavItem id="contexts" icon={BookMarked} label="Contexts" />
                  <NavItem id="instructions" icon={ClipboardList} label="Instructions" />
                  <NavItem id="rules" icon={ScrollText} label="Rules" />
                  <NavItem id="subagents" icon={MessagesSquare} label="Sub-Agents" />
                  <NavItem id="commands" icon={Terminal} label="Commands" />
                  <NavItem id="hooks" icon={Webhook} label="Hooks" />
                  <NavItem id="skills" icon={Code} label="Skills" />
                  <NavItem id="integrations" icon={Plug} label="Integrations" />
                  <NavItem id="mcp" icon={Server} label="MCP Servers" />
                  <NavItem id="providers" icon={Bot} label="Providers" />
                  <NavItem id="tools" icon={Wrench} label="Tools" />
                </ul>
              </div>
            </div>
          )}

          {/* ── Discover sidebar ────────────────────────────────────────── */}
          {activeSection === "discover" && (
            <ul className="space-y-0.5">
              <NavItem id="discover-home" icon={Sparkles} label="Overview" />
              <NavItem id="community-featured" icon={Star} label="Featured" />
              <NavItem id="discover-integrations" icon={Plug} label="Integrations" />
              <NavItem id="discover-templates" icon={Layers} label="Templates" />
              <NavItem id="skill-store" icon={Puzzle} label="Skills" />
              <NavItem id="discover-mcp" icon={Server} label="MCP Servers" />
            </ul>
          )}

          {/* ── Tools sidebar ───────────────────────────────────────────── */}
          {activeSection === "tools" && (
            <ul className="space-y-0.5">
              <NavItem id="tools-home" icon={Wrench} label="Overview" />
              <NavItem id="usage" icon={Gauge} label="Usage" />
              <NavItem id="library-generator" icon={Sparkles} label="Library Generator" />
              <NavItem id="token-estimator" icon={Hash} label="Token Estimator" />
              {flag("ai_playground") && (
                <NavItem id="ai-playground" icon={FlaskConical} label="AI Playground" />
              )}
              <NavItem id="recommendations" icon={Lightbulb} label="Insights" />
              <NavItem id="mcp-setup" icon={Puzzle} label="MCP Setup" />
              {devServersEnabled && (
                <NavItem id="dev-servers" icon={ServerCog} label="Servers" />
              )}
              {maildevEnabled && (
                <NavItem id="maildev" icon={Mail} label="Maildev" />
              )}
              {githubPrsEnabled && (
                <NavItem id="github-prs" icon={GitPullRequest} label="Pull Requests" />
              )}
            </ul>
          )}

        </nav>

        {sidebarFooter}
      </aside>

      {treeSidebarShown && (
        <ColumnResizeHandle
          label="Resize the project tree"
          width={columnWidths.projects}
          clamp={clampProjectWidth}
          onChange={(projects) => setColumnWidths((prev) => ({ ...prev, projects }))}
          onDragChange={setColumnDragging}
        />
      )}

      {/* ── Main Content ────────────────────────────────────────────────── */}
      <main
        ref={mainRef}
        className={`flex-1 flex flex-col min-w-0 ui2:mr-2 ui2:mb-2 ui2:overflow-hidden ui2:rounded-xl ui2:border ui2:border-line ui2:bg-bg-base ${sidebarHidden ? "ui2:ml-2" : ""}`}
      >

        <SettingsFileBanner onReset={checkWizard} />

        {/* Update toast */}
        <UpdateToast />

        {/* Content Area */}
        <div className="flex-1 overflow-hidden flex flex-col">
          {activeTab === "projects" && (
            <div className="flex-1 h-full">
              <Projects
                resetKey={projectsResetKey}
                initialProject={pendingProjectKey}
                onInitialProjectConsumed={() => setPendingProjectKey(null)}
                initialProjectTab={pendingProjectTab}
                onInitialProjectTabConsumed={() => setPendingProjectTab(null)}
                initialServerId={pendingServerId}
                onInitialServerConsumed={() => setPendingServerId(null)}
                onNavigateToSkill={navigateToSkill}
                onNavigateToMcpServer={navigateToMcpServer}
                onNavigateToSkillStore={navigateToSkillStore}
                onNavigateToSkillStoreWithResult={navigateToSkillStoreWithResult}
                onNavigateToDiscoverMcp={navigateToDiscoverMcp}
                onNavigateToIntegration={navigateToIntegration}
                onManageLinearKeys={manageLinearKeys}
                onNavigateToDiscoverIntegration={navigateToDiscoverIntegration}
                onNavigateToGroup={navigateToGroup}
                onNavigateToCommand={navigateToCommand}
                onNavigateToRule={navigateToRule}
                onNavigateToContexts={() => setActiveTabWithSection("contexts")}
                projectArea={projectArea}
                onOpenProjectArea={openProjectArea}
                onOpenProjectServer={openProjectServer}
                onShowScopeSessions={() => setActiveTabWithSection(ALL_SESSIONS_TAB)}
                onShowScopeMap={showScopeMap}
                onShowScopeQueues={showScopeQueues}
                onShowScopePulls={githubPrsEnabled ? () => setActiveTabWithSection(ALL_PULLS_TAB) : undefined}
                sessions={agentSessionsEnabled === true ? sessionList : null}
                initialCreateWithTemplate={pendingCreateWithTemplate}
                onInitialCreateWithTemplateConsumed={() => setPendingCreateWithTemplate(null)}
                filterGroup={activeGroupFilter}
                onActiveProjectChange={handleProjectsPageProject}
              />
            </div>
          )}
          {activeTab === "project-groups" && (
            <div className="flex-1 h-full">
              <ProjectGroups
                onNavigateToProject={navigateToProject}
                initialGroup={pendingGroup}
                onInitialGroupConsumed={() => setPendingGroup(null)}
              />
            </div>
          )}
          {activeTab === "library-home" && (
            <div className="flex-1 h-full">
              <Library onNavigate={setActiveTabWithSection} />
            </div>
          )}
          {activeTab === "templates" && (
            <div className="flex-1 h-full">
              <Templates
                initialTemplate={pendingTemplate}
                onCreateProjectFromTemplate={navigateToCreateWithTemplate}
                onNavigateToProject={navigateToProject}
                onBrowseDiscover={() => setActiveTabWithSection("discover-templates")}
              />
            </div>
          )}
          {activeTab === "profiles" && (
            <div className="flex-1 h-full">
              <Profiles onNavigateToProject={navigateToProject} onNavigateToGroup={navigateToGroup} />
            </div>
          )}
          {activeTab === "contexts" && (
            <div className="flex-1 h-full">
              <Contexts onNavigateToProject={navigateToProject} onNavigateToGroup={navigateToGroup} />
            </div>
          )}
          {activeTab === "recommendations" && (
            <div className="flex-1 h-full">
              <Recommendations
                onNavigateToProject={navigateToProject}
                onNavigateToSkillStoreWithResult={navigateToSkillStoreWithResult}
                onNavigateToDiscoverMcp={navigateToDiscoverMcp}
                onNavigateToDiscoverTemplates={navigateToDiscoverTemplates}
              />
            </div>
          )}
          {activeTab === "providers" && (
            <div className="flex-1 h-full">
              <Providers onNavigateToProject={navigateToProject} />
            </div>
          )}
          {activeTab === "tools" && (
            <div className="flex-1 h-full">
              <LibraryTools />
            </div>
          )}
          {activeTab === "tools-home" && (
            <div className="flex-1 h-full">
              <ToolsHome onNavigate={setActiveTabWithSection} />
            </div>
          )}
          {activeTab === "usage" && (
            <div className="flex-1 h-full">
              <Usage onOpenAgentSettings={agentSessionsEnabled === true ? () => navigateToSettings("coding-agents") : undefined} />
            </div>
          )}
          {activeTab === "library-generator" && (
            <div className="flex-1 h-full">
              <LibraryGenerator />
            </div>
          )}
          {activeTab === "token-estimator" && (
            <div className="flex-1 h-full">
              <TokenEstimator />
            </div>
          )}
          {activeTab === "mcp-setup" && (
            <div className="flex-1 h-full">
              <McpSetup />
            </div>
          )}
          {flag("ai_playground") && activeTab === "ai-playground" && (
            <div className="flex-1 h-full">
              <AiPlayground />
            </div>
          )}
          {activeTab === ALL_SESSIONS_TAB && agentSessionsEnabled === null && (
            <div className="flex-1 h-full flex items-center justify-center text-[13px] text-text-muted">Loading sessions…</div>
          )}
          {allSessionsShown && (
            <div className="flex-1 h-full">
              <AllSessions
                scope={activeGroupFilter}
                onOpenScopeSettings={openScopeSettings}
                onShowScopeProjects={leaveAllSessions}
                onShowScopeMap={showScopeMap}
                onShowScopeQueues={showScopeQueues}
                onShowScopePulls={githubPrsEnabled ? () => setActiveTabWithSection(ALL_PULLS_TAB) : undefined}
                onOpenSettings={(projectKey, tab) => openProjectArea(projectKey, "settings", tab)}
                onShowInProject={(projectKey) => openProjectArea(projectKey, "sessions")}
                onOpenGit={gitAreaEnabled ? (projectKey) => openProjectArea(projectKey, "git") : undefined}
                onOpenServer={devServersEnabled ? openProjectServer : undefined}
              />
            </div>
          )}
          {activeTab === ALL_MAP_TAB && agentMapEnabled === null && (
            <div className="flex-1 h-full flex items-center justify-center text-[13px] text-text-muted">Loading the map…</div>
          )}
          {allMapShown && (
            <div className="flex-1 h-full">
              <AllAgentMap
                scope={activeGroupFilter}
                onShowScopeSessions={() => setActiveTabWithSection(ALL_SESSIONS_TAB)}
                onOpenScopeSettings={openScopeSettings}
                onShowScopeProjects={leaveAllSessions}
                onShowScopeQueues={showScopeQueues}
                onShowScopePulls={githubPrsEnabled ? () => setActiveTabWithSection(ALL_PULLS_TAB) : undefined}
              />
            </div>
          )}
          {activeTab === ALL_QUEUES_TAB && agentSessionsEnabled === null && (
            <div className="flex-1 h-full flex items-center justify-center text-[13px] text-text-muted">Loading the queues…</div>
          )}
          {allQueuesShown && (
            <div className="flex-1 h-full min-w-0">
              <AllQueues
                onShowScopeSessions={() => setActiveTabWithSection(ALL_SESSIONS_TAB)}
                onShowScopeProjects={leaveAllSessions}
                onShowScopeMap={showScopeMap}
                onShowScopePulls={githubPrsEnabled ? () => setActiveTabWithSection(ALL_PULLS_TAB) : undefined}
              />
            </div>
          )}
          {activeTab === ALL_PULLS_TAB && githubPrsState === null && (
            <div className="flex-1 h-full flex items-center justify-center text-[13px] text-text-muted">Loading pull requests…</div>
          )}
          {allPullsShown && (
            <div className="flex-1 h-full">
              <AllPullRequests
                scope={activeGroupFilter}
                scopeKeys={pullScopeKeys}
                sessions={agentSessionsEnabled === true ? sessionList : null}
                onShowScopeSessions={agentSessionsEnabled === true ? () => setActiveTabWithSection(ALL_SESSIONS_TAB) : undefined}
                onShowScopeMap={showScopeMap}
                onShowScopeQueues={showScopeQueues}
                onOpenScopeSettings={openScopeSettings}
                onShowScopeProjects={leaveAllSessions}
                onOpenSession={(projectKey) => openProjectArea(projectKey, "sessions")}
              />
            </div>
          )}
          {devServersEnabled && activeTab === "dev-servers" && (
            <div className="flex-1 h-full">
              <DevServersOverview onNavigateToProject={(projectKey) => openProjectArea(projectKey, "servers")} />
            </div>
          )}
          {maildevEnabled && activeTab === "maildev" && (
            <div className="flex-1 h-full">
              <MaildevOverview />
            </div>
          )}
          {githubPrsEnabled && activeTab === "github-prs" && (
            <div className="flex-1 h-full flex">
              <PullRequests onOpenSession={(projectKey) => openProjectArea(projectKey, "sessions")} />
            </div>
          )}
          {activeTab === "skills" && (
            <div className="flex-1 h-full">
              <Skills
                initialSkill={pendingSkill}
                onInitialSkillConsumed={() => setPendingSkill(null)}
                onNavigateToProject={navigateToProject}
                onNavigateToTemplate={navigateToTemplate}
                onBrowseDiscover={() => setActiveTabWithSection("skill-store")}
              />
            </div>
          )}
          {activeTab === "skill-store" && (
            <div className="flex-1 h-full">
              <SkillStore
                resetKey={skillStoreResetKey}
                initialSkillId={pendingSkillStoreId}
                onInitialSkillIdConsumed={() => setPendingSkillStoreId(null)}
                initialQuery={pendingSkillStoreQuery}
                onInitialQueryConsumed={() => setPendingSkillStoreQuery(null)}
                initialSkillResult={pendingSkillStoreResult}
                onInitialSkillResultConsumed={() => setPendingSkillStoreResult(null)}
              />
            </div>
          )}
          {activeTab === "discover-home" && (
            <div className="flex-1 h-full">
              <Discover onNavigate={setActiveTabWithSection} />
            </div>
          )}
          {activeTab === "discover-templates" && (
            <div className="flex-1 h-full">
              <DiscoverTemplates
                resetKey={discoverTemplatesResetKey}
                onNavigateToTemplate={navigateToTemplate}
                initialTemplateName={pendingDiscoverTemplate}
                onInitialTemplateConsumed={() => setPendingDiscoverTemplate(null)}
              />
            </div>
          )}
          {activeTab === "discover-integrations" && (
            <div className="flex-1 h-full">
              <DiscoverIntegrations
                key={discoverIntegrationsResetKey}
                initialIntegration={pendingDiscoverIntegration}
                onInitialIntegrationConsumed={() => setPendingDiscoverIntegration(null)}
                onOpenInLibrary={navigateToIntegration}
              />
            </div>
          )}
          {activeTab === "discover-mcp" && (
            <div className="flex-1 h-full">
              <DiscoverMcp
                resetKey={discoverMcpResetKey}
                initialSlug={pendingMcpSlug}
                onInitialSlugConsumed={() => setPendingMcpSlug(null)}
                initialQuery={pendingMcpQuery}
                onInitialQueryConsumed={() => setPendingMcpQuery(null)}
                onNavigateToMcpServer={navigateToMcpServer}
              />
            </div>
          )}
          {activeTab === "community-featured" && (
            <div className="flex-1 h-full">
              <Featured onNavigateToTab={setActiveTabWithSection} onNavigateToSettings={navigateToSettings} />
            </div>
          )}
          {activeTab === "instructions" && (
            <div className="flex-1 h-full">
              <Instructions />
            </div>
          )}
          {activeTab === "rules" && (
            <div className="flex-1 h-full">
              <Rules
                initialRule={pendingRule}
                onInitialRuleConsumed={() => setPendingRule(null)}
              />
            </div>
          )}
          {activeTab === "subagents" && (
            <div className="flex-1 h-full">
              <Subagents />
            </div>
          )}
          {activeTab === "commands" && (
            <div className="flex-1 h-full">
              <Commands
                initialCommand={pendingCommand}
                onInitialCommandConsumed={() => setPendingCommand(null)}
              />
            </div>
          )}
          {activeTab === "hooks" && (
            <div className="flex-1 h-full">
              <Hooks />
            </div>
          )}
          {activeTab === "integrations" && (
            <div className="flex-1 h-full">
              <Integrations
                initialIntegration={pendingIntegration}
                onInitialIntegrationConsumed={() => setPendingIntegration(null)}
                onBrowseDiscover={() => navigateToDiscoverIntegration(null)}
                tasksProject={tasksEnabled ? tasksProject : null}
                onBackToTasks={() => tasksProject !== null && openProjectArea(tasksProject, "tasks")}
                onForgetTasksProject={() => setTasksProject(null)}
              />
            </div>
          )}
          {activeTab === "mcp" && (
            <div className="flex-1 h-full">
              <McpServers
                initialServer={pendingMcpServer}
                onInitialServerConsumed={() => setPendingMcpServer(null)}
                onBrowseDiscover={() => setActiveTabWithSection("discover-mcp")}
                onNavigateToDiscoverMcp={navigateToDiscoverMcp}
              />
            </div>
          )}
          {activeTab === "settings" && (
            <div className="flex-1 h-full">
              <Settings
                onOpenWizard={() => { setWizardIsReopen(true); setShowWizard(true); }}
                initialPage={pendingSettingsPage}
                onInitialPageConsumed={() => setPendingSettingsPage(null)}
              />
            </div>
          )}
          {activeTab === "sync" && (
            <div className="flex-1 h-full">
              <CloudSync />
            </div>
          )}
        </div>
        <TerminalDock kind="main" />
      </main>
      <RightPanel besideRef={mainRef} />
      <TaskLog />
    </div>{/* end sidebar+main flex wrapper */}
    </div>
    </RightPanelProvider>
    </AgentSessionsProvider>
    </TerminalDockProvider>
    </AgentCommandsProvider>
    </TerminalProvider>
    </ProfileProvider>
    </TaskLogProvider>
    </UpdateProvider>
  );
}

export default App;
