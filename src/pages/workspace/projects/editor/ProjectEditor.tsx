import {
  projectSaveKey, savesWaiting, saveProject, saveProjectInTurn, skillRemovalMark, takeSaveTurn, withoutSkillsRemovedSince,
} from "../../../../lib/projectSaves";
import { useState, useEffect, useLayoutEffect, useRef, useMemo, type ReactNode } from "react";
import { DropdownMenu } from "../../../../components/DropdownMenu";
import type { AgentOptions } from "../../../../components/AgentSelector";
import { useProjectMemories } from "./useProjectMemories";
import { AgentIcon } from "../../../../components/AgentIcon";
import { useCurrentUser } from "../../../../contexts/ProfileContext";
import { useTaskLog } from "../../../../contexts/TaskLogContext";
import Features from "../../../../plugins/build/Features";
import ServersPanel from "../../../../plugins/dev-servers/ServersPanel";
import { invoke } from "@tauri-apps/api/core";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { dialogName } from "../../../../lib/dialogName";
import { handleExternalLinkClick } from "../../../../lib/externalLinks";
import { useProjectNavLayout } from "../../../../lib/projectNavLayout";
import { useProjectSweepFinished } from "../../../../lib/projectSweeps";
import {
  integrationRead,
  integrationsChanging,
  isLocked,
  useIntegrationChange,
  useReportUnsaved,
} from "../../../../lib/projectIntegrationChanges";
import { accountServerTitles } from "../../../../lib/integrations";
import { useIntegrations } from "../../../../lib/useIntegrations";
import {
  loadProjectSummaries,
  projectLabelFor,
  projectLabels,
  membersWithoutProject,
  projectsNamed,
  sharedNameNote,
  withCheckoutDecisions,
  projectNameForKey,
} from "../../../../lib/projectIdentity";
import type { ArchiveChange, ProjectSummary } from "../types";
import { SELECTED_PROJECT_STORAGE_KEY } from "../../../../lib/projectStorageMigration";
import {
  trackProjectCreated,
  trackProjectUpdated,
  trackProjectDeleted,
  trackProjectSynced,
  trackProjectAgentAdded,
  trackProjectAgentRemoved,
  trackProjectSkillAdded,
  trackProjectSkillRemoved,
  trackProjectMcpServerAdded,
  trackProjectMcpServerRemoved,
} from "../../../../lib/analytics";
import type {
  CustomSkill,
  CustomAssetConflict,
  SubagentEntry,
  UserCommandEntry,
  Project,
  AgentInfo,
  HookEntry,
  DriftedFile,
  InstructionFileConflict,
  UnifiedCandidate,
  RebuildPreview,
  DriftReport,
  ProjectDriftState,
  ProjectProblemsReport,
  SkillRepair,
  ValuesRemoval,
  ProjectFileInfo,
  ProjectTemplate,
  ProjectProfile,
  ActivityEntry,
  ProjectRecommendation,
  ProjectToolEntry,
} from "../types";
import {
  parseInvokeResult,
  agentIdToLabel,
  checkErrorText,
  driftChecked,
  emptyProject,
  isHttpDocPath,
  isManagedDocNotePath,
  normaliseProfile,
  profileLockMap,
} from "../helpers";
import { EditorIcon } from "../EditorIcon";
import { useInstalledEditors } from "../../../../lib/useInstalledEditors";
import { DriftDiffModal } from "../modals/DriftDiffModal";
import { InstructionConflictModal } from "../modals/InstructionConflictModal";
import { CustomAssetConflictModal } from "../modals/CustomAssetConflictModal";
import { RemoveAgentModal } from "../modals/RemoveAgentModal";
import {
  parseAgentRemovalEntries,
  type AgentRemovalEntry,
  type AgentRemovalMode,
} from "../../../../lib/agentRemoval";
import { SwitchToUnifiedModal } from "./SwitchToUnifiedModal";
import { RebuildConfirmationModal } from "./RebuildConfirmationModal";
import { OrphanConfigDialog } from "./OrphanConfigDialog";
import { importExistingProject, type ProjectLibraryUse } from "../../../../lib/libraryUse";
import { ApplyProjectTemplateModal } from "./ApplyProjectTemplateModal";
import { AttachProfileModal } from "./AttachProfileModal";
import { SettingsPanel } from "./panels/SettingsPanel";
import { MemoryPanel } from "./panels/MemoryPanel";
import { GroupsPanel } from "./panels/GroupsPanel";
import { ProfilesPanel } from "./panels/ProfilesPanel";
import { ProjectNoticeList } from "./panels/ProjectNoticeList";
import { ProjectNoticeView } from "./panels/ProjectNoticeView";
import { collectProjectNotices, mergeValuesRemoval } from "../notices";
import {
  ContextsPanel,
  forgetAttaches,
  useForgetAttachesOnUnmount,
  type UnsavedAttaches,
} from "./panels/ContextsPanel";
import { ActivityPanel } from "./panels/ActivityPanel";
import { RecommendationsPanel } from "./panels/RecommendationsPanel";
import { DocsArea } from "./panels/DocsArea";
import { DocsFilesPanel } from "./panels/DocsFilesPanel";
import { DocsLinksPanel } from "./panels/DocsLinksPanel";
import { DocsNotesPanel } from "./panels/DocsNotesPanel";
import { SummaryPanel } from "./panels/SummaryPanel";
import { useAgentSessionsEnabled } from "../../../../lib/agentSessionsSetting";
import { useAgentSessions } from "../../../utilities/agent-sessions/AgentSessionsProvider";
import { useProjectActivity } from "./useProjectActivity";
import { useProjectDocs } from "./useProjectDocs";
import { NO_DRAFTS, useDocDrafts } from "./useDocDrafts";
import { AgentsPanel } from "./panels/AgentsPanel";
import { SkillsPanel } from "./panels/SkillsPanel";
import { IntegrationsPanel } from "./panels/IntegrationsPanel";
import { ErrorNote } from "../../../../components/integrations/ErrorNote";
import { ProjectLockNotice, useFocusAfterLock } from "./ProjectLock";
import { ProjectReadFailure } from "./ProjectReadFailure";
import { useHeldProject } from "./useHeldProject";
import { McpServersPanel } from "./panels/McpServersPanel";
import { ToolsPanel } from "./panels/ToolsPanel";
import { RulesPanel } from "./panels/RulesPanel";
import { readRuleContent } from "./panels/ruleContent";
import { CommandsPanel } from "./panels/CommandsPanel";
import { HooksPanel } from "./panels/HooksPanel";
import { CustomAgentsPanel } from "./panels/CustomAgentsPanel";
import { ProjectFilePanel } from "./panels/ProjectFilePanel";
import {
  WizardGroupStep,
  WizardProfileStep,
  WizardToolsStep,
  WizardSettingsStep,
  WizardNav,
  continueLabel,
  WIZARD_STEPS,
  WIZARD_STEP_LABELS,
  profilesProvidedByGroups,
  type WizardStepNumber,
} from "./NewProjectWizardSteps";

import {
  Plus,
  X,
  FolderOpen,
  Check,
  Code,
  Server,
  Trash2,
  Bot,
  RefreshCw,
  LayoutTemplate,
  Layers,
  AlertCircle,
  ArrowRight,
  RotateCcw,
  Copy,
  Lock,
  Archive,
} from "lucide-react";

/** Last path segment of a typed or picked directory. Accepts `/` and `\`
 *  separators and ignores trailing separators. */
function folderBasename(dir: string): string {
  return dir.trim().split(/[\\/]/).filter(Boolean).pop() ?? "";
}

/** Why a candidate project name cannot be used, or null when it is valid.
 *  Mirrors `is_valid_name` in src-tauri/src/core/paths.rs, because the name
 *  becomes the registry file name `<name>.json`. */
function projectNameFormatProblem(name: string): string | null {
  if (name === "") return "Enter a name for this project.";
  if (name.includes("/") || name.includes("\\")) {
    return "A project name cannot contain \"/\" or \"\\\".";
  }
  if (name === "." || name === "..") return "A project name cannot be \".\" or \"..\".";
  return null;
}

/** Remember the open project's local_key. Storage may be unavailable. */
function writeSelectedProject(projectKey: string): void {
  try {
    localStorage.setItem(SELECTED_PROJECT_STORAGE_KEY, projectKey);
  } catch (err: unknown) {
    console.warn("Could not remember the selected project:", err);
  }
}

function clearSelectedProject(): void {
  try {
    localStorage.removeItem(SELECTED_PROJECT_STORAGE_KEY);
  } catch (err: unknown) {
    console.warn("Could not clear the selected project:", err);
  }
}

/** State of the open agent-removal dialog. */
interface AgentRemovalDialog {
  idx: number;
  agentId: string;
  agentLabel: string;
  hasDirectory: boolean;
  /** What Remove would do; null while loading. */
  preview: AgentRemovalEntry[] | null;
  previewError: string | null;
  busy: boolean;
}

interface ProjectEditorProps {
  /** local_key of the open project; null while creating. Names are display-only. */
  selectedKey: string | null;
  setSelectedKey: (projectKey: string | null) => void;
  /** Moves when the user asks for a project, the open one included. */
  openRequests?: number;
  isCreating: boolean;
  setIsCreating: (v: boolean) => void;
  reloadProjects: () => Promise<void>;
  /** Keyed by local_key. */
  setProjectDetailsMap: React.Dispatch<React.SetStateAction<Map<string, Project>>>;
  setDriftByProject: React.Dispatch<React.SetStateAction<Record<string, ProjectDriftState>>>;
  /**
   * Cached project from the router's overview map, used as the initial value
   * so the editor chrome (title, tabs) renders immediately while SEAM 1's
   * `selectProject` fetches fresh data. Avoids a flash of empty content
   * between overview and editor.
   */
  initialProject?: Project | null;
  initialProjectTab?: string | null;
  onInitialProjectTabConsumed?: () => void;
  createFromTemplates?: ProjectTemplate[] | null;
  onCreateFromTemplatesConsumed?: () => void;
  /** The group the user was viewing when they clicked Add Project. The wizard starts with it selected. */
  createInGroup?: string | null;
  onNavigateToSkill?: (skillName: string) => void;
  onNavigateToMcpServer?: (serverName: string) => void;
  onNavigateToSkillStore?: (skillId: string) => void;
  onNavigateToSkillStoreWithResult?: (result: { id: string; name: string; source: string; installs: number }) => void;
  onNavigateToDiscoverMcp?: (slug: string) => void;
  /** Opens the integration in Library > Integrations. */
  onNavigateToIntegration?: (id: string) => void;
  /** Opens the integration's Discover page, or the Discover grid for null. */
  onNavigateToDiscoverIntegration?: (id: string | null) => void;
  onNavigateToGroup?: (groupName: string) => void;
  onNavigateToCommand?: (commandId: string) => void;
  onNavigateToRule?: (ruleId: string) => void;
  /** Opens Library → Contexts, where contexts are created. */
  onNavigateToContexts?: () => void;
  /** Switches this project to its Sessions area, for the Memory tab's "Tidy with a session". Unset while agents are off. */
  onShowAgentSessions?: () => void;
  /** Opens a new session with a dev server's output in its message box. Unset while the project cannot take a session. */
  onSendToAgent?: (message: string) => void;
  /** Shown at the left of the top bar, such as the Sessions | Settings switcher. */
  topBarAccessory?: ReactNode;
  /**
   * Shown in place of the editor body, under the top bar, such as the
   * Sessions area. The top bar's actions stay. Undefined shows the editor.
   */
  areaContent?: ReactNode;
  /**
   * The Servers area is in front, with its own server panel. The Servers
   * tool tab then leaves its panel out, so the project's servers are not
   * polled twice. The tab's form edits are lost when this happens.
   */
  serversAreaShown?: boolean;
}

export function ProjectEditor({
  selectedKey,
  setSelectedKey,
  openRequests = 0,
  isCreating,
  setIsCreating,
  reloadProjects,
  setProjectDetailsMap,
  setDriftByProject,
  initialProject = null,
  initialProjectTab = null,
  onInitialProjectTabConsumed,
  createFromTemplates = null,
  onCreateFromTemplatesConsumed,
  createInGroup = null,
  onNavigateToSkill,
  onNavigateToMcpServer,
  onNavigateToSkillStore,
  onNavigateToSkillStoreWithResult,
  onNavigateToDiscoverMcp,
  onNavigateToIntegration,
  onNavigateToDiscoverIntegration,
  onNavigateToGroup,
  onNavigateToCommand,
  onNavigateToRule,
  onNavigateToContexts,
  onShowAgentSessions,
  onSendToAgent,
  topBarAccessory,
  areaContent,
  serversAreaShown = false,
}: ProjectEditorProps) {
  const { userId } = useCurrentUser();
  const { log, update } = useTaskLog();

  // A project opened while its integrations change shows none: the copy is about to be replaced.
  const openKey = isCreating ? null : selectedKey;
  const { project, dirty, held, hold: replaceHeld, setProject, setDirty } = useHeldProject(openKey, () =>
    selectedKey && integrationsChanging(selectedKey) ? null : initialProject,
  );
  /** Why the project with this key could not be read. */
  const [readFailure, setReadFailure] = useState<{ key: string; error: string } | null>(null);
  const [newName, setNewName] = useState("");
  // Wizard step 1 name handling. The name follows the folder basename until
  // the user types in the name field.
  const [nameEdited, setNameEdited] = useState(false);
  // Every registered project: labels the header when its name repeats, and
  // lets the wizard say that a name is shared. Empty while loading or when
  // loading failed; nothing depends on it for correctness.
  const [projectSummaries, setProjectSummaries] = useState<ProjectSummary[]>([]);
  // Wizard state (used while isCreating === true)
  // 1 Directory, 2 Agents, 3 Group, 4 Profile, 5 Templates, 6 Tools, 7 Settings.
  const [wizardStep, setWizardStep] = useState<WizardStepNumber>(1);
  /** The stored `contexts` at the last read or save, the base of a merge. */
  const storedContexts = useRef<string[]>([]);
  /** Attaches confirmed at the click and not yet saved. */
  const unsavedAttaches = useRef<UnsavedAttaches | null>(null);
  useForgetAttachesOnUnmount(unsavedAttaches);
  // Groups and profiles need a saved project, so the wizard only records the
  // choices here and applies them after the final save.
  const [wizardGroups, setWizardGroups] = useState<string[]>([]);
  const [wizardGroupsLoading, setWizardGroupsLoading] = useState(false);
  const [wizardProfiles, setWizardProfiles] = useState<string[]>([]);
  /** Profiles each selected group lists, keyed by group name. The backend gives them to the project once it joins. */
  const [wizardGroupProfiles, setWizardGroupProfiles] = useState<Record<string, string[]>>({});
  /** Tools found in the project directory, shown with a "Detected" badge. */
  const [wizardDetectedTools, setWizardDetectedTools] = useState<string[]>([]);
  const [wizardDiscovering, setWizardDiscovering] = useState(false);
  const [wizardDiscoveredAgents, setWizardDiscoveredAgents] = useState<string[]>([]);
  const [wizardDefaultAgents, setWizardDefaultAgents] = useState<string[]>([]);
  /** Non-empty when the wizard was launched from a "New project from template" action. */
  const [wizardSourceTemplates, setWizardSourceTemplates] = useState<string[]>([]);
  /**
   * The local_key of the stub project saved during step 1, so it can be
   * deleted on cancel and saved over at the end. A key, not the name: the
   * name may be shared with another project.
   */
  const wizardStubKey = useRef<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Orphan-config dialog: open when the picked directory has an on-disk
  // project config (`.automatic.json`, or a legacy `.automatic/project.json`)
  // that is not registered in Automatic. The user
  // then chooses to import it, wipe it, or cancel.
  // Set when wizard step 1 finds the chosen directory already registered,
  // so the user can open that project. `local_key` addresses it even when
  // another project shares its name; empty while it has no key.
  const [registeredHere, setRegisteredHere] = useState<{ directory: string; name: string; local_key: string } | null>(null);
  const [orphanDialog, setOrphanDialog] = useState<{
    directory: string;
    existingName: string;
    pendingName: string;
    libraryUse: ProjectLibraryUse | null;
  } | null>(null);
  const [orphanBusy, setOrphanBusy] = useState(false);
  const [orphanError, setOrphanError] = useState<string | null>(null);
  const [isRenaming, setIsRenaming] = useState(false);
  const [renameName, setRenameName] = useState("");

  // Refresh the registered projects when a project opens and whenever wizard
  // step 1 is shown, so a stub saved on an earlier pass and projects added
  // elsewhere are both current.
  useEffect(() => {
    if (isCreating && wizardStep !== 1) return;
    let cancelled = false;
    loadProjectSummaries()
      .then((summaries) => {
        if (!cancelled) setProjectSummaries(summaries);
      })
      .catch((err: unknown) => {
        console.error("get_project_summaries failed; shared-name hints disabled:", err);
        if (!cancelled) setProjectSummaries([]);
      });
    return () => {
      cancelled = true;
    };
  }, [isCreating, wizardStep, selectedKey, project?.name]);

  const wizardDirectory = isCreating ? (project?.directory ?? "") : "";

  // Keep the name in step with the folder until the user edits it. A name
  // another project uses is kept: projects may share a name.
  useEffect(() => {
    if (!isCreating || wizardStep !== 1 || nameEdited) return;
    setNewName(folderBasename(wizardDirectory));
  }, [isCreating, wizardStep, nameEdited, wizardDirectory]);

  // Fill the optional wizard steps when they are shown. The profile list is
  // already kept current by the loader further down.
  useEffect(() => {
    if (!isCreating) return;
    let cancelled = false;
    if (wizardStep === 3) {
      setWizardGroupsLoading(true);
      invoke<string[]>("list_groups")
        .then((names) => {
          if (cancelled) return;
          setAllGroups([...names].sort((a, b) => a.localeCompare(b)));
          // A prefilled group may have been deleted since the page was drawn.
          setWizardGroups((prev) => prev.filter((g) => names.includes(g)));
        })
        .catch((err: unknown) => {
          console.error("Failed to load groups for the wizard:", err);
          if (!cancelled) setError(`Failed to load groups: ${err}`);
        })
        .finally(() => {
          if (!cancelled) setWizardGroupsLoading(false);
        });
    } else if (wizardStep === 6) {
      loadToolEntries();
      invoke<string[]>("autodetect_tools_for_project", { projectDir: wizardDirectory })
        .then((names) => {
          if (!cancelled) setWizardDetectedTools(names);
        })
        .catch((err: unknown) => {
          // Detection only adds a badge, so the step still works without it.
          console.warn("Tool detection failed:", err);
          if (!cancelled) setWizardDetectedTools([]);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [isCreating, wizardStep, wizardDirectory]);

  // Read the profiles of each newly selected group, so the Profile step can
  // show what the groups will provide. A group that cannot be read is dropped
  // from the selection and named in the error, since the save would fail on it.
  useEffect(() => {
    if (!isCreating) return;
    const missing = wizardGroups.filter((g) => !(g in wizardGroupProfiles));
    if (missing.length === 0) return;
    let cancelled = false;
    (async () => {
      const loaded: Record<string, string[]> = {};
      const unreadable: string[] = [];
      for (const group of missing) {
        try {
          const raw: string = await invoke("read_group", { name: group });
          const parsed = JSON.parse(raw) as { profiles?: string[] };
          loaded[group] = parsed.profiles ?? [];
        } catch (err: unknown) {
          console.error(`Could not read group "${group}":`, err);
          unreadable.push(group);
        }
      }
      if (cancelled) return;
      setWizardGroupProfiles((prev) => ({ ...prev, ...loaded }));
      if (unreadable.length > 0) {
        setWizardGroups((prev) => prev.filter((g) => !unreadable.includes(g)));
        setError(`Could not read group${unreadable.length > 1 ? "s" : ""}: ${unreadable.join(", ")}`);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [isCreating, wizardGroups, wizardGroupProfiles]);

  const wizardTrimmedName = newName.trim();
  const wizardNameFormatProblem = projectNameFormatProblem(wizardTrimmedName);
  // The wizard's own stub is left out: after Back from step 2 it is
  // registered, but it is this same project.
  const wizardSharedNameNote =
    wizardNameFormatProblem === null
      ? sharedNameNote(wizardTrimmedName, projectsNamed(projectSummaries, wizardTrimmedName, wizardStubKey.current))
      : null;
  const wizardNameReady = wizardNameFormatProblem === null;

  // The open project's folder hint, shown in the header only when another
  // project has the same name.
  const headerLabels = useMemo(() => projectLabels(projectSummaries), [projectSummaries]);
  const headerHint =
    !isCreating && selectedKey !== null ? projectLabelFor(headerLabels, selectedKey).hint : null;

  // Available items to pick from
  const [availableAgents, setAvailableAgents] = useState<AgentInfo[]>([]);
  const [availableSkills, setAvailableSkills] = useState<string[]>([]);
  const [availableMcpServers, setAvailableMcpServers] = useState<string[]>([]);
  // Server name → id of the project it is limited to, for project servers.
  const [mcpServerScopes, setMcpServerScopes] = useState<Record<string, string>>({});

  // Plugin-locked resources — skills/rules that cannot be removed because
  // they are provided by a plugin whose tool is active on this project.
  const [pluginLockedSkills, setPluginLockedSkills] = useState<string[]>([]);
  const [pluginLockedRules, setPluginLockedRules] = useState<string[]>([]);

  const integrations = useIntegrations();
  const serverTitles = useMemo(() => accountServerTitles(integrations.items ?? []), [integrations.items]);
  // Entries an attached profile or an integration provides. They carry a
  // badge and lose their remove controls; the provider owns them.
  const profileLocks = useMemo(
    () => profileLockMap(project, new Map(integrations.items?.map((item) => [item.id, item.name]))),
    [project?.profile_contributions, project?.integration_contributions, integrations.items],
  );
  const [availableProfiles, setAvailableProfiles] = useState<string[]>([]);
  const [availableProfileData, setAvailableProfileData] = useState<ProjectProfile[]>([]);
  const [showAttachProfilePicker, setShowAttachProfilePicker] = useState(false);
  const [profileAttachSelection, setProfileAttachSelection] = useState<string | null>(null);
  const loadAvailableProfiles = async () => {
    try {
      const names: string[] = await invoke("get_project_profiles");
      const sorted = [...names].sort((a, b) => a.localeCompare(b));
      setAvailableProfiles(sorted);
      const loaded: ProjectProfile[] = await Promise.all(
        sorted.map(async (name) => {
          const raw: string = await invoke("read_project_profile", { name });
          return normaliseProfile(name, JSON.parse(raw) as Partial<ProjectProfile>);
        })
      );
      setAvailableProfileData(loaded);
    } catch {
      setAvailableProfiles([]);
      setAvailableProfileData([]);
    }
  };

  // Inline add state
  const [syncStatus, setSyncStatus] = useState<string | null>(null);

  // Drift detection state
  // null = unknown/not yet checked, DriftReport = result of last check
  const [driftReport, setDriftReport] = useState<DriftReport | null>(null);
  // Why the last drift check could not run, when it could not. Shown as a
  // banner, because a check that fails silently leaves "In Sync" on screen.
  const [driftCheckError, setDriftCheckError] = useState<string | null>(null);

  // Project problems state (e.g. MCP user-scope conflicts)
  // null = unknown/not yet checked, ProjectProblemsReport = result of last check
  const [problemsReport, setProblemsReport] = useState<ProjectProblemsReport | null>(null);
  const [valuesRemovals, setValuesRemovals] = useState<Record<string, ValuesRemoval>>({});
  // Why the last problems check could not run, when it could not. A failed
  // check must not leave an older report, or no banner at all, on screen.
  const [problemsCheckError, setProblemsCheckError] = useState<string | null>(null);
  // The project the drift and problems state above belongs to. It moves to
  // the new project in the same effect that clears that state.
  const [checksKey, setChecksKey] = useState<string | null>(selectedKey);

  // Drift diff modal state — null when closed
  const [driftDiffFile, setDriftDiffFile] = useState<{ file: DriftedFile; agentLabel: string } | null>(null);

  // Instruction file conflict modal state — null when closed, conflict when open
  const [instructionConflict, setInstructionConflict] = useState<InstructionFileConflict | null>(null);
  const [customAssetConflict, setCustomAssetConflict] = useState<CustomAssetConflict | null>(null);
  const [rebuildPreview, setRebuildPreview] = useState<RebuildPreview | null>(null);
  const [rebuildBusy, setRebuildBusy] = useState(false);
  // Agent removal dialog — null when closed.
  const [agentRemoval, setAgentRemoval] = useState<AgentRemovalDialog | null>(null);

  // Unified-mode source picker state — populated when the user toggles to
  // unified mode and the per-agent files have divergent user content.
  const [unifiedSourcePicker, setUnifiedSourcePicker] = useState<UnifiedCandidate[] | null>(null);
  const [unifiedSourcePickerBusy, setUnifiedSourcePickerBusy] = useState(false);

  // Project template state
  const [availableProjectTemplates, setAvailableProjectTemplates] = useState<ProjectTemplate[]>([]);
  const [showProjectTemplatePicker, setShowProjectTemplatePicker] = useState(false);
  /** The template name currently highlighted in the apply modal (single-select). */
  const [templateApplySelection, setTemplateApplySelection] = useState<string | null>(null);
  /** Result of the most recent successful apply, shown in the modal's confirmation view. */
  const [templateApplyResult, setTemplateApplyResult] = useState<{
    templateName: string;
    added: {
      agents: string[];
      skills: string[];
      mcp_servers: string[];
      user_agents: string[];
      user_commands: string[];
      hooks: string[];
      rules: string[];
    };
    /** True when the template carried unified instruction content, which only
     *  reaches disk on the next save. Every other asset is already persisted. */
    saveRequired: boolean;
  } | null>(null);
  /** Names of templates seeded into the new-project wizard so its panels can show provenance. */
  const [selectedProjectTemplates, setSelectedProjectTemplates] = useState<string[]>([]);
  // Pending unified instruction content + rules to write after next save (from template applies).
  // Each entry corresponds to one applied template; contents are concatenated on flush.
  // `projectKey` records who the entries belong to (a local_key) so switching
  // projects with an unsaved apply cannot write one project's instruction into
  // another; `null` means the project currently being created by the wizard,
  // which has no key yet.
  const pendingUnifiedInstruction = useRef<{
    projectKey: string | null;
    entries: { content: string; rules: string[] }[];
  } | null>(null);

  // Project file state
  const [projectFiles, setProjectFiles] = useState<ProjectFileInfo[]>([]);
  const [activeProjectFile, setActiveProjectFile] = useState<string | null>(null);
  const [projectFileContent, setProjectFileContent] = useState("");
  const [projectFileEditing, setProjectFileEditing] = useState(false);
  const [projectFileDirty, setProjectFileDirty] = useState(false);
  const [projectFileSaving, setProjectFileSaving] = useState(false);
  const [projectFileGenerating, setProjectFileGenerating] = useState(false);
  const [projectFileUpdating, setProjectFileUpdating] = useState(false);
  // Whether the master "Agent features" toggle is effectively on.
  // Controls whether AI Generate buttons are enabled.
  const [agentFeaturesEnabled, setAgentFeaturesEnabled] = useState(false);
  // Display label of the currently active Automatic agent (e.g. "Claude", "OpenAI").
  const [activeAgentLabel, setActiveAgentLabel] = useState<string>("Claude");
  // Incremented whenever any project configuration is mutated (saved, synced,
  // instruction files written, etc.).  A useEffect watches this counter and
  // re-evaluates recommendations after every change.
  const [projectVersion, setProjectVersion] = useState(0);
  const notifyProjectUpdated = () => setProjectVersion((v) => v + 1);

  // ── Autosave ─────────────────────────────────────────────────────────────
  // Edits to a saved project persist on their own; the Save button is only a
  // fallback for a failed save and for changes Automatic made itself (the
  // autodetect merge on open, a template's pending instruction content).
  // `markDirty` is the edit entry point: it bumps `autosaveTick`, and the
  // effect below saves the project as rendered after that edit.
  const [autosaveTick, setAutosaveTick] = useState(0);
  const autosaveInFlight = useRef(false);
  const autosaveQueued = useRef(false);
  // Counts edits, so a save that finishes after a newer edit does not replace
  // that edit with what it read back from disk.
  const editSeq = useRef(0);
  /** The `editSeq` that the last save took. Edits after it are not saved yet. */
  const savedSeq = useRef(0);
  /** Saves made on leaving a project, by its key. Opening it again waits for them. */
  const leaveSaves = useRef(new Map<string, Promise<void>>());
  const heldRef = useRef(held);
  heldRef.current = held;
  /** Shows a project as it was read, in place of what was held and its edits. */
  const hold: typeof replaceHeld = (next) => {
    savedSeq.current = editSeq.current;
    replaceHeld(next);
  };
  /** An open inline editor holds a draft entry in the project. */
  const draftOpen = useRef(false);
  const selectedKeyRef = useRef(selectedKey);
  selectedKeyRef.current = selectedKey;
  /** Counts selections, so the reply of a slow read cannot replace a project opened after it. */
  const selectionSeq = useRef(0);
  /** Gives back the save turn that the read after an integration change holds. */
  const releaseRead = useRef<(() => void) | null>(null);
  const projectFileBusy = useRef(false);
  projectFileBusy.current = projectFileDirty || projectFileEditing;

  // While its integrations change, the project takes no edits: every area that
  // can change it is `inert`. It unlocks once SEAM 1 has read it again.
  const integrationChange = useIntegrationChange(isCreating ? "" : (selectedKey ?? ""));
  const locked = isLocked(integrationChange);
  const editorBody = useRef<HTMLDivElement>(null);
  useReportUnsaved(isCreating ? null : selectedKey, dirty || projectFileDirty);
  useFocusAfterLock(selectedKey, locked, editorBody);

  // A read-only project is shown but never saved. An edit to it is undone
  // by reloading the stored project, and the header label says why.
  // Read-only on its own, or because its folder sits inside a read-only
  // project (`read_only_owner`).
  const readOnly =
    !isCreating && (project?.local_read_only === true || Boolean(project?.read_only_owner));
  const [readOnlyNotice, setReadOnlyNotice] = useState(false);
  // An archived project is not synced. Its settings can still be edited and
  // saved, but every Sync action is off until it is unarchived.
  const archived = !isCreating && project?.local_archived === true;
  const [archiveBusy, setArchiveBusy] = useState(false);
  // Items an unarchived project still names that the library no longer has.
  // Sweeps skipped the project while it was archived, so renames and
  // removals made then did not reach it.
  const [missingAfterUnarchive, setMissingAfterUnarchive] = useState<string[]>([]);
  useEffect(() => setMissingAfterUnarchive([]), [selectedKey]);
  useEffect(() => {
    if (!readOnlyNotice) return;
    const timer = window.setTimeout(() => setReadOnlyNotice(false), 5000);
    return () => window.clearTimeout(timer);
  }, [readOnlyNotice]);

  // Edit paths that set `dirty` directly, or save on their own, bypass
  // `markDirty`. Any of them that leaves a read-only project dirty is undone
  // here the same way.
  useEffect(() => {
    if (!readOnly || !dirty || !selectedKey) return;
    setReadOnlyNotice(true);
    void reloadProject(selectedKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [readOnly, dirty, selectedKey]);

  const markDirty = (v: boolean) => {
    if (v && readOnly) {
      setReadOnlyNotice(true);
      if (selectedKey) void reloadProject(selectedKey);
      return;
    }
    setDirty(v);
    if (v) {
      editSeq.current += 1;
      setAutosaveTick((t) => t + 1);
    }
  };
  const [availableTemplates, setAvailableTemplates] = useState<string[]>([]);
  const [showTemplatePicker, setShowTemplatePicker] = useState(false);
  const [availableRules, setAvailableRules] = useState<{ id: string; name: string }[]>([]);

  const navLayout = useProjectNavLayout();
  // The Memory tab's "Tidy with a session" follows the Enable agents setting.
  const agentSessionsEnabled = useAgentSessionsEnabled();
  const { startDraft } = useAgentSessions();

  // Tab navigation within a project
  type ProjectTab = "summary" | "agents" | "commands" | "hooks" | "custom_agents" | "skills" | "integrations" | "mcp_servers" | "groups" | "profiles" | "contexts" | "project_file" | "rules" | "docs_files" | "docs_links" | "docs_notes" | "memory" | "activity" | "recommendations" | "tools" | "settings";
  type ProjectGroup = "summary" | "project_file" | "rules" | "skills" | "integrations" | "mcp_servers" | "custom_agents" | "commands" | "hooks" | "contexts" | "configuration" | "documentation" | "memory" | "activity" | "insights";

  const PROJECT_GROUPS: {
    id: ProjectGroup;
    label: string;
    tabs: { id: ProjectTab; label: string }[];
  }[] = [
    { id: "summary", label: "Summary", tabs: [] },
    { id: "project_file", label: "Instructions", tabs: [{ id: "project_file", label: "Instructions" }] },
    { id: "rules", label: "Rules", tabs: [{ id: "rules", label: "Rules" }] },
    { id: "skills", label: "Skills", tabs: [{ id: "skills", label: "Skills" }] },
    { id: "integrations", label: "Integrations", tabs: [{ id: "integrations", label: "Integrations" }] },
    { id: "mcp_servers", label: "MCP", tabs: [{ id: "mcp_servers", label: "MCP" }] },
    { id: "custom_agents", label: "Agents", tabs: [{ id: "custom_agents", label: "Agents" }] },
    { id: "commands", label: "Commands", tabs: [{ id: "commands", label: "Commands" }] },
    { id: "hooks", label: "Hooks", tabs: [{ id: "hooks", label: "Hooks" }] },
    { id: "contexts", label: "Contexts", tabs: [{ id: "contexts", label: "Contexts" }] },
    {
      id: "documentation",
      label: "Documentation",
      tabs: [
        { id: "docs_files", label: "Files & Dirs" },
        { id: "docs_links", label: "Links" },
        { id: "docs_notes", label: "Notes" },
      ],
    },
  ];

  // Project controls: secondary views (Configuration, Insights, Activity, Memory) opened from the controls bar.
  const PROJECT_CONTROLS: {
    id: ProjectGroup;
    label: string;
    tabs: { id: ProjectTab; label: string }[];
  }[] = [
    {
      id: "configuration",
      label: "Configuration",
      tabs: [
        { id: "agents", label: "Providers" },
        { id: "tools", label: "Tools" },
        { id: "groups", label: "Groups" },
        { id: "profiles", label: "Profiles" },
        { id: "settings", label: "Settings" },
      ],
    },
    { id: "insights", label: "Insights", tabs: [{ id: "recommendations", label: "Recommendations" }] },
    { id: "activity", label: "Activity", tabs: [{ id: "activity", label: "Activity" }] },
    { id: "memory", label: "Memory", tabs: [{ id: "memory", label: "Memory" }] },
  ];


  /** Derive the group for a given tab id */
  function groupForTab(tab: ProjectTab): ProjectGroup {
    for (const g of PROJECT_GROUPS) {
      if (g.id === "summary" && tab === "summary") return "summary";
      if (g.tabs.some((t) => t.id === tab)) return g.id;
    }
    // Also check the project controls bar (rendered separately above the title).
    for (const g of PROJECT_CONTROLS) {
      if (g.tabs.some((t) => t.id === tab)) return g.id;
    }
    return "summary";
  }

  /** True when the given group belongs to the secondary (controls) bar. */
  function isSecondaryGroup(group: ProjectGroup): boolean {
    return PROJECT_CONTROLS.some((c) => c.id === group);
  }

  const [projectTab, setProjectTab] = useState<ProjectTab>("summary");
  const [projectGroup, setProjectGroup] = useState<ProjectGroup>("summary");

  // Tool sub-tab state: null = show the overview; string = tool name of the selected tool detail tab.
  const [toolTab, setToolTab] = useState<string | null>(null);
  // Tool entries loaded — shared by the Configuration → Tools sub-tab and top-level tool tabs.
  const [toolEntries, setToolEntries] = useState<ProjectToolEntry[]>([]);
  const [toolEntriesLoading, setToolEntriesLoading] = useState(false);

  // When non-null, a top-level tool tab is active (overrides projectGroup/projectTab indicators).
  const [activeToolName, setActiveToolName] = useState<string | null>(null);

  // The view to restore when the user closes a secondary (controls bar) view via the X button.
  // Captured on entry into a secondary group; not updated while navigating between secondary items.
  const [returnView, setReturnView] = useState<{ group: ProjectGroup; tool: string | null }>(
    { group: "summary", tool: null },
  );

  function loadToolEntries() {
    setToolEntriesLoading(true);
    invoke<ProjectToolEntry[]>("list_tools_with_detection")
      .then((data) => { setToolEntries(data); setToolEntriesLoading(false); })
      .catch((err) => { console.error("Failed to load tools:", err); setToolEntriesLoading(false); });
  }

  /** Switch to a group; auto-select first sub-tab (or "summary") */
  function selectGroup(group: ProjectGroup) {
    // Capture the view to return to when entering a secondary group from a non-secondary one.
    // Navigating between secondary items does not overwrite this.
    if (isSecondaryGroup(group) && !isSecondaryGroup(projectGroup)) {
      setReturnView({ group: projectGroup, tool: activeToolName });
    }
    setActiveToolName(null);
    setProjectGroup(group);
    if (group === "summary") {
      setProjectTab("summary");
    } else {
      // Check both PROJECT_GROUPS and PROJECT_CONTROLS for the group definition.
      const g =
        PROJECT_GROUPS.find((g) => g.id === group) ??
        PROJECT_CONTROLS.find((g) => g.id === group);
      if (g && g.tabs.length > 0) {
        const tab = g.tabs[0]!.id;
        setProjectTab(tab);
        // Trigger data loading for tabs that need it.
        if (tab === "activity" && selectedKey) {
          loadActivityPage(selectedKey, 0);
        }
        if (tab === "tools") {
          setToolTab(null);
          loadToolEntries();
        }
      }
    }
  }

  /** Switch to a specific tab and update the group accordingly */
  function selectTab(tab: ProjectTab) {
    setActiveToolName(null);
    setProjectTab(tab);
    setProjectGroup(groupForTab(tab));
    if (tab !== "rules") setCustomRuleEditingIdx(null);
    if (tab !== "commands") setCustomCommandEditingIdx(null);
    if (tab !== "skills") setCustomSkillEditingIdx(null);
    if (tab === "activity" && selectedKey) {
      loadActivityPage(selectedKey, 0);
    }
    if (tab === "tools") {
      // Reset tool detail view and load available tool entries.
      setToolTab(null);
      loadToolEntries();
    }
  }

  /** Activate a top-level enabled-tool tab directly from the primary nav bar */
  function selectTopLevelTool(name: string) {
    setActiveToolName(name);
    // Deactivate static group/tab highlights.
    setProjectGroup("summary");
    setProjectTab("summary");
  }

  /** Close the active secondary view and restore the view that was active before it was opened. */
  function closeSecondaryView() {
    if (returnView.tool !== null) {
      selectTopLevelTool(returnView.tool);
    } else {
      selectGroup(returnView.group);
    }
  }

  /**
   * True when a group with these tabs renders a sub-tab bar. The sub-tab bar
   * and the secondary close button both use this rule, so a secondary view
   * always has exactly one close button.
   */
  function showsSubTabBar(tabs: readonly { id: ProjectTab }[]): boolean {
    return tabs.length > 1;
  }

  /** True when a secondary group has more than one sub-tab, so it renders a sub-tab bar. */
  function secondaryGroupHasSubTabs(group: ProjectGroup): boolean {
    const controls = PROJECT_CONTROLS.find((c) => c.id === group);
    return controls !== undefined && showsSubTabBar(controls.tabs);
  }

  /** Close button for a secondary view. It sits at the end of the sub-tab bar, or in a thin bar of its own. */
  const secondaryCloseButton = (
    <button
      type="button"
      onClick={closeSecondaryView}
      aria-label="Close and return to previous view"
      title="Close"
      className="p-1 text-text-muted hover:text-text-base transition-colors"
    >
      <X size={14} />
    </button>
  );

  const { selectedMemories, loadingMemories, memoriesLoadFailed, loadMemories } = useProjectMemories(selectedKey, setError);


  // Groups state — names of all groups this project belongs to, and the full
  // list of all available groups (for the "add to group" picker).
  const [projectGroupMemberships, setProjectGroupMemberships] = useState<string[]>([]);
  /** Profile name to the listing group, for groups this checkout has not joined. */
  const [unjoinedGroupProfiles, setUnjoinedGroupProfiles] = useState<Record<string, string>>({});
  const [allGroups, setAllGroups] = useState<string[]>([]);
  const [loadingGroups, setLoadingGroups] = useState(false);

  // Recommendations state
  const [recommendations, setRecommendations] = useState<ProjectRecommendation[]>([]);
  const [aiRecsLoading, setAiRecsLoading] = useState(false);
  const [aiRecsLastRunAt, setAiRecsLastRunAt] = useState<string | null>(null);

  // Derived recommendation display values.
  // AI-skill/MCP individual records are collapsed into single rollup cards so the
  // list stays concise — the full suggestions live on the Skills / MCP Servers tabs.
  const normalRecs = recommendations.filter(
    (r) => r.source !== "automatic-ai-skills" && r.source !== "automatic-ai-mcp",
  );
  const aiSkillsRollupCount = recommendations.filter((r) => r.source === "automatic-ai-skills").length;
  const aiMcpRollupCount    = recommendations.filter((r) => r.source === "automatic-ai-mcp").length;
  const recsDisplayCount =
    normalRecs.length +
    (aiSkillsRollupCount > 0 ? 1 : 0) +
    (aiMcpRollupCount > 0 ? 1 : 0);

  // Skills tab AI suggestion state
  const [aiSkillsLoading, setAiSkillsLoading] = useState(false);
  const [aiSkillsSuggestions, setAiSkillsSuggestions] = useState<ProjectRecommendation[]>([]);

  // MCP Servers tab AI suggestion state
  const [aiMcpLoading, setAiMcpLoading] = useState(false);
  const [aiMcpSuggestions, setAiMcpSuggestions] = useState<ProjectRecommendation[]>([]);

  // Activity state
  const { activityEntries, loadingActivity, activityLoadFailed, loadActivity } = useProjectActivity(selectedKey);
  // Activity tab pagination (50 per page, 0-based page index)
  const [activityPage, setActivityPage] = useState(0);
  const [activityTotalCount, setActivityTotalCount] = useState(0);
  const [activityPageEntries, setActivityPageEntries] = useState<ActivityEntry[]>([]);
  const [loadingActivityPage, setLoadingActivityPage] = useState(false);
  const ACTIVITY_PAGE_SIZE = 50;

  const projectDocs = useProjectDocs(selectedKey);
  const { loadDocs, saveDocs } = projectDocs;

  const { drafts: docDrafts, updateDrafts } = useDocDrafts(selectedKey);
  /** Changes the drafts of the project this render shows, which may not be the open one when slow work ends. */
  const changeDocDrafts = (change: Parameters<typeof updateDrafts>[1]) => {
    if (selectedKey !== null) updateDrafts(selectedKey, change);
  };

  const fileDocEntries = useMemo(
    () => Object.entries(projectDocs.docs ?? {}).filter(([, entry]) => !isHttpDocPath(entry.path) && !isManagedDocNotePath(entry.path)),
    [projectDocs.docs],
  );
  const linkDocEntries = useMemo(
    () => Object.entries(projectDocs.docs ?? {}).filter(([, entry]) => isHttpDocPath(entry.path)),
    [projectDocs.docs],
  );
  // Custom rule editing state (for inline project rules in the Rules tab)
  const [customRuleEditingIdx, setCustomRuleEditingIdx] = useState<number | null>(null);
  const [customRuleEditName, setCustomRuleEditName] = useState("");
  const [customRuleEditContent, setCustomRuleEditContent] = useState("");
  const [globalRuleContentCache, setGlobalRuleContentCache] = useState<Record<string, string>>({});

  // Custom agent editing state (for project-local agents in the Agents tab)
  const [customAgentEditingIdx, setCustomAgentEditingIdx] = useState<number | null>(null);
  const [customAgentEditName, setCustomAgentEditName] = useState("");
  const [customAgentEditContent, setCustomAgentEditContent] = useState("");

  // Workspace agents state (user_agents from global registry)
  const [availableUserAgents, setAvailableUserAgents] = useState<SubagentEntry[]>([]);
  const [userAgentAdding, setUserAgentAdding] = useState(false);
  const [userAgentSearch, setUserAgentSearch] = useState("");

  // Workspace commands state (user_commands from global registry)
  const [availableUserCommands, setAvailableUserCommands] = useState<UserCommandEntry[]>([]);
  const [userCommandAdding, setUserCommandAdding] = useState(false);
  const [userCommandSearch, setUserCommandSearch] = useState("");

  // Hooks state (lifecycle hooks from the global library, keyed by hook id)
  const [availableHooks, setAvailableHooks] = useState<HookEntry[]>([]);
  const [hookAdding, setHookAdding] = useState(false);
  const [hookSearch, setHookSearch] = useState("");

  // Custom command editing state (for project-local commands)
  const [customCommandEditingIdx, setCustomCommandEditingIdx] = useState<number | null>(null);
  const [customCommandEditName, setCustomCommandEditName] = useState("");
  const [customCommandEditContent, setCustomCommandEditContent] = useState("");

  // Custom skill editing state (for project-local skills)
  const [customSkillEditingIdx, setCustomSkillEditingIdx] = useState<number | null>(null);
  const [customSkillEditName, setCustomSkillEditName] = useState("");
  const [customSkillEditContent, setCustomSkillEditContent] = useState("");

  // Expanded workspace command preview state (mirrors SkillSelector pattern)
  const [expandedCommandId, setExpandedCommandId] = useState<string | null>(null);
  const [expandedCommandContent, setExpandedCommandContent] = useState<string>("");
  const [expandedCommandLoading, setExpandedCommandLoading] = useState(false);
  const [expandedCommandError, setExpandedCommandError] = useState<string | null>(null);

  // Global rule picker state (dropdown add, mirrors SkillSelector pattern)
  const [globalRuleAdding, setGlobalRuleAdding] = useState(false);
  const [globalRuleSearch, setGlobalRuleSearch] = useState("");

  // Installed editors for the "Open in" dropdown.
  const { editors: installedEditors, iconPaths: editorIconPaths } = useInstalledEditors();
  const [openInDropdownOpen, setOpenInDropdownOpen] = useState(false);
  const openInDropdownRef = useRef<HTMLDivElement>(null);
  const userAgentDropdownRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    loadAvailableAgents();
    loadAvailableSkills();
    loadAvailableMcpServers();
    loadAvailableTemplates();
    loadAvailableRules();
    loadAvailableProjectTemplates();
    loadAvailableUserAgents();
    loadAvailableUserCommands();
    loadAvailableHooks();
    // Effective state of the master Settings > Agents toggle.
    invoke<boolean>("agent_features_enabled").then(setAgentFeaturesEnabled).catch(() => setAgentFeaturesEnabled(false));
    // Active agent display label for the task log.
    invoke<{ active_agent?: string }>("read_settings")
      .then((s) => setActiveAgentLabel(agentIdToLabel(s.active_agent ?? "anthropic")))
      .catch(() => {});
  }, []);

  useEffect(() => {
    const ruleIds = ((project?.file_rules || {})["_project"] || []) as string[];
    if (ruleIds.length === 0) return;

    let cancelled = false;

    async function warmGlobalRuleContent(): Promise<void> {
      for (const ruleId of ruleIds) {
        if (globalRuleContentCache[ruleId] !== undefined) continue;
        try {
          // The pill counts the rule body, not the JSON wrapper read_rule returns.
          const content = await readRuleContent(ruleId);
          if (!cancelled) {
            setGlobalRuleContentCache((prev) => (prev[ruleId] !== undefined ? prev : { ...prev, [ruleId]: content }));
          }
        } catch {
          if (!cancelled) {
            setGlobalRuleContentCache((prev) => (prev[ruleId] !== undefined ? prev : { ...prev, [ruleId]: "" }));
          }
        }
      }
    }

    void warmGlobalRuleContent();

    return () => {
      cancelled = true;
    };
  }, [globalRuleContentCache, project?.file_rules]);

  // Close "Open in" dropdown when clicking outside
  useEffect(() => {
    if (!openInDropdownOpen) return;
    const handler = (e: MouseEvent) => {
      if (openInDropdownRef.current && !openInDropdownRef.current.contains(e.target as Node)) {
        setOpenInDropdownOpen(false);
      }
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, [openInDropdownOpen]);

  draftOpen.current =
    customRuleEditingIdx !== null ||
    customAgentEditingIdx !== null ||
    customCommandEditingIdx !== null ||
    customSkillEditingIdx !== null;

  /**
   * Saves the edits of a project the user leaves, which its autosave no longer
   * can. As with an autosave, an unfinished draft entry is not saved.
   */
  const saveOnLeave = ({ key, project: left, dirty: unsaved }: typeof held) => {
    if (key === null || left === null || !unsaved || editSeq.current === savedSeq.current) return;
    if (left.local_read_only === true || left.read_only_owner || draftOpen.current) return;
    savedSeq.current = editSeq.current;
    // The save takes the contexts attached since the last one, so they stay confirmed.
    const attached = unsavedAttaches.current?.key === key ? unsavedAttaches.current.slugs : [];
    const kept = attached.filter((slug) => left.contexts?.includes(slug));
    if (unsavedAttaches.current && kept.length > 0) {
      unsavedAttaches.current = { key, slugs: attached.filter((slug) => !kept.includes(slug)) };
    }
    const toSave = { ...left, updated_at: new Date().toISOString() };
    const save = saveProject(key, JSON.stringify(toSave, null, 2))
      .then(() => setProjectDetailsMap((prev) => new Map(prev).set(key, toSave)))
      .catch((err: unknown) => {
        console.error("Saving on leave failed:", err);
        forgetAttaches(key, kept);
        log(`The last changes to "${left.name}" were not saved: ${err}`, "error");
      })
      .finally(() => {
        if (leaveSaves.current.get(key) === save) leaveSaves.current.delete(key);
      });
    leaveSaves.current.set(key, save);
  };

  // The state below belongs to the project that was open, so it goes with it.
  useLayoutEffect(() => {
    if (openKey === null) return;
    return () => {
      // The render that brings the new project also holds an edit made in the same step.
      if (heldRef.current.key === openKey) saveOnLeave(heldRef.current);
      setReadFailure(null);
      setSyncStatus(null);
      setIsRenaming(false);
      setOpenInDropdownOpen(false);
      setCustomAgentEditingIdx(null);
      setCustomCommandEditingIdx(null);
      setCustomSkillEditingIdx(null);
      setProjectFiles([]);
      setActiveProjectFile(null);
      setProjectFileContent("");
      setProjectFileEditing(false);
      setProjectFileDirty(false);
      setShowTemplatePicker(false);
      setShowProjectTemplatePicker(false);
      setDriftDiffFile(null);
      setInstructionConflict(null);
      setCustomAssetConflict(null);
      setAgentRemoval(null);
      setRebuildPreview(null);
      setUnifiedSourcePicker(null);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openKey]);

  // A removed project must not come back through a save of its last edits.
  useEffect(() => {
    const drop = (event: Event) => {
      const removed = (event as CustomEvent<{ local_key?: string } | null>).detail?.local_key;
      if (removed && heldRef.current.key === removed) savedSeq.current = editSeq.current;
    };
    window.addEventListener("project-removed", drop);
    return () => window.removeEventListener("project-removed", drop);
  }, []);

  // Selecting the open project again reads it again when that failed before.
  useEffect(() => {
    if (openKey !== null && readFailure?.key === openKey) void selectProject(openKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openRequests]);

  // SEAM 1 — load the active project whenever `selectedKey` changes (not in create flow),
  // and again after each change to its integrations.
  useEffect(() => {
    // Abandons the read that may still run, however it ends.
    const abandon = () => {
      selectionSeq.current += 1;
      releaseRead.current?.();
    };
    if (!selectedKey || isCreating) return abandon;
    if (integrationsChanging(selectedKey)) {
      setProject(null);
      setDirty(false);
      return abandon;
    }
    if (integrationChange.reads > 0) {
      // An integration adds servers and skills to the library.
      void loadAvailableMcpServers();
      void loadAvailableSkills();
    }
    void selectProject(selectedKey);
    return abandon;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedKey, integrationChange.reads]);

  // After a project is selected via the router, switch to the requested tab.
  useEffect(() => {
    if (!initialProjectTab) return;
    const validTabs = ["summary", "agents", "skills", "integrations", "mcp_servers", "commands", "hooks", "custom_agents", "groups", "profiles", "contexts", "project_file", "rules", "memory", "activity", "recommendations", "settings"] as const;
    type ProjectTab = typeof validTabs[number];
    if (validTabs.includes(initialProjectTab as ProjectTab)) {
      selectTab(initialProjectTab as ProjectTab);
    }
    onInitialProjectTabConsumed?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialProjectTab]);

  // SEAM 2 — when mounted with isCreating=true, run startCreate exactly once.
  // The router flips isCreating; the editor seeds the wizard.
  useEffect(() => {
    if (isCreating) {
      void startCreate({
        ...(createFromTemplates && createFromTemplates.length > 0 ? { fromTemplates: createFromTemplates } : {}),
        ...(createInGroup ? { inGroup: createInGroup } : {}),
      });
      onCreateFromTemplatesConsumed?.();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Reset drift + problems + recommendations state whenever the active project changes
  useEffect(() => {
    setChecksKey(selectedKey);
    setDriftReport(null);
    setProblemsReport(null);
    setDriftCheckError(null);
    setProblemsCheckError(null);
    setCustomRuleEditingIdx(null);
    setGlobalRuleAdding(false);
    setGlobalRuleSearch("");
    setRecommendations([]);
    setAiRecsLastRunAt(null);
    setAiSkillsSuggestions([]);
    setAiMcpSuggestions([]);
    setActiveToolName(null);
    // Load tool entries eagerly so enabled tools can appear in the top-level nav.
    if (selectedKey) loadToolEntries();
  }, [selectedKey]);

  // Reload tool entries when a plugin is toggled elsewhere (e.g. Settings),
  // so newly-enabled plugin tabs appear in the sidebar without a project switch.
  useEffect(() => {
    if (!selectedKey) return;
    const handler = () => { loadToolEntries(); };
    window.addEventListener("plugins-updated", handler);
    return () => window.removeEventListener("plugins-updated", handler);
  }, [selectedKey]);

  // Profiles are edited on their own library page. Saving one rewrites every
  // attached project's config behind this editor, so reload the open project
  // (unless it has unsaved edits) and refresh the attach picker.
  useEffect(() => {
    loadAvailableProfiles();
    const handler = () => {
      loadAvailableProfiles();
      if (selectedKey && !isCreating && !dirty) reloadProject(selectedKey);
    };
    window.addEventListener("profiles-updated", handler);
    return () => window.removeEventListener("profiles-updated", handler);
  }, [selectedKey, isCreating, dirty]);

  // Fetch plugin-locked skills/rules whenever the project's tools change.
  useEffect(() => {
    const tools = project?.tools ?? [];
    if (tools.length === 0) {
      setPluginLockedSkills([]);
      setPluginLockedRules([]);
      return;
    }
    invoke<{ skills: string[]; rules: string[] }>("get_plugin_locked_resources", { tools })
      .then(({ skills, rules }) => {
        setPluginLockedSkills(skills);
        setPluginLockedRules(rules);
      })
      .catch(() => {
        setPluginLockedSkills([]);
        setPluginLockedRules([]);
      });
  }, [project?.tools?.join(",")]);

  // Autosave a saved project after each edit. The wizard saves on its own
  // steps. An open inline editor (rule, sub-agent, command, skill) holds a
  // draft entry that is not ready to be written to agent config files, so the
  // save waits for that editor to commit.
  useEffect(() => {
    if (autosaveTick === 0 || !dirty || isCreating || !selectedKey || !project) return;
    if (readOnly) return;
    if (draftOpen.current) return;
    // One save at a time: edits made meanwhile are covered by a single
    // follow-up save of the then-current project.
    if (autosaveInFlight.current) {
      autosaveQueued.current = true;
      return;
    }
    autosaveInFlight.current = true;
    const name = selectedKey;
    // The backend saves an archived project without syncing it.
    const synced = Boolean(project.directory) && project.agents.length > 0 && project.local_archived !== true;
    setSyncStatus("syncing");
    saveProjectSnapshot(project)
      .then(async (ok) => {
        if (!ok || selectedKeyRef.current !== name) return;
        if (synced) {
          markSynced(name);
          refreshProblemsReport(name);
          // Rules and instruction settings change the generated files. Leave
          // them alone while the user has an instruction file open for edit.
          if (!projectFileBusy.current) await loadProjectFiles(name);
        }
        notifyProjectUpdated();
        setTimeout(() => setSyncStatus((cur) => (cur === "syncing" ? cur : null)), 4000);
      })
      .finally(() => {
        autosaveInFlight.current = false;
        if (autosaveQueued.current) {
          autosaveQueued.current = false;
          setAutosaveTick((t) => t + 1);
        }
      });
  }, [autosaveTick]);

  // Periodically check for configuration drift while a project tab is active.
  //
  // Note: this check runs even while `dirty` is true so that the per-project
  // drift indicator (`driftByProject[name]`) stays in agreement with the
  // background sweep that powers the projects-list badge.  The in-page drift
  // banner and header indicator remain gated on `!dirty` separately, so the
  // "save first" UX is unchanged — but the list badge no longer disagrees
  // with the project page when an in-memory edit (e.g. an autodetect merge
  // performed by `selectProject`) makes the project dirty on entry.
  useEffect(() => {
    // A failure belongs to the project it was seen on.
    setDriftCheckError(null);
    setProblemsCheckError(null);
    const name = selectedKey;
    if (!name || !project || !project.directory || isCreating) {
      setDriftReport(null);
      return;
    }
    // Without agents there are no files to drift, but the project can still
    // name skills the library no longer has.
    const canDrift = project.agents.length > 0;
    if (!canDrift) setDriftReport(null);

    // Owned by this run of the effect. A check still running for the project
    // the user just left must not hold back the first check of the new one.
    // `cancelled` drops the reply of a run that is no longer current, so an
    // older reply cannot overwrite a newer one when the effect re-runs.
    let inFlight = false;
    let cancelled = false;
    const runCheck = async () => {
      if (inFlight) return;
      inFlight = true;
      try {
        // Settled separately so a failing drift check cannot leave a stale
        // problems banner on screen, and the reverse.
        const [[driftResult], [problemsResult]] = await Promise.all([
          Promise.allSettled(canDrift ? [invoke<string>("check_project_drift", { name })] : []),
          Promise.allSettled([invoke<string>("check_project_problems", { name })]),
        ]);
        if (cancelled) return;
        applyProblemsResult(name, problemsResult);
        if (!driftResult) return;
        const report = applyDriftResult(name, driftResult);
        // The conflict dialogs belong to the open project only.
        if (report === null || selectedKeyRef.current !== name) return;
        surfaceConflicts(report);
      } finally {
        inFlight = false;
      }
    };

    // Run immediately on mount / project change, then every 15 seconds
    runCheck();
    const interval = setInterval(runCheck, 15_000);
    return () => {
      cancelled = true;
      clearInterval(interval);
    };
  }, [selectedKey, project?.directory, project?.agents.length, isCreating]);

  /**
   * Record one settled problems check. A reply that cannot be parsed is a
   * failed problems check, never a failed drift check.
   */
  const applyProblemsResult = (name: string, result: PromiseSettledResult<string>) => {
    if (result.status === "rejected") {
      applyProblemsCheckFailure(name, result.reason);
      return;
    }
    let report: ProjectProblemsReport;
    try {
      report = JSON.parse(result.value) as ProjectProblemsReport;
    } catch (err) {
      applyProblemsCheckFailure(name, err);
      return;
    }
    applyProblemsReport(name, report);
  };

  /**
   * Record one settled drift check. Returns the report, or null when the
   * check failed or its reply could not be parsed.
   */
  const applyDriftResult = (name: string, result: PromiseSettledResult<string>): DriftReport | null => {
    if (result.status === "rejected") {
      applyDriftCheckFailure(name, result.reason);
      return null;
    }
    let report: DriftReport;
    try {
      report = JSON.parse(result.value) as DriftReport;
    } catch (err) {
      applyDriftCheckFailure(name, err);
      return null;
    }
    applyDriftReport(name, report);
    return report;
  };

  /**
   * Open the first instruction file conflict, or else the first custom asset
   * conflict, unless a conflict dialog is already open. One at a time keeps
   * the UI calm.
   */
  const surfaceConflicts = (report: DriftReport) => {
    const conflicts = report.instruction_conflicts ?? [];
    if (conflicts.length > 0) {
      setInstructionConflict((prev) => prev ?? conflicts[0]!);
    }
    const customConflicts = report.custom_conflicts ?? [];
    if (customConflicts.length > 0) {
      setCustomAssetConflict((prev) => {
        if (prev !== null) return prev;
        if (conflicts.length > 0) return prev;
        return customConflicts[0]!;
      });
    }
  };

  /**
   * Record a drift check that ran. The list card is keyed by project, so it
   * is always updated. The page state is only updated while that project is
   * still the open one, so a late reply cannot land on another project.
   */
  const applyDriftReport = (name: string, report: DriftReport) => {
    setDriftByProject((prev) => ({ ...prev, [name]: driftChecked(report.drifted) }));
    if (selectedKeyRef.current !== name) return;
    setDriftCheckError(null);
    setDriftReport(report);
  };

  /**
   * Record a drift check that could not run. The last report may be out of
   * date, so it goes, and the project shows the failure instead of "In Sync".
   */
  const applyDriftCheckFailure = (name: string, err: unknown) => {
    const error = checkErrorText(err);
    setDriftByProject((prev) => ({ ...prev, [name]: { status: "failed", error } }));
    if (selectedKeyRef.current !== name) return;
    setDriftCheckError(error);
    setDriftReport(null);
  };

  /** Record that the project's files were just written, so nothing has drifted. */
  const markSynced = (name: string) => {
    setDriftByProject((prev) => ({ ...prev, [name]: driftChecked(false) }));
    // While creating, no project is selected yet and the page is the new one.
    if (selectedKeyRef.current !== null && selectedKeyRef.current !== name) return;
    setDriftReport({ drifted: false, agents: [] });
    setDriftCheckError(null);
  };

  /**
   * Run the drift check again after an action that changes the files, and
   * record the outcome. Returns the report, or null when the check failed.
   */
  const recheckDrift = async (name: string): Promise<DriftReport | null> => {
    let report: DriftReport;
    try {
      const raw = await invoke<string>("check_project_drift", { name });
      report = JSON.parse(raw) as DriftReport;
    } catch (err) {
      applyDriftCheckFailure(name, err);
      return null;
    }
    applyDriftReport(name, report);
    return report;
  };

  const applyProblemsReport = (name: string, report: ProjectProblemsReport) => {
    if (selectedKeyRef.current !== name) return;
    setProblemsCheckError(null);
    setProblemsReport(report);
  };

  /** The old report may be out of date, so it goes and the failure shows. */
  const applyProblemsCheckFailure = (name: string, err: unknown) => {
    if (selectedKeyRef.current !== name) return;
    setProblemsCheckError(checkErrorText(err));
    setProblemsReport(null);
  };

  // Re-fetch just the problems report for the given project name, so
  // mutations that change what would appear in the banner (adding, removing,
  // or toggling MCP servers) update the UI immediately rather than waiting
  // for the next 15-second polling tick.
  const refreshProblemsReport = async (name: string) => {
    let report: ProjectProblemsReport;
    try {
      const raw = await invoke<string>("check_project_problems", { name });
      report = JSON.parse(raw) as ProjectProblemsReport;
    } catch (err) {
      applyProblemsCheckFailure(name, err);
      return;
    }
    applyProblemsReport(name, report);
  };

  // Clean up any in-progress wizard stub when the component unmounts (e.g. user
  // navigates to a different top-level section via the sidebar).
  useEffect(() => {
    return () => {
      const stub = wizardStubKey.current;
      if (stub) {
        // Fire-and-forget: best-effort deletion on unmount. We cannot await here
        // since React cleanup functions must be synchronous.
        invoke("delete_project", { name: stub }).catch(() => {});
        wizardStubKey.current = null;
      }
    };
  }, []);

  const loadAvailableAgents = async () => {
    try {
      const result: AgentInfo[] = await invoke("list_agents");
      result.sort((a, b) => a.label.localeCompare(b.label));
      setAvailableAgents(result);
    } catch {
      // Agents list may not be available yet
    }
  };

  const loadAvailableSkills = async () => {
    try {
      const result: { name: string; sources: string[]
 }[] = await invoke("get_skills");
      setAvailableSkills(result.map((e) => e.name).sort());
    } catch {
      // Skills may not exist yet
    }
  };

  const loadAvailableMcpServers = async () => {
    try {
      const [result, scopes] = await Promise.all([
        invoke<string[]>("list_mcp_server_configs"),
        invoke<Record<string, string>>("list_mcp_server_scopes"),
      ]);
      setAvailableMcpServers(result.sort());
      setMcpServerScopes(scopes);
    } catch {
      // MCP servers may not exist yet
    }
  };

  const loadAvailableUserAgents = async () => {
    try {
      const result: SubagentEntry[] = await invoke("get_subagents");
      setAvailableUserAgents(result.sort((a, b) => a.name.localeCompare(b.name)));
    } catch {
      // User agents may not exist yet
    }
  };

  const loadAvailableUserCommands = async () => {
    try {
      const result: UserCommandEntry[] = await invoke("get_user_commands");
      setAvailableUserCommands(result.sort((a, b) => a.id.localeCompare(b.id)));
    } catch {
      // Commands may not exist yet
    }
  };

  const loadAvailableHooks = async () => {
    try {
      const result: HookEntry[] = await invoke("get_hooks");
      setAvailableHooks(result.sort((a, b) => a.id.localeCompare(b.id)));
    } catch {
      // Hooks may not exist yet
    }
  };

  const loadAvailableTemplates = async () => {
    try {
      const result: string[] = await invoke("get_instructions");
      setAvailableTemplates(result.sort());
    } catch {
      // Templates may not exist yet
    }
  };

  const loadAvailableRules = async () => {
    try {
      const result: { id: string; name: string }[] = await invoke("get_rules");
      setAvailableRules(result.sort((a, b) => a.name.localeCompare(b.name)));
    } catch {
      // Rules may not exist yet
    }
  };

  const handlePromoteCustomRule = async (idx: number) => {
    if (!project) return;
    const rules = project.custom_rules || [];
    const rule = rules[idx];
    if (!rule) return;
    const displayName = rule.name.trim();
    if (!displayName) return;

    // Slugify: lowercase alnum, hyphens for separators, must start with a letter.
    const base = displayName
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .replace(/^([^a-z])/, "r-$1");
    const fallback = base || "custom-rule";

    // Disambiguate against existing library rules.
    const existingIds = new Set(availableRules.map(r => r.id));
    let machineName = fallback;
    let suffix = 2;
    while (existingIds.has(machineName)) {
      machineName = `${fallback}-${suffix}`;
      suffix++;
    }

    try {
      await invoke("save_rule", {
        machineName,
        name: displayName,
        content: rule.content,
      });
    } catch (err) {
      alert(`Failed to promote rule: ${err}`);
      return;
    }

    const remainingRules = rules.filter((_, i) => i !== idx);
    const existingProjectRules = (project.file_rules || {})["_project"] || [];
    const nextProjectRules = existingProjectRules.includes(machineName)
      ? existingProjectRules
      : [...existingProjectRules, machineName];
    setProject({
      ...project,
      custom_rules: remainingRules,
      file_rules: { ...(project.file_rules || {}), _project: nextProjectRules },
    });
    if (customRuleEditingIdx === idx) {
      setCustomRuleEditingIdx(null);
    } else if (customRuleEditingIdx !== null && customRuleEditingIdx > idx) {
      setCustomRuleEditingIdx(customRuleEditingIdx - 1);
    }
    markDirty(true);
    await loadAvailableRules();
  };

  const loadAvailableProjectTemplates = async () => {
    try {
      const names: string[] = await invoke("get_templates");
      const loaded: ProjectTemplate[] = await Promise.all(
        names.map(async (name) => {
          const raw: string = await invoke("read_template", { name });
          return JSON.parse(raw) as ProjectTemplate;
        })
      );
      setAvailableProjectTemplates(loaded);
    } catch {
      // Project templates may not exist yet
    }
  };

  /** Toggle a template's selection in the wizard's multi-select picker. */
  const toggleProjectTemplateSelection = (tmplName: string) => {
    setSelectedProjectTemplates((prev) =>
      prev.includes(tmplName) ? prev.filter((n) => n !== tmplName) : [...prev, tmplName]
    );
  };

  /**
   * Merge a single template into the open project and switch the modal to a
   * confirmation view summarising what was added. The backend command
   * `apply_templates_to_project` performs all asset merging, deduplication,
   * and project file writing.
   */
  const applyProjectTemplate = async (templateName: string) => {
    if (!project || !templateName) return;

    const before = project;

    try {
      const raw: string = await invoke("apply_templates_to_project", {
        projectName: selectedKey ?? project.name,
        templateNames: [templateName],
      });
      const result: { project: Project; pending_unified: { content: string; rules: string[] }[] } = JSON.parse(raw);

      setProject(result.project);

      // The backend has already merged and persisted every asset, rules
      // included. Only unified instruction content is left for the frontend to
      // write, so it waits for the next save.
      const withContent = result.pending_unified.filter((e) => e.content.trim());
      if (withContent.length > 0) {
        pendingUnifiedInstruction.current = {
          projectKey: selectedKey,
          entries: withContent,
        };
        setDirty(true);
      }

      const addedItems = (prev: string[] = [], next: string[] = []) =>
        next.filter((item) => !prev.includes(item));
      const added = {
        agents: addedItems(before.agents, result.project.agents),
        skills: addedItems(before.skills, result.project.skills),
        mcp_servers: addedItems(before.mcp_servers, result.project.mcp_servers),
        user_agents: addedItems(before.user_agents, result.project.user_agents),
        user_commands: addedItems(before.user_commands, result.project.user_commands),
        hooks: addedItems(before.hooks, result.project.hooks),
        rules: addedItems(
          (before.file_rules ?? {})["_project"],
          (result.project.file_rules ?? {})["_project"]
        ),
      };

      setTemplateApplyResult({
        templateName,
        added,
        saveRequired: withContent.length > 0,
      });
      setError(null);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(`Failed to apply template "${templateName}": ${msg}`);
    }
  };

  /** Load which groups this project belongs to, and all available groups. */
  const loadGroups = async (projectKey: string) => {
    try {
      setLoadingGroups(true);
      // Clear stale data immediately so UI doesn't show previous project's groups.
      setProjectGroupMemberships([]);
      // One damaged group file fails the membership list, and that error is
      // how the user hears about it. The other groups still load.
      const [memberships, available] = await Promise.allSettled([
        invoke<string[]>("groups_for_project", { projectName: projectKey }),
        invoke<string[]>("list_groups"),
      ]);
      if (available.status === "fulfilled") {
        setAllGroups(available.value.sort((a, b) => a.localeCompare(b)));
      }
      if (selectedKeyRef.current !== projectKey) return;
      if (memberships.status === "rejected") throw memberships.reason;
      if (available.status === "rejected") throw available.reason;
      setProjectGroupMemberships(memberships.value);
    } catch (err: any) {
      console.error("Failed to load groups:", err);
      setError(`Failed to load groups: ${err}`);
    } finally {
      if (selectedKeyRef.current === projectKey) setLoadingGroups(false);
    }
  };

  /** Add this project to a group, save the group, then re-sync ALL projects
   *  in the group so every project's peer list is updated. Groups list
   *  members by local_key. */
  const addProjectToGroup = async (groupName: string, projectKey: string): Promise<boolean> => {
    const raw: string = await invoke("read_group", { name: groupName });
    const g = JSON.parse(raw);
    if (g.projects.includes(projectKey)) return false;
    g.projects.push(projectKey);
    g.updated_at = new Date().toISOString();
    await invoke("save_group", { name: groupName, data: JSON.stringify(g), joining: [projectKey] });
    // Sync ALL projects in the group - each one's peer list changes.
    for (const name of g.projects) {
      invoke("sync_project", { name }).catch((e: unknown) => {
        console.warn(`Group sync: could not sync project '${name}':`, e);
      });
    }
    window.dispatchEvent(new CustomEvent("groups-updated"));
    return true;
  };

  useEffect(() => {
    const joined = project?.local_confirmed_groups ?? [];
    const unjoined = projectGroupMemberships.filter((name) => !joined.includes(name));
    if (unjoined.length === 0) {
      setUnjoinedGroupProfiles({});
      return;
    }
    let cancelled = false;
    void Promise.all(
      unjoined.map(async (name) => {
        const raw: string = await invoke("read_group", { name });
        const group = JSON.parse(raw) as { profiles?: string[] };
        return (group.profiles ?? []).map((profile) => [profile, name] as const);
      }),
    )
      .then((pairs) => {
        if (!cancelled) setUnjoinedGroupProfiles(Object.fromEntries(pairs.flat()));
      })
      .catch((err: unknown) => console.warn("Could not read a group's profiles:", err));
    return () => {
      cancelled = true;
    };
  }, [projectGroupMemberships, project?.local_confirmed_groups]);

  /** Show a group change on the project without discarding unsaved edits. */
  const refreshCheckoutDecisions = async (projectKey: string) => {
    if (!dirty && !projectFileDirty) {
      await reloadProject(projectKey);
      return;
    }
    const raw: string = await invoke("read_project", { name: projectKey, includePending: true });
    const fresh = JSON.parse(raw) as Partial<Project>;
    const base = storedContexts.current;
    storedContexts.current = fresh.contexts ?? [];
    setProject((held) => (held ? withCheckoutDecisions(held, fresh, base) : held));
  };

  /** A group change must not read as a failure because its refresh failed. */
  const refreshAfterGroupChange = async (projectKey: string) => {
    try {
      await refreshCheckoutDecisions(projectKey);
    } catch (err) {
      console.warn(`Could not refresh '${projectKey}' after a group change:`, err);
    }
  };

  // A group save changes its members' profiles in a background update, after
  // the save returns. Without this the editor keeps the old profiles and a
  // later save would bring a left group's profiles back (VEL-603).
  useProjectSweepFinished(() => {
    if (isCreating || !selectedKey) return;
    void refreshAfterGroupChange(selectedKey);
  });

  /** A save took the list, so the attaches it holds are saved. A later one is not. */
  const noteContextsSaved = (contexts: string[] | undefined) => {
    const saved = contexts ?? [];
    storedContexts.current = saved;
    const attaches = unsavedAttaches.current;
    if (attaches) {
      unsavedAttaches.current = { ...attaches, slugs: attaches.slugs.filter((slug) => !saved.includes(slug)) };
    }
  };

  /**
   * `contexts` is what storage holds for `projectKey`. Replacing held edits
   * with it discards unsaved attaches, and their click-time confirmation must
   * not stay behind with no list entry.
   */
  const noteContextsLoaded = (projectKey: string, contexts: string[]) => {
    const attaches = unsavedAttaches.current;
    unsavedAttaches.current = null;
    storedContexts.current = contexts;
    if (!attaches) return;
    const lost = attaches.key === projectKey ? attaches.slugs.filter((slug) => !contexts.includes(slug)) : attaches.slugs;
    forgetAttaches(attaches.key, lost);
  };

  const noteUnsavedAttach = (slug: string) => {
    if (!selectedKey) return;
    const held = unsavedAttaches.current;
    const slugs = held?.key === selectedKey ? held.slugs : [];
    unsavedAttaches.current = { key: selectedKey, slugs: [...slugs, slug] };
  };

  const handleAddToGroup = async (groupName: string, projectKey: string) => {
    try {
      if (await addProjectToGroup(groupName, projectKey)) {
        setProjectGroupMemberships((prev) => [...prev, groupName].sort((a, b) => a.localeCompare(b)));
        // The join is on the project, and the Groups tab reads it from there.
        await refreshCheckoutDecisions(projectKey);
      }
    } catch (err: any) {
      setError(`Failed to add to group: ${err}`);
    }
  };

  /** Join a group that already lists this checkout through a shared project id. */
  const handleJoinGroup = async (groupName: string, projectKey: string) => {
    try {
      await invoke("join_group", { groupName, projectName: projectKey });
      await refreshCheckoutDecisions(projectKey);
    } catch (err: any) {
      setError(`Failed to join group: ${err}`);
    }
  };

  /** Remove this project from a group, save, then re-sync ALL remaining projects
   *  (peer lists change) and the removed checkouts (to strip their group block). */
  const handleRemoveFromGroup = async (groupName: string, projectKey: string) => {
    try {
      const raw: string = await invoke("read_group", { name: groupName });
      const g = JSON.parse(raw);
      const before: string[] = g.projects;
      g.projects = membersWithoutProject(before, projectKey, projectSummaries);
      g.updated_at = new Date().toISOString();
      await invoke("save_group", { name: groupName, data: JSON.stringify(g) });
      setProjectGroupMemberships((prev) => prev.filter((n) => n !== groupName));
      // The group's contexts left this project, and a held copy would save them back.
      await refreshAfterGroupChange(projectKey);
      // Every member is a local_key, including the checkouts just removed.
      const toSync = [...before, projectKey];
      for (const name of toSync) {
        invoke("sync_project", { name }).catch((e: unknown) => {
          console.warn(`Group sync: could not sync project '${name}':`, e);
        });
      }
      window.dispatchEvent(new CustomEvent("groups-updated"));
    } catch (err: any) {
      setError(`Failed to remove from group: ${err}`);
    }
  };

  const handleRemoveFromAllGroups = async (projectKey: string) => {
    const projectName = project?.name ?? projectKey;
    const confirmed = await ask(
      `Remove "${projectName}" from all ${projectGroupMemberships.length} group${projectGroupMemberships.length === 1 ? "" : "s"}?`,
      { title: "Remove from All Groups", kind: "warning" }
    );
    if (!confirmed) return;

    // Collect all projects that need to be synced (peers in each group + the removed project)
    const toSync = new Set<string>([projectKey]);
    
    for (const groupName of projectGroupMemberships) {
      try {
        const raw: string = await invoke("read_group", { name: groupName });
        const g = JSON.parse(raw);
        // Every member is synced: the peers' lists change, and the removed
        // checkouts lose their group block.
        for (const member of g.projects as string[]) toSync.add(member);
        g.projects = membersWithoutProject(g.projects, projectKey, projectSummaries);
        g.updated_at = new Date().toISOString();
        await invoke("save_group", { name: groupName, data: JSON.stringify(g) });
      } catch (err: any) {
        console.error(`Failed to remove from group ${groupName}:`, err);
      }
    }
    setProjectGroupMemberships([]);
    await refreshAfterGroupChange(projectKey);
    // Sync all affected projects
    for (const name of toSync) {
      invoke("sync_project", { name }).catch((e: unknown) => {
        console.warn(`Group sync: could not sync project '${name}':`, e);
      });
    }
    window.dispatchEvent(new CustomEvent("groups-updated"));
  };

  // ── Documentation tab helpers ─────────────────────────────────────────────

  /** Add or update a file/dir entry in the docs map. */
  const addDocPath = async (path: string, summary: string): Promise<boolean> => {
    if (!path.trim()) return false;
    const docs = projectDocs.docs ?? {};
    // Use the basename as the key (de-duplicating with a suffix if needed)
    const base = path.split("/").pop() ?? path;
    const key = docs[base] ? `${base}_${Date.now()}` : base;
    return await saveDocs({ ...docs, [key]: { path: path.trim(), summary: summary.trim() } });
  };

  /** Add or update a link entry in the docs map. */
  const addDocLink = async (url: string, label: string): Promise<boolean> => {
    if (!url.trim()) return false;
    const docs = projectDocs.docs ?? {};
    const key = (label.trim() || url.trim().replace(/https?:\/\//, "").split("/")[0]) ?? "link";
    const safeKey = docs[key] ? `${key}_${Date.now()}` : key;
    return await saveDocs({ ...docs, [safeKey]: { path: url.trim(), summary: label.trim() } });
  };

  const setDocPath = (path: string) => changeDocDrafts((d) => ({ path: { ...d.path, path } }));

  const handleBrowseDocPath = async (): Promise<void> => {
    let picked: string | null = null;
    try {
      picked = await invoke<string | null>("open_directory_dialog");
    } catch (err) {
      console.error("open_directory_dialog failed:", err);
    }
    if (picked) setDocPath(picked);
  };

  const handleBrowseDocFile = async (): Promise<void> => {
    let picked: string | null = null;
    try {
      picked = await invoke<string | null>("open_file_dialog");
    } catch (err) {
      console.error("open_file_dialog failed:", err);
    }
    if (picked) setDocPath(picked);
  };

  const handleAddDocPath = async (): Promise<void> => {
    const { path, summary } = docDrafts.path;
    if (await addDocPath(path, summary)) changeDocDrafts(() => ({ path: NO_DRAFTS.path }));
  };

  const handleAddDocLink = async (): Promise<void> => {
    const { url, label } = docDrafts.link;
    if (await addDocLink(url, label)) changeDocDrafts(() => ({ link: NO_DRAFTS.link }));
  };

  /** Remove a doc entry by key. Also deletes the note file if it's a note entry. */
  const removeDocEntry = async (key: string, isNote: boolean): Promise<void> => {
    if (!selectedKey) return;
    const docs = projectDocs.docs ?? {};
    const { [key]: _removed, ...rest } = docs;
    if (!(await saveDocs(rest))) return;
    if (isNote) {
      changeDocDrafts((d) => (d.note?.key === key ? { note: null } : {}));
      try {
        await invoke("delete_doc_note", { name: selectedKey, noteName: key + ".md" });
      } catch {
        // best-effort — file may not exist yet
      }
    }
  };

  /** Load the content of a note file into the editor. */
  const loadDocNote = async (key: string): Promise<void> => {
    if (!selectedKey) return;
    const note = { key, content: "", dirty: false, loading: true };
    // Another note may have been chosen when the text arrives.
    const show = (content: string) =>
      changeDocDrafts((d) => (d.note === note ? { note: { ...note, content, loading: false } } : {}));
    changeDocDrafts(() => ({ note }));
    try {
      show(await invoke<string>("read_doc_note", { name: selectedKey, noteName: key + ".md" }));
    } catch (err) {
      console.error("Failed to load doc note:", err);
      show("");
    }
  };

  /** Save the current note editor content to disk. */
  const saveDocNote = async (): Promise<void> => {
    const { note } = docDrafts;
    if (!selectedKey || !note) return;
    changeDocDrafts(() => ({ noteSaving: true }));
    try {
      await invoke("save_doc_note", { name: selectedKey, noteName: note.key + ".md", content: note.content });
      // Text typed during the save is not saved yet.
      changeDocDrafts((d) => (d.note === note ? { note: { ...note, dirty: false } } : {}));
    } catch (err) {
      console.error("Failed to save doc note:", err);
    } finally {
      changeDocDrafts(() => ({ noteSaving: false }));
    }
  };

  /** Create a new note: adds an index entry to docs.json, then opens the editor. */
  const createDocNote = async (noteName: string): Promise<void> => {
    if (!noteName.trim() || !selectedKey) return;
    // Sanitise: lowercase, spaces → hyphens, strip non-alphanumeric except hyphens
    const slug = noteName
      .trim()
      .toLowerCase()
      .replace(/\s+/g, "-")
      .replace(/[^a-z0-9-]/g, "");
    if (!slug) return;
    const docs = projectDocs.docs ?? {};
    if (docs[slug]) {
      // Already exists — just select it
      await loadDocNote(slug);
      return;
    }
    const saved = await saveDocs({
      ...docs,
      [slug]: { path: `.automatic/docs/${slug}.md`, summary: noteName.trim() },
    });
    if (!saved) return;
    changeDocDrafts(() => ({
      note: { key: slug, content: "", dirty: false, loading: false },
      newNote: NO_DRAFTS.newNote,
    }));
  };

  // ── End documentation tab helpers ────────────────────────────────────────

  // Remove a recommendation from all local state arrays and notify the global
  // Recommendations view to re-fetch. Call this after any dismiss or action so
  // the rollup counts (badge, Recommendations tab) stay accurate.
  const removeRecommendation = (id: number) => {
    setRecommendations((prev) => prev.filter((r) => r.id !== id));
    setAiSkillsSuggestions((prev) => prev.filter((r) => r.id !== id));
    setAiMcpSuggestions((prev) => prev.filter((r) => r.id !== id));
    window.dispatchEvent(new CustomEvent("recommendations-updated"));
  };

  const loadRecommendations = async (projectKey: string) => {
    try {
      const [recs, skillRecs, mcpRecs] = await Promise.all([
        invoke<ProjectRecommendation[]>("evaluate_project_recommendations", { project: projectKey }),
        invoke<ProjectRecommendation[]>("list_recommendations_by_source", { project: projectKey, source: "automatic-ai-skills" }),
        invoke<ProjectRecommendation[]>("list_recommendations_by_source", { project: projectKey, source: "automatic-ai-mcp" }),
      ]);
      if (selectedKeyRef.current !== projectKey) return;
      setRecommendations(recs);
      setAiSkillsSuggestions(skillRecs);
      setAiMcpSuggestions(mcpRecs);
      // Fetch the last AI run timestamp (non-blocking, best-effort).
      invoke<string | null>("get_ai_recommendations_timestamp", { project: projectKey })
        .then((ts) => {
          if (selectedKeyRef.current === projectKey) setAiRecsLastRunAt(ts ?? null);
        })
        .catch(() => {});
      // Notify the global Recommendations view so it re-fetches from the DB.
      window.dispatchEvent(new CustomEvent("recommendations-updated"));
    } catch (err: any) {
      if (selectedKeyRef.current !== projectKey) return;
      console.error("Failed to evaluate recommendations:", err);
      // Non-fatal — clear so stale data isn't shown
      setRecommendations([]);
      setAiSkillsSuggestions([]);
      setAiMcpSuggestions([]);
    }
  };

  const handleUpdateAiRecommendations = async () => {
    if (!selectedKey || aiRecsLoading) return;
    const projectLabel = project?.name ?? selectedKey;
    setAiRecsLoading(true);
    const entryId = log(`Analysing recommendations for "${projectLabel}"…`, "running", activeAgentLabel);
    try {
      const result = await invoke<{ recommendations: ProjectRecommendation[]; last_run_at: string }>(
        "ai_generate_project_recommendations",
        { project: selectedKey, force: true },
      );
      setRecommendations(result.recommendations);
      setAiRecsLastRunAt(result.last_run_at);
      window.dispatchEvent(new CustomEvent("recommendations-updated"));
      update(entryId, `Recommendations updated for "${projectLabel}"`, "success");
    } catch (err: any) {
      console.error("Failed to generate AI recommendations:", err);
      update(entryId, `Recommendation analysis failed: ${err}`, "error");
    } finally {
      setAiRecsLoading(false);
    }
  };

  const handleSuggestSkills = async () => {
    if (!selectedKey || aiSkillsLoading) return;
    const projectLabel = project?.name ?? selectedKey;
    setAiSkillsLoading(true);
    const entryId = log(`Suggesting skills for "${projectLabel}"…`, "running", activeAgentLabel);
    try {
      const recs = await invoke<ProjectRecommendation[]>("ai_suggest_skills", { project: selectedKey });
      const skillRecs = recs.filter((r) => r.source === "automatic-ai-skills" && r.status === "pending");
      setAiSkillsSuggestions(skillRecs);
      window.dispatchEvent(new CustomEvent("recommendations-updated"));
      update(entryId, `Skills suggestions ready for "${projectLabel}"`, "success");
    } catch (err: any) {
      console.error("Failed to suggest skills:", err);
      update(entryId, `Skills suggestion failed: ${err}`, "error");
    } finally {
      setAiSkillsLoading(false);
    }
  };

  const handleSuggestMcpServers = async () => {
    if (!selectedKey || aiMcpLoading) return;
    const projectLabel = project?.name ?? selectedKey;
    setAiMcpLoading(true);
    const entryId = log(`Suggesting MCP servers for "${projectLabel}"…`, "running", activeAgentLabel);
    try {
      const recs = await invoke<ProjectRecommendation[]>("ai_suggest_mcp_servers", { project: selectedKey });
      const mcpRecs = recs.filter((r) => r.source === "automatic-ai-mcp" && r.status === "pending");
      setAiMcpSuggestions(mcpRecs);
      window.dispatchEvent(new CustomEvent("recommendations-updated"));
      update(entryId, `MCP server suggestions ready for "${projectLabel}"`, "success");
    } catch (err: any) {
      console.error("Failed to suggest MCP servers:", err);
      update(entryId, `MCP server suggestion failed: ${err}`, "error");
    } finally {
      setAiMcpLoading(false);
    }
  };

  // Re-evaluate recommendations whenever any project mutation occurs.
  // Callers signal a change by calling notifyProjectUpdated() — no need to
  // wire loadRecommendations into every individual save handler.
  useEffect(() => {
    if (projectVersion === 0 || !selectedKey) return;
    loadRecommendations(selectedKey);
    loadActivity(selectedKey);
  }, [projectVersion]); // eslint-disable-line react-hooks/exhaustive-deps

  const loadActivityPage = async (projectKey: string, page: number) => {
    try {
      setLoadingActivityPage(true);
      const offset = page * ACTIVITY_PAGE_SIZE;
      const [raw, count] = await Promise.all([
        invoke<string>("get_project_activity_paged", {
          project: projectKey,
          limit: ACTIVITY_PAGE_SIZE,
          offset,
        }),
        invoke<number>("get_project_activity_count", { project: projectKey }),
      ]);
      setActivityPageEntries(JSON.parse(raw) as ActivityEntry[]);
      setActivityTotalCount(count);
      setActivityPage(page);
    } catch (err: any) {
      console.error("Failed to load activity page:", err);
    } finally {
      setLoadingActivityPage(false);
    }
  };

  /** Loads the instruction files. A reply that comes once `isWanted` is false changes nothing. */
  const loadProjectFiles = async (name: string, isWanted: () => boolean = () => true) => {
    try {
      const raw: string = await invoke("get_project_file_info", { name });
      if (!isWanted()) return;
      const files: ProjectFileInfo[] = JSON.parse(raw);
      setProjectFiles(files);
      // Auto-select first file if none selected or previous one isn't available
      if (files.length > 0) {
        const currentValid = activeProjectFile && files.some(f => f.filename === activeProjectFile);
        const filename = currentValid ? activeProjectFile! : files[0].filename;
        setActiveProjectFile(filename);
        await loadProjectFileContent(name, filename, isWanted);
      } else {
        setActiveProjectFile(null);
        setProjectFileContent("");
        setProjectFileEditing(false);
        setProjectFileDirty(false);
      }
    } catch {
      if (!isWanted()) return;
      setProjectFiles([]);
      setActiveProjectFile(null);
      setProjectFileContent("");
    }
  };

  const loadProjectFileContent = async (projectKey: string, filename: string, isWanted: () => boolean = () => true) => {
    try {
      const content: string = await invoke("read_project_file", { name: projectKey, filename });
      if (!isWanted()) return;
      setProjectFileContent(content);
      setProjectFileEditing(false);
      setProjectFileDirty(false);
    } catch {
      if (!isWanted()) return;
      setProjectFileContent("");
      setProjectFileEditing(false);
      setProjectFileDirty(false);
    }
  };

  const handleSaveProjectFile = async () => {
    if (!selectedKey || !activeProjectFile || !project) return;
    if (readOnly) {
      // A read-only project's files are never written: drop the edit.
      setReadOnlyNotice(true);
      await loadProjectFileContent(selectedKey, activeProjectFile);
      return;
    }
    setProjectFileSaving(true);
    try {
      // Flush the in-memory project config (including file_rules) to disk first,
      // so save_project_file on the backend reads up-to-date rule assignments.
      // This also handles the case where rules were toggled on a not-yet-existing file.
      const toSave = { ...project, updated_at: new Date().toISOString() };
      await saveProject(selectedKey, JSON.stringify(toSave, null, 2));
      noteContextsSaved(toSave.contexts);
      setDirty(false);

      await invoke("save_project_file", {
        name: selectedKey,
        filename: activeProjectFile,
        content: projectFileContent,
      });
      setProjectFileDirty(false);

      // Reload file list so the "exists" flag updates for newly created files
      await loadProjectFiles(selectedKey);
      notifyProjectUpdated();
    } catch (err: any) {
      setError(`Failed to save project file: ${err}`);
    } finally {
      setProjectFileSaving(false);
    }
  };

  const handleApplyTemplate = async (templateName: string) => {
    try {
      const content: string = await invoke("read_instruction", { name: templateName });
      setProjectFileContent(content);
      setProjectFileDirty(true);
      setProjectFileEditing(true);
      setShowTemplatePicker(false);
    } catch (err: any) {
      setError(`Failed to load template: ${err}`);
    }
  };

  const handleGenerateInstruction = async () => {
    if (!selectedKey || !activeProjectFile) return;
    setProjectFileGenerating(true);
    // Resolve a human-readable label: use the agent name(s) rather than the
    // internal "_unified" virtual filename.
    const fileInfo = projectFiles.find((f) => f.filename === activeProjectFile);
    const displayLabel =
      activeProjectFile === "_unified"
        ? (fileInfo?.agents?.join(" & ") ?? "shared instruction file")
        : activeProjectFile;
    const entryId = log(`Generating instruction file for ${displayLabel}…`, "running", activeAgentLabel);
    try {
      const generated: string = await invoke("ai_generate_instruction", {
        name: selectedKey,
        filename: activeProjectFile,
      });
      setProjectFileContent(generated);
      setProjectFileEditing(true);
      setProjectFileDirty(true);
      update(entryId, `Instruction file for ${displayLabel} generated — review and save`, "success");
    } catch (err: any) {
      update(entryId, `Instruction generation failed: ${err}`, "error");
    } finally {
      setProjectFileGenerating(false);
    }
  };

  const handleUpdateInstruction = async () => {
    if (!selectedKey || !activeProjectFile) return;
    if (!projectFileContent.trim()) return;
    setProjectFileUpdating(true);
    const fileInfo = projectFiles.find((f) => f.filename === activeProjectFile);
    const displayLabel =
      activeProjectFile === "_unified"
        ? (fileInfo?.agents?.join(" & ") ?? "shared instruction file")
        : activeProjectFile;
    const entryId = log(`Updating instruction file for ${displayLabel}…`, "running", activeAgentLabel);
    try {
      const updated: string = await invoke("ai_update_instruction", {
        name: selectedKey,
        filename: activeProjectFile,
        currentContent: projectFileContent,
      });
      setProjectFileContent(updated);
      setProjectFileEditing(true);
      setProjectFileDirty(true);
      update(entryId, `Instruction file for ${displayLabel} updated — review and save`, "success");
    } catch (err: any) {
      update(entryId, `Instruction update failed: ${err}`, "error");
    } finally {
      setProjectFileUpdating(false);
    }
  };

  const selectProject = async (projectKey: string) => {
    // If the wizard is open, cancel it (cleans up any saved stub) before loading the selected project.
    if (isCreating) {
      await cancelCreate();
    }
    const selection = ++selectionSeq.current;
    const isCurrent = () => selectionSeq.current === selection;
    releaseRead.current?.();
    const endRead = integrationRead(projectKey);
    // After a change to the integrations, no save may land between this read and the unlock.
    const release = endRead ? await takeSaveTurn(projectSaveKey(projectKey)) : null;
    if (!isCurrent()) {
      release?.();
      return;
    }
    releaseRead.current = release;
    setReadFailure(null);
    try {
      // The edits made before the user left this project are in what is read.
      await leaveSaves.current.get(projectKey);
      if (!isCurrent()) return;
      // Fetch both the stored state and the autodetected state in parallel so
      // we can tell whether detection found anything new that hasn't been saved.
      const [rawDetected, rawStored] = await Promise.all([
        invoke<string>("autodetect_project_dependencies", { name: projectKey }),
        invoke<string>("read_project", { name: projectKey, includePending: true }),
      ]);
      if (!isCurrent() || integrationsChanging(projectKey)) return;
      const parsed = JSON.parse(rawDetected);
      const stored = JSON.parse(rawStored);
      if (stored.local_key && stored.local_key !== projectKey) {
        // Opened by name, before the project had a key. From here on its key is its address.
        setSelectedKey(stored.local_key);
        void reloadProjects();
        return;
      }

      // Use stored config as the source of truth so that intentional user
      // removals (e.g. de-selecting an agent) are preserved. Autodetected
      // items are only merged in when they are genuinely new — i.e. present
      // in the detected result but absent from the stored config — never
      // added back once the user has removed them.
      const storedAgents: string[] = stored.agents || [];
      const storedSkills: string[] = stored.skills || [];
      const storedCustomSkills: CustomSkill[] = stored.custom_skills || [];
      const storedMcp: string[] = stored.mcp_servers || [];

      const detectedAgents: string[] = parsed.agents || [];
      const detectedSkills: string[] = parsed.skills || [];
      const detectedCustomSkills: CustomSkill[] = parsed.custom_skills || [];
      const detectedMcp: string[] = parsed.mcp_servers || [];

      // New items found by autodetect that aren't yet in the stored config.
      // A read-only project is shown exactly as stored: merging would make
      // it dirty, and it cannot be saved.
      const mergeDetected = stored.local_read_only !== true && typeof stored.read_only_owner !== "string";
      const newAgents = mergeDetected ? detectedAgents.filter((a) => !storedAgents.includes(a)) : [];
      const newSkills = mergeDetected ? detectedSkills.filter((s) => !storedSkills.includes(s)) : [];
      const storedCustomSkillNames = new Set(storedCustomSkills.map((s) => s.name));
      const newCustomSkills = mergeDetected
        ? detectedCustomSkills.filter((s) => !storedCustomSkillNames.has(s.name))
        : [];
      const newMcp = mergeDetected ? detectedMcp.filter((m) => !storedMcp.includes(m)) : [];

      const detectedDiffers =
        newAgents.length > 0 ||
        newSkills.length > 0 ||
        newCustomSkills.length > 0 ||
        newMcp.length > 0;

      // Normalize: ensure all fields exist with defaults for older projects.
      // Start from stored data and append any newly-detected items.
      const data: Project = {
        name: stored.name || projectKey,
        description: stored.description || "",
        directory: stored.directory || "",
        skills: [...storedSkills, ...newSkills],
        mcp_servers: [...storedMcp, ...newMcp],
        disabled_mcp_servers: stored.disabled_mcp_servers || [],
        providers: stored.providers || [],
        agents: [...storedAgents, ...newAgents],
        created_at: stored.created_at || new Date().toISOString(),
        updated_at: stored.updated_at || new Date().toISOString(),
        file_rules: stored.file_rules || {},
        instruction_mode: stored.instruction_mode || "per-agent",
        agent_options: stored.agent_options,
        custom_rules: stored.custom_rules || [],
        tools: stored.tools || [],
        custom_agents: stored.custom_agents || [],
        user_agents: stored.user_agents || [],
        custom_commands: stored.custom_commands || [],
        user_commands: stored.user_commands || [],
        hooks: stored.hooks || [],
        profiles: stored.profiles || [],
        profile_contributions: stored.profile_contributions || {},
        integrations: stored.integrations || [],
        integration_contributions: stored.integration_contributions || {},
        local_confirmed_integrations: stored.local_confirmed_integrations || [],
        local_ignored_integrations: stored.local_ignored_integrations || [],
        local_integration_accounts: stored.local_integration_accounts || {},
        pending_integrations: stored.pending_integrations || [],
        contexts: stored.contexts || [],
        group_context_contributions: stored.group_context_contributions || {},
        group_profile_contributions: stored.group_profile_contributions || {},
        custom_skills: [...storedCustomSkills, ...newCustomSkills],
        mode: stored.mode === 'silent' ? 'silent' : 'normal',
        manage_gitignore: stored.manage_gitignore === true,
        read_only: stored.read_only === true,
        local_read_only: stored.local_read_only === true,
        local_archived: stored.local_archived === true,
        id: stored.id,
        local_key: stored.local_key,
        local_ignored_profiles: stored.local_ignored_profiles || [],
        local_confirmed_groups: stored.local_confirmed_groups || [],
        pending_profiles: stored.pending_profiles || [],
        local_ignored_contexts: stored.local_ignored_contexts || [],
        pending_contexts: stored.pending_contexts || [],
        local_confirmed_project_servers_id: stored.local_confirmed_project_servers_id,
        local_ignored_project_servers_id: stored.local_ignored_project_servers_id,
        pending_project_mcp_servers: stored.pending_project_mcp_servers || [],
        local_awaiting_confirmation: stored.local_awaiting_confirmation === true,
        read_only_owner: typeof stored.read_only_owner === "string" ? stored.read_only_owner : undefined,
        directory_missing: stored.directory_missing === true,
      };

      noteContextsLoaded(projectKey, data.contexts ?? []);
      setSelectedKey(projectKey);
      writeSelectedProject(projectKey);
      hold({ key: projectKey, project: data, dirty: detectedDiffers });
      setProjectDetailsMap((prev) => new Map(prev).set(projectKey, data));
      setIsCreating(false);
      setError(null);
      // Load project files for this project
      if (data.directory && data.agents.length > 0) {
        await loadProjectFiles(projectKey, isCurrent);
        if (!isCurrent()) return;
      } else {
        setProjectFiles([]);
        setActiveProjectFile(null);
        setProjectFileContent("");
        setProjectFileEditing(false);
        setProjectFileDirty(false);
      }
      // Reset activity tab pagination for the newly selected project
      setActivityPage(0);
      setActivityPageEntries([]);
      setActivityTotalCount(0);
      // Reset the tool sub-tab so a stale selection from a previous project isn't shown.
      // Do NOT clear toolEntries here. The registry is global, not per-project, and the
      // selectedKey effect above has already started reloading it. Clearing here can win
      // the race against that load and wipe the top-level tool tabs (e.g. Build).
      setToolTab(null);
      if (endRead && savesWaiting(projectSaveKey(projectKey))) {
        // A save has queued up behind this read, which does not show it. Let it land and read again.
        void selectProject(projectKey);
        return;
      }
      endRead?.();
      // The rest does not hold the project locked, and one slow load does not hold up the others.
      void loadMemories(projectKey);
      void loadGroups(projectKey);
      void loadActivity(projectKey);
      void loadRecommendations(projectKey);
      void loadDocs(projectKey);
    } catch (err: any) {
      if (!isCurrent()) return;
      if (endRead) endRead(String(err));
      else {
        hold({ key: projectKey, project: null, dirty: false });
        setReadFailure({ key: projectKey, error: String(err) });
      }
    } finally {
      release?.();
    }
  };

  const updateField = <K extends keyof Project>(
    key: K,
    value: Project[K]
  ) => {
    if (!project) return;
    setProject({ ...project, [key]: value });
    markDirty(true);
  };

  // Reload project state from disk and refresh all dependent UI.
  // Always re-affirms selectedKey so that any async state race between
  // isCreating=false and the reload completing cannot drop back to the overview.
  // Read-only mode changes outside the normal save: it is stored on this
  // machine only, and a read-only project is never saved.
  const handleReadOnlyChange = async (next: boolean) => {
    if (!selectedKey) return;
    try {
      await invoke("set_project_read_only", { name: selectedKey, readOnly: next });
    } catch (err: unknown) {
      setError(`Could not change read-only mode: ${err instanceof Error ? err.message : String(err)}`);
    }
    // Reload either way: turning it off can succeed and still report that
    // the folder's files could not be updated.
    await reloadProject(selectedKey);
    window.dispatchEvent(new CustomEvent("project-updated", { detail: { local_key: selectedKey } }));
  };

  // Archiving changes outside the normal save: it is stored on this machine
  // only, and nothing in the project folder changes.
  const handleArchivedChange = async (next: boolean) => {
    if (!selectedKey) return;
    setArchiveBusy(true);
    let missing: string[] = [];
    try {
      const reply = await invoke<ArchiveChange>("set_project_archived", { name: selectedKey, archived: next });
      missing = reply.missing;
      // The flag changed. Only the follow-up refresh of the folder failed.
      if (reply.refresh_error) setError(reply.refresh_error);
    } catch (err: unknown) {
      setError(`Could not ${next ? "archive" : "unarchive"} the project: ${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setArchiveBusy(false);
    }
    await afterArchivedChange(selectedKey, missing);
  };

  /** Show the new archive state here, in the lists and in the sidebar. */
  const afterArchivedChange = async (projectKey: string, missing: string[]) => {
    setMissingAfterUnarchive(missing);
    await reloadProject(projectKey);
    window.dispatchEvent(new CustomEvent("project-updated", { detail: { local_key: projectKey } }));
  };

  const reloadProject = async (projectKey: string) => {
    const selection = selectionSeq.current;
    try {
      const raw: string = await invoke("read_project", { name: projectKey, includePending: true });
      if (selectionSeq.current !== selection) return;
      const parsed = JSON.parse(raw);
      const data: Project = {
        name: parsed.name || projectKey,
        description: parsed.description || "",
        directory: parsed.directory || "",
        skills: parsed.skills || [],
        mcp_servers: parsed.mcp_servers || [],
        disabled_mcp_servers: parsed.disabled_mcp_servers || [],
        providers: parsed.providers || [],
        agents: parsed.agents || [],
        created_at: parsed.created_at || new Date().toISOString(),
        updated_at: parsed.updated_at || new Date().toISOString(),
        file_rules: parsed.file_rules || {},
        instruction_mode: parsed.instruction_mode || "per-agent",
        agent_options: parsed.agent_options,
        custom_rules: parsed.custom_rules || [],
        custom_agents: parsed.custom_agents || [],
        user_agents: parsed.user_agents || [],
        custom_commands: parsed.custom_commands || [],
        user_commands: parsed.user_commands || [],
        hooks: parsed.hooks || [],
        profiles: parsed.profiles || [],
        profile_contributions: parsed.profile_contributions || {},
        integrations: parsed.integrations || [],
        integration_contributions: parsed.integration_contributions || {},
        local_confirmed_integrations: parsed.local_confirmed_integrations || [],
        local_ignored_integrations: parsed.local_ignored_integrations || [],
        local_integration_accounts: parsed.local_integration_accounts || {},
        pending_integrations: parsed.pending_integrations || [],
        contexts: parsed.contexts || [],
        group_context_contributions: parsed.group_context_contributions || {},
        group_profile_contributions: parsed.group_profile_contributions || {},
        custom_skills: parsed.custom_skills || [],
        tools: parsed.tools || [],
        instructions_index_mode: parsed.instructions_index_mode || false,
        rules_folder: typeof parsed.rules_folder === "boolean" ? parsed.rules_folder : undefined,
        mode: parsed.mode === 'silent' ? 'silent' : 'normal',
        manage_gitignore: parsed.manage_gitignore === true,
        read_only: parsed.read_only === true,
        local_read_only: parsed.local_read_only === true,
        local_archived: parsed.local_archived === true,
        id: parsed.id,
        local_key: parsed.local_key,
        local_ignored_profiles: parsed.local_ignored_profiles || [],
        local_confirmed_groups: parsed.local_confirmed_groups || [],
        pending_profiles: parsed.pending_profiles || [],
        local_ignored_contexts: parsed.local_ignored_contexts || [],
        pending_contexts: parsed.pending_contexts || [],
        local_confirmed_project_servers_id: parsed.local_confirmed_project_servers_id,
        local_ignored_project_servers_id: parsed.local_ignored_project_servers_id,
        pending_project_mcp_servers: parsed.pending_project_mcp_servers || [],
        local_awaiting_confirmation: parsed.local_awaiting_confirmation === true,
        local_writable_folders: parsed.local_writable_folders || [],
        local_writable_folders_notice_hidden: parsed.local_writable_folders_notice_hidden === true,
        local_auto_commit: typeof parsed.local_auto_commit === "boolean" ? parsed.local_auto_commit : null,
        read_only_owner: typeof parsed.read_only_owner === "string" ? parsed.read_only_owner : undefined,
        directory_missing: parsed.directory_missing === true,
      };
      setSelectedKey(projectKey);
      setIsCreating(false);
      hold({ key: projectKey, project: data, dirty: false });
      noteContextsLoaded(projectKey, data.contexts ?? []);
      // Keep the overview card in sync whenever a project is reloaded from disk.
      setProjectDetailsMap((prev) => new Map(prev).set(projectKey, data));

      await loadAvailableSkills();
      await loadAvailableMcpServers();
      await loadMemories(projectKey);
      await loadGroups(projectKey);
      await loadActivity(projectKey);
      await loadDocs(projectKey);
      notifyProjectUpdated();
      // Reset activity tab pagination on project reload
      setActivityPage(0);
      setActivityPageEntries([]);
      setActivityTotalCount(0);

      if (data.directory && data.agents.length > 0) {
        await loadProjectFiles(projectKey);
      } else {
        setProjectFiles([]);
        setActiveProjectFile(null);
        setProjectFileContent("");
        setProjectFileEditing(false);
        setProjectFileDirty(false);
      }
    } catch (err: any) {
      setError(`Failed to reload project: ${err}`);
    }
  };

  /**
   * Link a project the wizard just created to the groups and profiles chosen
   * in steps 3 and 4. Both need a saved project, so this runs after the final
   * save. A failure leaves the project in place and is reported by name,
   * and the remaining links are still attempted.
   */
  const applyWizardLinks = async (projectKey: string, groups: string[], profiles: string[]) => {
    const failures: string[] = [];
    for (const group of groups) {
      try {
        await addProjectToGroup(group, projectKey);
      } catch (err: unknown) {
        failures.push(`group "${group}": ${err}`);
      }
    }
    for (const profile of profiles) {
      try {
        await invoke("attach_profile_to_project", { projectName: projectKey, profileName: profile });
      } catch (err: unknown) {
        failures.push(`profile "${profile}": ${err}`);
      }
    }
    if (failures.length > 0) {
      setError(`The project was created, but some choices could not be applied. ${failures.join("; ")}`);
    }
  };

  const handleSave = async () => {
    if (!project) return;
    const folderName = project.directory
      ? project.directory.split("/").filter(Boolean).pop() ?? ""
      : "";
    // The wizard saves over the stub from step 1, addressed by its key: the
    // name may be shared with another project. Without a stub, the save
    // creates the project and the backend gives it a key. An existing
    // project is addressed by its local_key and keeps its name.
    const displayName = isCreating
      ? (newName.trim() || folderName)
      : project.name;
    const stubKey = isCreating ? wizardStubKey.current : null;
    const identifier = isCreating ? (stubKey ?? displayName) : selectedKey;
    if (!identifier || !displayName) return;
    try {
      setSyncStatus("syncing");

      // In the wizard (isCreating), selectedProjectTemplates represents the final
      // template choices from step 3. Merge them into the project snapshot here so
      // the save is atomic — no React state-update timing issues.
      let effectiveProject = project;
      if (isCreating && selectedProjectTemplates.length > 0) {
        const wizardTemplates = availableProjectTemplates.filter((t) =>
          selectedProjectTemplates.includes(t.name)
        );
        let mergedAgents = [...project.agents];
        let mergedSkills = [...project.skills];
        let mergedMcpServers = [...project.mcp_servers];
        let mergedProviders = [...project.providers];
        let anyUnified = false;
        const wizardPending: { content: string; rules: string[] }[] = [];

        for (const tmpl of wizardTemplates) {
          mergedAgents = [...new Set([...mergedAgents, ...tmpl.agents])];
          mergedSkills = [...new Set([...mergedSkills, ...tmpl.skills])];
          mergedMcpServers = [...new Set([...mergedMcpServers, ...tmpl.mcp_servers])];
          mergedProviders = [...new Set([...mergedProviders, ...tmpl.providers])];
          const hasContent = !!(tmpl.unified_instruction && tmpl.unified_instruction.trim());
          const hasRules = (tmpl.unified_rules || []).length > 0;
          // Collect pending entry for rules and/or content, but only switch to
          // unified mode when there is actual instruction content — rules alone
          // can be applied in per-agent mode without overwriting existing files.
          if (hasContent || hasRules) {
            wizardPending.push({ content: tmpl.unified_instruction || "", rules: tmpl.unified_rules || [] });
          }
          if (hasContent) {
            anyUnified = true;
          }
        }
        effectiveProject = {
          ...project,
          agents: mergedAgents,
          skills: mergedSkills,
          mcp_servers: mergedMcpServers,
          providers: mergedProviders,
          ...(anyUnified ? { instruction_mode: "unified" } : {}),
        };
        if (wizardPending.length > 0) {
          // Merge with any previously stashed pending entries (e.g. from startCreate)
          pendingUnifiedInstruction.current = {
            projectKey: null,
            entries: [
              ...(pendingUnifiedInstruction.current?.entries ?? []),
              ...wizardPending,
            ],
          };
        }
      }

      const toSave = { ...effectiveProject, name: displayName, updated_at: new Date().toISOString() };
      // Tag new projects with the current user for future team/cloud sync
      if (isCreating && userId && !toSave.created_by) {
        toSave.created_by = userId;
      }
      // save_project writes the project config AND syncs all agent configs
      // (skills, MCP servers) in one atomic backend call.
      // Returns the saved project's local_key (its name while it has none).
      const savedKey = await saveProject<string | undefined>(
        identifier,
        JSON.stringify(toSave, null, 2),
        isCreating && stubKey === null,
      );
      // From here on the project exists, so address it by its key.
      const name = isCreating ? (savedKey || identifier) : identifier;
      setSelectedKey(name);
      writeSelectedProject(name);
      if (isCreating) {
        trackProjectCreated(displayName);
        // Clear the stub reference so the unmount cleanup does not delete the
        // project we just successfully saved.
        wizardStubKey.current = null;
        resetWizardChoices();
        // The new project stays on screen until it is read under its key.
        hold({ key: name, project: { ...toSave, local_key: savedKey }, dirty: false });
        setIsCreating(false);
        setProjectTab("summary");
        setProjectGroup("summary");
        await reloadProjects();
        window.dispatchEvent(new CustomEvent("project-added", { detail: { name: displayName, local_key: name } }));
      } else {
        trackProjectUpdated(displayName, {
          agent_count: toSave.agents.length,
          skill_count: toSave.skills.length,
          mcp_count: (toSave.mcp_servers ?? []).length,
        });
        // Keep the overview card in sync with what was just persisted.
        setProjectDetailsMap((prev) => new Map(prev).set(name, toSave));
      }
      setError(null);

      // The backend saves an archived project without syncing it.
      const synced = toSave.directory && toSave.agents.length > 0 && !archived;
      setSyncStatus(synced ? "Saved & synced" : "Saved");
      if (synced) {
        markSynced(name);
      }

      // Write any pending unified instruction content from one or more template applies.
      // Multiple entries are concatenated with a separator; rules are unioned across all.
      // A stash owned by a different project is left alone — it belongs to whoever
      // saves that project next, not to this save.
      const pending = pendingUnifiedInstruction.current;
      const pendingIsOurs =
        pending !== null && (pending.projectKey === null || pending.projectKey === name);
      if (pending !== null && pendingIsOurs && pending.entries.length > 0 && toSave.directory && toSave.agents.length > 0) {
        pendingUnifiedInstruction.current = null;
        const mergedRules = [...new Set(pending.entries.flatMap((e) => e.rules))];
        const mergedContent = pending.entries
          .map((e) => e.content)
          .filter(Boolean)
          .join("\n\n---\n\n");
        // Rules reaching here come from the create wizard, which merges templates
        // against a project that does not exist on disk yet. Applies to an existing
        // project are already persisted by `apply_templates_to_project`, so this
        // union is a no-op for them. `_project` is the key the Rules tab reads and
        // writes, so rules stored there survive later toggles from the Rules UI.
        if (mergedRules.length > 0) {
          // A template can still list a rule that was deleted from the library.
          // Attaching it would add a rule that sync skips and the user cannot open.
          const libraryRules: { id: string }[] = await invoke("get_rules");
          const libraryRuleIds = new Set(libraryRules.map((r) => r.id));
          const attachableRules = mergedRules.filter((r) => libraryRuleIds.has(r));
          const latestRaw: string = await invoke("read_project", { name, includePending: true });
          const latestProj = JSON.parse(latestRaw);
          const existingProjectRules: string[] = (latestProj.file_rules || {})["_project"] || [];
          const combinedRules = [...new Set([...existingProjectRules, ...attachableRules])];
          const withRules = {
            ...latestProj,
            file_rules: { ...(latestProj.file_rules || {}), _project: combinedRules },
          };
          await saveProject(name, JSON.stringify(withRules, null, 2));
        }
        if (mergedContent.trim()) {
          await invoke("save_project_file", {
            name,
            filename: "_unified",
            content: mergedContent,
          });
        }
      }

      if (isCreating) {
        // The backend gives group-provided profiles to the project when it joins the group.
        const fromGroups = profilesProvidedByGroups(wizardGroups, wizardGroupProfiles);
        await applyWizardLinks(name, wizardGroups, wizardProfiles.filter((p) => !(p in fromGroups)));
      }

      // Reload UI state from disk (picks up autodetected changes)
      await reloadProject(name);

      setTimeout(() => setSyncStatus(null), 4000);
    } catch (err: any) {
      setSyncStatus(null);
      setError(`Failed to save project: ${err}`);
    }
  };

  /** Remove a project. `name` is its local_key; `displayName` is shown to the user. */
  const handleRemove = async (name: string, displayName: string, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    const confirmed = await ask(`Remove project "${dialogName(displayName)}" from Automatic?\n\n(This only removes the project from this app. Your actual project files will NOT be deleted.)`, { title: "Remove Project", kind: "warning" });
    if (!confirmed) return;
    try {
      await invoke("delete_project", { name });
      trackProjectDeleted(displayName);
      if (selectedKey === name) {
        setSelectedKey(null);
        clearSelectedProject();
        setProject(null);
        setDirty(false);
      }
      await reloadProjects();
      window.dispatchEvent(new CustomEvent("project-removed", { detail: { name: displayName, local_key: name } }));
      setError(null);
    } catch (err: any) {
      setError(`Failed to remove project: ${err}`);
    }
  };

  const startCreate = async (opts?: { fromTemplates?: ProjectTemplate[]; inGroup?: string }) => {
    setSelectedKey(null);
    clearSelectedProject();
    if (!opts?.fromTemplates?.length) setWizardSourceTemplates([]);
    // Pre-populate agents and agent options from settings defaults
    let defaultAgents: string[] = [];
    let defaultAgentOptions: Record<string, AgentOptions> = {};
    try {
      const raw: any = await invoke("read_settings");
      defaultAgents = raw.default_agents ?? [];
      defaultAgentOptions = raw.default_agent_options ?? {};
    } catch {
      // Non-fatal — proceed with empty agents if settings can't be read
    }

    // If launched from one or more templates, merge all their values into the initial project state.
    setWizardDefaultAgents(defaultAgents);
    const templates = opts?.fromTemplates ?? [];
    const baseProject = {
      ...emptyProject(""),
      agents: defaultAgents,
      ...(Object.keys(defaultAgentOptions).length > 0
        ? { agent_options: defaultAgentOptions }
        : {}),
    };

    let mergedAgents = [...defaultAgents];
    let mergedSkills: string[] = [];
    let mergedMcpServers: string[] = [];
    let mergedProviders: string[] = [];
    let mergedDescription = "";
    let anyUnified = false;
    const pendingEntries: { content: string; rules: string[] }[] = [];

    for (const tmpl of templates) {
      mergedAgents = [...new Set([...mergedAgents, ...tmpl.agents])];
      mergedSkills = [...new Set([...mergedSkills, ...tmpl.skills])];
      mergedMcpServers = [...new Set([...mergedMcpServers, ...tmpl.mcp_servers])];
      mergedProviders = [...new Set([...mergedProviders, ...tmpl.providers])];
      if (!mergedDescription) mergedDescription = tmpl.description || "";
      const hasContent = !!(tmpl.unified_instruction && tmpl.unified_instruction.trim());
      const hasRules = (tmpl.unified_rules || []).length > 0;
      // Collect pending entry for rules and/or content, but only switch to
      // unified mode when there is actual instruction content — rules alone
      // can be applied in per-agent mode without overwriting existing files.
      if (hasContent || hasRules) {
        pendingEntries.push({ content: tmpl.unified_instruction || "", rules: tmpl.unified_rules || [] });
      }
      if (hasContent) {
        anyUnified = true;
      }
    }

    const initialProject = templates.length > 0
      ? {
          ...baseProject,
          description: mergedDescription,
          agents: mergedAgents,
          skills: mergedSkills,
          mcp_servers: mergedMcpServers,
          providers: mergedProviders,
          ...(anyUnified ? { instruction_mode: "unified" as const } : {}),
        }
      : baseProject;

    pendingUnifiedInstruction.current =
      pendingEntries.length > 0 ? { projectKey: null, entries: pendingEntries } : null;

    setProject(initialProject);
    setDirty(true);
    setIsCreating(true);
    setNewName("");
    setNameEdited(false);
    setSelectedProjectTemplates(templates.map((t) => t.name));
    setShowProjectTemplatePicker(false);
    setWizardStep(1);
    resetWizardChoices();
    if (opts?.inGroup) setWizardGroups([opts.inGroup]);
    setWizardDiscoveredAgents([]);
    setWizardDiscovering(false);
    wizardStubKey.current = null;
  };

  /** Forget the group and profile picks and the detected tools of an earlier wizard run. */
  const resetWizardChoices = () => {
    setWizardGroups([]);
    setWizardProfiles([]);
    setWizardGroupProfiles({});
    setWizardDetectedTools([]);
  };

  /**
   * Cancel an in-progress project creation wizard.
   * If a stub was already saved to disk (after step 1 "Continue"), delete it so
   * it does not appear as a broken project in the project list.
   */
  /**
   * Return from wizard step 2 to step 1. Step 1's Continue saves a stub under
   * the chosen name and directory, so the stub is deleted here. Otherwise the
   * next Continue is refused because the directory is already registered.
   */
  const backToDirectoryStep = async () => {
    const stub = wizardStubKey.current;
    wizardStubKey.current = null;
    setError(null);
    if (stub) {
      try {
        await invoke("delete_project", { name: stub });
      } catch (err: unknown) {
        const msg = err instanceof Error ? err.message : String(err);
        setError(`Could not remove the draft project '${stub}': ${msg}`);
      }
      await reloadProjects();
    }
    setWizardStep(1);
  };

  const cancelCreate = async () => {
    const stub = wizardStubKey.current;
    wizardStubKey.current = null;
    resetWizardChoices();
    setIsCreating(false);
    setProject(null);
    setDirty(false);
    setError(null);
    pendingUnifiedInstruction.current = null;
    if (stub) {
      try {
        await invoke("delete_project", { name: stub });
      } catch {
        // Non-fatal — stub cleanup is best-effort
      }
      await reloadProjects();
    }
  };

  // Runs the "save stub → autodetect → advance to step 2" flow that Step 1's
  // Continue button and the orphan dialog's "start fresh" branch both need.
  // Presumes the directory has already been screened by
  // `inspect_project_directory` (or is being retried after a config wipe), so
  // the caller owns the pre-check and error routing.
  const runCreateFromDirectory = async (dir: string, name: string): Promise<boolean> => {
    setNewName(name);
    setWizardDiscovering(true);
    setError(null);
    try {
      const stub = { ...emptyProject(name), directory: dir, name };
      if (userId && !stub.created_by) stub.created_by = userId;
      // The create returns the new project's local_key. Everything after
      // addresses the stub by it, since another project may share the name.
      const stubKey = await saveProject<string>(name, JSON.stringify(stub, null, 2), true);
      wizardStubKey.current = stubKey;
      const raw: string = await invoke("autodetect_project_dependencies", { name: stubKey });
      const detected = JSON.parse(raw) as Project;
      const currentProject = project ?? emptyProject(name);
      const mergedAgents = [
        ...new Set([...currentProject.agents, ...detected.agents]),
      ];
      const mergedSkills = [
        ...new Set([...currentProject.skills, ...detected.skills]),
      ];
      const mergedMcp = [
        ...new Set([...currentProject.mcp_servers, ...detected.mcp_servers]),
      ];
      const detectedCustomSkills: CustomSkill[] = detected.custom_skills ?? [];
      const existingCustomNames = new Set(
        (currentProject.custom_skills ?? []).map((s) => s.name)
      );
      const mergedCustomSkills = [
        ...(currentProject.custom_skills ?? []),
        ...detectedCustomSkills.filter((s) => !existingCustomNames.has(s.name)),
      ];
      setProject({
        ...currentProject,
        name,
        directory: dir,
        // Not the key of an earlier draft, from before a step back.
        local_key: stubKey,
        agents: mergedAgents,
        skills: mergedSkills,
        custom_skills: mergedCustomSkills,
        mcp_servers: mergedMcp,
      });
      setWizardDiscoveredAgents(detected.agents);
      setWizardStep(2);
      return true;
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      const isDuplicate =
        msg.includes("already exists")
        || msg.includes("already used")
        || msg.includes("already registered");
      setError(isDuplicate ? msg : `Autodetect failed: ${msg}`);
      return false;
    } finally {
      setWizardDiscovering(false);
    }
  };

  const handleOrphanImport = async (readOnly: boolean) => {
    if (!orphanDialog) return;
    setOrphanBusy(true);
    setOrphanError(null);
    try {
      // Opened by its key: another project may share the name.
      const imported = await importExistingProject(orphanDialog.directory, readOnly);
      // `imported.name` is the repository's raw text. This one is escaped.
      const shownName = orphanDialog.existingName;
      const importedName = imported.name;
      const importedKey = imported.local_key || imported.name;
      setOrphanDialog(null);
      setProject(null);
      setDirty(false);
      setError(null);
      await reloadProjects();
      setIsCreating(false);
      setSelectedKey(importedKey);
      // Refresh the WorkspaceSidebar's cached project list so the newly imported
      // project appears and can be highlighted (same pattern as create + rename).
      window.dispatchEvent(new CustomEvent("project-added", { detail: { name: importedName, local_key: importedKey } }));
      if (imported.read_only) {
        await message(
          `"${shownName}" was added in read-only mode. Automatic reads its settings but will not change any of its files.\n\nYou can turn this off in Configuration > Settings.`,
          { title: "Added as read only", kind: "info" },
        );
      }
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      setOrphanError(msg);
    } finally {
      setOrphanBusy(false);
    }
  };

  const handleOrphanStartFresh = async () => {
    if (!orphanDialog) return;
    setOrphanBusy(true);
    setOrphanError(null);
    try {
      await invoke("delete_project_config", { directory: orphanDialog.directory });
      const dir = orphanDialog.directory;
      const name = orphanDialog.pendingName;
      setOrphanDialog(null);
      await runCreateFromDirectory(dir, name);
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      setOrphanError(msg);
    } finally {
      setOrphanBusy(false);
    }
  };

  const handleOrphanCancel = () => {
    if (orphanBusy) return;
    setOrphanDialog(null);
    setOrphanError(null);
  };

  const startRename = () => {
    if (!selectedKey || isCreating || !project) return;
    setRenameName(project.name);
    setIsRenaming(true);
  };

  const handleRename = async () => {
    const trimmed = renameName.trim();
    const oldName = project?.name ?? null;
    if (!selectedKey || !oldName || !trimmed || trimmed === oldName) {
      setIsRenaming(false);
      return;
    }
    const key = selectedKey;
    try {
      // The local_key does not change on rename, so the selection, the stored
      // order and the per-project localStorage entries all stay valid.
      await invoke("rename_project", { oldName: key, newName: trimmed });
      setIsRenaming(false);
      setError(null);
      await reloadProjects();
      // The WorkspaceSidebar caches its own project list and only refreshes on
      // project-added / project-removed / groups-updated, so tell it the name
      // changed. Its selected row is found by key and stays highlighted.
      window.dispatchEvent(new CustomEvent("project-added", { detail: { name: trimmed, local_key: key } }));
      await selectProject(key);
    } catch (err: any) {
      setError(`Failed to rename project: ${err}`);
      setIsRenaming(false);
    }
  };

  // ── List helpers ─────────────────────────────────────────────────────────

  type ListField = "skills" | "mcp_servers" | "providers" | "agents";

  // Persist a project snapshot directly — used by addItem/removeItem so they
  // can pass the already-computed new value without waiting for a React state flush.
  const saveProjectSnapshot = async (snapshot: Project): Promise<boolean> => {
    const folderFallback = snapshot.directory?.split("/").filter(Boolean).pop() ?? "";
    // The wizard's stub is addressed by its key, as in the full save, so one
    // project has one save order; a saved project by its local_key. The
    // display name is never replaced by the key.
    const displayName = isCreating ? (newName.trim() || folderFallback) : snapshot.name;
    const name = isCreating ? (wizardStubKey.current ?? displayName) : selectedKey;
    if (!name || !displayName) return false;
    const seq = editSeq.current;
    savedSeq.current = seq;
    const mark = skillRemovalMark();
    // The turn covers the re-read, so `saved` is this save and not a later one.
    const release = await takeSaveTurn(projectSaveKey(name));
    try {
      const current = withoutSkillsRemovedSince(name, snapshot, mark);
      const toSave = { ...current, name: displayName, updated_at: new Date().toISOString() };
      await saveProjectInTurn(name, JSON.stringify(toSave, null, 2));
      // Re-read the project — the backend may have enriched it (e.g. plugin
      // skills/rules added when a plugin tool is toggled on).
      let saved = toSave;
      let reread = false;
      try {
        const raw: string = await invoke("read_project", { name, includePending: true });
        saved = JSON.parse(raw);
        reread = true;
      } catch { /* fall back to pre-save snapshot */ }
      setProjectDetailsMap((prev) => new Map(prev).set(name, saved));
      if (name === selectedKeyRef.current) noteContextsSaved(saved.contexts);
      // The user may have moved to another project, or edited this one again,
      // while the save ran. Either way the editor state is newer than `saved`.
      const stillOpen = isCreating || selectedKeyRef.current === name;
      if (stillOpen) {
        setSyncStatus(saved.directory && saved.agents.length > 0 && !archived ? "Saved & synced" : "Saved");
        if (editSeq.current === seq) {
          if (reread) setProject(saved);
          // Template instruction content still waiting to be written keeps
          // the Save button up: only a full save writes it.
          const pending = pendingUnifiedInstruction.current;
          if (!(pending && pending.projectKey === name && pending.entries.length > 0)) {
            setDirty(false);
          }
        }
      }
      return true;
    } catch (err: any) {
      console.error("Autosave failed:", err);
      // Still not saved, so leaving the project tries once more.
      if (savedSeq.current === seq) savedSeq.current = seq - 1;
      if (readOnly && selectedKey) {
        // The save was refused because the project is read only. Show the
        // stored project again rather than an edit that was not kept.
        setSyncStatus(null);
        setReadOnlyNotice(true);
        void reloadProject(selectedKey);
        return false;
      }
      setSyncStatus(`Save failed: ${err}`);
      return false;
    } finally {
      release();
    }
  };

  // Skills and MCP servers are saved by addItem/removeItem themselves, which
  // need the result. The other lists go through autosave.
  const setListField = (key: ListField, list: string[]) => {
    if (!project) return;
    setProject({ ...project, [key]: list });
    if (key === "skills" || key === "mcp_servers") {
      editSeq.current += 1;
      setDirty(true);
    } else {
      markDirty(true);
    }
  };

  const addItem = async (key: ListField, item: string): Promise<boolean> => {
    if (!project || !item.trim()) return false;
    if (project[key].includes(item.trim())) return true;
    const newList = [...project[key], item.trim()];
    setListField(key, newList);
    const pName = isCreating ? newName.trim() : (selectedKey ?? "");
    const pLabel = isCreating ? newName.trim() : project.name;
    if (key === "agents") trackProjectAgentAdded(pLabel, item.trim());
    else if (key === "skills") {
      trackProjectSkillAdded(pLabel, item.trim());
      return await saveProjectSnapshot({ ...project, skills: newList as string[] });
    } else if (key === "mcp_servers") {
      trackProjectMcpServerAdded(pLabel, item.trim());
      const nextProject = {
        ...project,
        mcp_servers: newList as string[],
        disabled_mcp_servers: (project.disabled_mcp_servers || []).filter((name) => name !== item.trim()),
      };
      setProject(nextProject);
      const ok = await saveProjectSnapshot(nextProject);
      if (pName) refreshProblemsReport(pName);
      return ok;
    }
    return true;
  };

  const addSkills = async (names: string[]): Promise<boolean> => {
    if (!project) return false;
    const existing = new Set(project.skills);
    const fresh = [...new Set(names.map((n) => n.trim()).filter((n) => n && !existing.has(n)))];
    if (fresh.length === 0) return true;
    const newList = [...project.skills, ...fresh];
    setListField("skills", newList);
    const pLabel = isCreating ? newName.trim() : project.name;
    for (const name of fresh) trackProjectSkillAdded(pLabel, name);
    return await saveProjectSnapshot({ ...project, skills: newList });
  };

  const removeItem = (key: ListField, idx: number) => {
    if (!project) return;
    const removed = project[key][idx];
    const newList = project[key].filter((_, i) => i !== idx);
    setListField(key, newList);
    const pName = isCreating ? newName.trim() : (selectedKey ?? "");
    const pLabel = isCreating ? newName.trim() : project.name;
    if (removed) {
      if (key === "agents") trackProjectAgentRemoved(pLabel, removed);
      else if (key === "skills") {
        trackProjectSkillRemoved(pLabel, removed);
        saveProjectSnapshot({ ...project, skills: newList as string[] });
      } else if (key === "mcp_servers") {
        trackProjectMcpServerRemoved(pLabel, removed);
        const nextProject = {
          ...project,
          mcp_servers: newList as string[],
          disabled_mcp_servers: (project.disabled_mcp_servers || []).filter((name) => name !== removed),
        };
        setProject(nextProject);
        saveProjectSnapshot(nextProject).then(() => {
          if (pName) refreshProblemsReport(pName);
        });
      }
    }
  };

  const isMcpServerEnabled = (server: string): boolean => {
    if (!project || server === "automatic") return true;
    return !(project.disabled_mcp_servers || []).includes(server);
  };

  const toggleMcpServerEnabled = async (server: string, enabled: boolean) => {
    if (!project || server === "automatic") return;
    const disabledServers = project.disabled_mcp_servers || [];
    const nextDisabledServers = enabled
      ? disabledServers.filter((name) => name !== server)
      : [...new Set([...disabledServers, server])];

    const nextProject = { ...project, disabled_mcp_servers: nextDisabledServers };
    setProject(nextProject);
    setDirty(true);
    await saveProjectSnapshot(nextProject);
    if (selectedKey) refreshProblemsReport(selectedKey);
  };

  const handleDismissRecommendation = async (id: number) => {
    try {
      await invoke("dismiss_recommendation", { id });
      setRecommendations((prev) => prev.filter((r) => r.id !== id));
    } catch (err: any) {
      console.error("Failed to dismiss recommendation:", err);
    }
  };

  /**
   * Open the removal dialog for the agent at `idx` and load what Remove
   * would delete. The user then picks Remove, Keep or Cancel.
   *
   * A project with no directory yet (not synced) has no files to change, so
   * the dialog only offers an in-memory removal the user can save later.
   */
  const handleRemoveAgent = async (idx: number) => {
    if (!project) return;
    const agentId = project.agents[idx];
    if (!agentId) return;

    const agentLabel = availableAgents.find((a) => a.id === agentId)?.label ?? agentId;
    const name = selectedKey;
    const hasDirectory = Boolean(project.directory) && name !== null && !isCreating;

    setAgentRemoval({
      idx,
      agentId,
      agentLabel,
      hasDirectory,
      preview: hasDirectory ? null : [],
      previewError: null,
      busy: false,
    });
    if (!hasDirectory || name === null) return;

    const applyToOpenDialog = (patch: Partial<AgentRemovalDialog>) =>
      setAgentRemoval((prev) => (prev && prev.agentId === agentId ? { ...prev, ...patch } : prev));
    try {
      const raw = await invoke<string>("get_agent_cleanup_preview", { name, agentId, mode: "remove" });
      applyToOpenDialog({ preview: parseAgentRemovalEntries(raw) });
    } catch (err: unknown) {
      applyToOpenDialog({ previewError: `Could not list ${agentLabel}'s files: ${String(err)}` });
    }
  };

  /** Carry out the choice made in the removal dialog. */
  const confirmRemoveAgent = async (mode: AgentRemovalMode) => {
    const removal = agentRemoval;
    if (!removal) return;

    if (!removal.hasDirectory || selectedKey === null) {
      removeItem("agents", removal.idx);
      setAgentRemoval(null);
      return;
    }

    const name = selectedKey;
    setAgentRemoval({ ...removal, busy: true });
    try {
      await invoke("remove_agent_from_project", { name, agentId: removal.agentId, mode });
      trackProjectAgentRemoved(project?.name ?? name, removal.agentId);
    } catch (err: unknown) {
      setError(`Failed to remove ${removal.agentLabel}: ${String(err)}`);
    }
    setAgentRemoval(null);
    // Reload either way: a partial failure still takes the agent off the list.
    await reloadProject(name);
    setDirty(false);
  };

  // ── Instruction file conflict resolution ──────────────────────────────────

  /** User chose "Use existing file" — adopt the on-disk content into the editor. */
  const handleAdoptInstructionFile = async (filename: string) => {
    const name = selectedKey;
    if (!name) return;
    try {
      // The backend returns the text it kept. That can differ from the file
      // on disk: a CLAUDE.md that imports AGENTS.md loses its import line.
      const adoptedContent = await invoke<string>("adopt_instruction_file", { name, filename });
      // Update the editor state so it reflects the adopted content.
      if (activeProjectFile === filename || activeProjectFile === "_unified") {
        setProjectFileContent(adoptedContent);
        setProjectFileDirty(false);
      }
      notifyProjectUpdated();
      // Re-run drift check: conflict should now be gone. A failure shows on
      // the page; it does not mean the adopt failed.
      await recheckDrift(name);
    } catch (err: any) {
      setError(`Failed to adopt instruction file: ${err}`);
    } finally {
      setInstructionConflict(null);
    }
  };

  /** User chose "Overwrite with Automatic content" — wipe the externally-added content. */
  const handleOverwriteInstructionFile = async (filename: string) => {
    const name = selectedKey;
    if (!name) return;
    try {
      await invoke("overwrite_instruction_file", { name, filename });
      // Clear the editor content to reflect the overwrite.
      if (activeProjectFile === filename || activeProjectFile === "_unified") {
        setProjectFileContent("");
        setProjectFileDirty(false);
      }
      notifyProjectUpdated();
      // Re-run drift check. A failure shows on the page; it does not mean
      // the overwrite failed.
      await recheckDrift(name);
    } catch (err: any) {
      setError(`Failed to overwrite instruction file: ${err}`);
    } finally {
      setInstructionConflict(null);
    }
  };

  /** User chose "Use on-disk …" — adopt disk content into the project config. */
  const handleAdoptCustomAsset = async (kind: string, assetName: string) => {
    const name = selectedKey;
    if (!name) return;
    try {
      await invoke("adopt_custom_asset", { name, kind, assetName });
      const projRaw: string = await invoke("read_project", { name, includePending: true });
      setProject(JSON.parse(projRaw));
      notifyProjectUpdated();
      const report = await recheckDrift(name);
      setCustomAssetConflict(report?.custom_conflicts?.[0] ?? null);
    } catch (err: unknown) {
      setError(`Failed to adopt custom ${kind}: ${err}`);
      setCustomAssetConflict(null);
      // An adopt can fail after saving, when another agent's file could not
      // be written. The page must show what was saved, or its next save
      // writes the old copy back.
      try {
        const projRaw: string = await invoke("read_project", { name, includePending: true });
        setProject(JSON.parse(projRaw));
      } catch (reloadErr: unknown) {
        setError(`Failed to adopt custom ${kind}: ${err}. The project could not be reloaded: ${reloadErr}`);
      }
    }
  };

  /** User chose "Overwrite with Automatic content" for a custom asset. */
  const handleOverwriteCustomAsset = async (kind: string, assetName: string) => {
    const name = selectedKey;
    if (!name) return;
    try {
      await invoke("overwrite_custom_asset", { name, kind, assetName });
      const projRaw: string = await invoke("read_project", { name, includePending: true });
      setProject(JSON.parse(projRaw));
      notifyProjectUpdated();
      const report = await recheckDrift(name);
      setCustomAssetConflict(report?.custom_conflicts?.[0] ?? null);
    } catch (err: unknown) {
      setError(`Failed to overwrite custom ${kind}: ${err}`);
      setCustomAssetConflict(null);
    }
  };

  /** Re-check drift after a stale skill was adopted, removed, or overwritten. */
  const handleDriftResolved = async () => {
    const name = selectedKey;
    if (!name) return;
    // A failed check shows on the page through recheckDrift.
    await recheckDrift(name);
    notifyProjectUpdated();
    // Re-read the project to pick up config changes (e.g. adopted skill).
    try {
      const projRaw: string = await invoke("read_project", { name, includePending: true });
      if (selectedKeyRef.current === name) setProject(JSON.parse(projRaw));
    } catch (err: unknown) {
      setError(`Could not reload the project: ${checkErrorText(err)}`);
    }
  };

  /** Point a project whose folder was moved or deleted at its new folder. */
  const handleRelinkFolder = async () => {
    let selected: string | null = null;
    try {
      selected = await invoke<string | null>("open_directory_dialog");
    } catch (err) {
      console.error("open_directory_dialog failed:", err);
    }
    if (!selected || !project || !selectedKey) return;
    const updatedProject = { ...project, directory: selected, directory_missing: false };
    setProject(updatedProject);
    setDirty(false);
    setSyncStatus("syncing");
    try {
      await saveProject(selectedKey, JSON.stringify(updatedProject));
      await reloadProject(selectedKey);
      setSyncStatus("saved");
      setTimeout(() => setSyncStatus(null), 4000);
    } catch (err: unknown) {
      setSyncStatus(null);
      setError(`Failed to relink project: ${String(err)}`);
    }
  };

  const notices = project
    ? collectProjectNotices({
        project,
        selectedKey,
        isCreating,
        dirty,
        readOnly,
        driftReport,
        driftCheckError,
        problemsReport,
        problemsCheckError,
        checksKey,
        valuesRemovals,
      })
    : [];

  const handleSync = async () => {
    const name = isCreating ? newName.trim() : selectedKey;
    if (!name || !project) return;
    // An archived project is not synced. A dirty one is still saved.
    if (archived && !dirty) return;

    // Save first if dirty — handleSave already includes sync
    if (dirty) {
      await handleSave();
      return;
    }

    // Clean state: just re-sync from what's on disk
    try {
      setSyncStatus("syncing");
      const result: string = await invoke("sync_project", { name });
      const files: string[] = JSON.parse(result);
      trackProjectSynced(isCreating ? name : project.name);
      setSyncStatus(`Synced ${files.length} config${files.length !== 1 ? "s" : ""}`);
      markSynced(name);
      notifyProjectUpdated();
    } catch (err: any) {
      setSyncStatus(`Sync failed: ${err}`);
    }

    setTimeout(() => setSyncStatus(null), 4000);
  };

  // The removal may have synced the project, so everything a sync refreshes
  // is refreshed here too.
  const handleValuesRemoved = async (projectKey: string, removal: ValuesRemoval) => {
    setValuesRemovals((shown) => ({ ...shown, [projectKey]: mergeValuesRemoval(shown[projectKey], removal) }));
    notifyProjectUpdated();
    await Promise.all([refreshProblemsReport(projectKey), recheckDrift(projectKey)]);
  };

  // Refreshed after a failure too: the change may be saved, or the project may
  // have changed since the check. A failed refresh must not read as a failed
  // repair.
  const handleSkillRepaired = async (projectKey: string, { removed, error: repairError }: SkillRepair) => {
    notifyProjectUpdated();
    if (selectedKeyRef.current !== projectKey) return;
    setError(repairError);
    // The refresh keeps unsaved edits, and the held skill list with them. The
    // next save would put the name back.
    if (removed !== null) {
      setProject((held) => (held ? { ...held, skills: held.skills.filter((skill) => skill !== removed) } : held));
    }
    await Promise.all([
      refreshCheckoutDecisions(projectKey).catch((err: unknown) =>
        console.warn(`Could not refresh '${projectKey}' after a skill repair:`, err),
      ),
      refreshProblemsReport(projectKey),
      project && project.agents.length > 0 ? recheckDrift(projectKey) : null,
    ]);
  };

  const handleRebuild = async () => {
    const name = isCreating ? newName.trim() : selectedKey;
    if (!name) return;

    try {
      setSyncStatus("Preparing rebuild...");
      const rawPreview = await invoke<RebuildPreview | string>("preview_rebuild_project", { name });
      const preview = parseInvokeResult<RebuildPreview>(rawPreview);
      setRebuildPreview(preview);
      setSyncStatus(null);
    } catch (err: any) {
      setSyncStatus(`Rebuild failed: ${err}`);
      setTimeout(() => setSyncStatus(null), 4000);
    }
  };

  const confirmRebuild = async () => {
    const name = isCreating ? newName.trim() : selectedKey;
    if (!name) return;

    try {
      setRebuildBusy(true);
      setSyncStatus("Rebuilding...");
      await invoke("rebuild_project", { name });
      await reloadProject(name);
      setDirty(false);
      markSynced(name);
      notifyProjectUpdated();
      setRebuildPreview(null);
      setSyncStatus("Rebuilt project state");
    } catch (err: any) {
      setSyncStatus(`Rebuild failed: ${err}`);
    } finally {
      setRebuildBusy(false);
    }

    setTimeout(() => setSyncStatus(null), 4000);
  };

  const handleOpenInEditor = async (editorId: string) => {
    if (!project?.directory) return;
    setOpenInDropdownOpen(false);
    try {
      if (editorId === "copy_path") {
        await navigator.clipboard.writeText(project.directory);
      } else {
        await invoke("open_in_editor", { editorId, path: project.directory });
      }
    } catch (err: any) {
      setError(`Failed to open in editor: ${err}`);
    }
  };

  // A Sessions or Servers area does not need the project file, so it shows
  // with the top bar's switcher while SEAM 1 loads the project. The project
  // load runs autodetection first, which can take a moment. The buttons and
  // the editor body wait for the project.
  const readError = openKey !== null && readFailure?.key === openKey ? readFailure.error : null;
  /** The open project's name, which is known before the project is read. */
  const openName =
    openKey === null ? "" : (projectNameForKey(projectSummaries, openKey) ?? initialProject?.name ?? openKey);
  const areaShownWhileLoading = project === null && areaContent !== undefined && selectedKey !== null && !isCreating;

  // Rebuild, Apply Template and Attach Profile sit at the right of the
  // Summary tab's git row. Read-only projects cannot use them.
  const summaryActions = !isCreating && !readOnly && selectedKey ? (
    <>
      <span className="relative group/keytip">
        <button
          onClick={handleRebuild}
          aria-label="Rebuild"
          className="flex items-center justify-center h-7 w-7 bg-bg-input hover:bg-surface-hover text-text-muted hover:text-text-base rounded transition-colors"
        >
          <RotateCcw size={12} />
        </button>
        <span className="pointer-events-none absolute top-full left-1/2 -translate-x-1/2 mt-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
          Rebuild
        </span>
      </span>
      <span className="relative group/keytip">
        <button
          onClick={() => {
            setTemplateApplySelection(null);
            setShowProjectTemplatePicker(true);
          }}
          aria-label="Apply Template"
          className="flex items-center justify-center h-7 w-7 bg-bg-input hover:bg-brand/10 text-text-muted hover:text-brand rounded transition-colors"
        >
          <LayoutTemplate size={12} />
        </button>
        <span className="pointer-events-none absolute top-full left-1/2 -translate-x-1/2 mt-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
          Apply Template
        </span>
      </span>
      <span className="relative group/keytip">
        <button
          onClick={() => {
            setProfileAttachSelection(null);
            setShowAttachProfilePicker(true);
          }}
          aria-label="Attach Profile"
          className="flex items-center justify-center h-7 w-7 bg-bg-input hover:bg-brand/10 text-text-muted hover:text-brand rounded transition-colors"
        >
          <Layers size={12} />
        </button>
        <span className="pointer-events-none absolute top-full left-1/2 -translate-x-1/2 mt-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
          Attach Profile
        </span>
      </span>
    </>
  ) : undefined;

  return (
    <>
    <div className="h-full w-full bg-bg-base overflow-hidden">
      {/* Project detail */}
      <div className="flex flex-col h-full bg-bg-base">
        {error && (
          <div className="bg-red-500/10 text-red-400 p-3 text-[13px] border-b border-red-500/20 flex items-center justify-between">
            {error}
            <button onClick={() => setError(null)}>
              <X size={14} />
            </button>
          </div>
        )}

        {project || areaShownWhileLoading ? (
          <div className="flex-1 flex flex-col h-full">
            {/* ── Top action bar: area switcher + buttons ────────── */}
            <div className="h-11 px-4 border-b border-border-strong/40 flex justify-between items-center flex-shrink-0 ui2:border-line ui2:px-2">
              {/* Empty while there is no switcher, which keeps the buttons on the right. */}
              <div className="flex items-center">{topBarAccessory}</div>

              {project && (
              <div className="flex items-center gap-2 inert:opacity-60" inert={locked}>
                {syncStatus && syncStatus !== "syncing" && (
                  <span className={`text-[12px] ${syncStatus.startsWith("Sync failed") ? "text-danger" : "text-success"}`}>
                    {syncStatus}
                  </span>
                )}
                {/* Open in editor dropdown — only shown when a directory is set */}
                {!isCreating && project.directory && (
                  <div className="relative group/keytip" ref={openInDropdownRef}>
                    <button
                      onClick={() => setOpenInDropdownOpen((v) => !v)}
                      className="flex items-center justify-center h-7 w-7 bg-bg-input hover:bg-surface-hover text-text-base rounded transition-colors"
                      aria-label="Open in editor"
                    >
                      <FolderOpen size={12} />
                    </button>
                    {!openInDropdownOpen && (
                      <span className="pointer-events-none absolute top-full left-1/2 -translate-x-1/2 mt-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
                        Open in
                      </span>
                    )}
                    {openInDropdownOpen && (
                      <DropdownMenu className="absolute right-0 w-44 bg-bg-input border border-border-strong/40 rounded-lg shadow-xl z-50 py-1 overflow-hidden">
                        {installedEditors.map((editor) => (
                          <button
                            key={editor.id}
                            onClick={() => handleOpenInEditor(editor.id)}
                            className="w-full flex items-center gap-2.5 px-3 py-2 text-[13px] text-text-base hover:bg-bg-sidebar transition-colors text-left"
                          >
                            <EditorIcon id={editor.id} iconPath={editorIconPaths[editor.id]} />
                            {editor.label}
                          </button>
                        ))}
                        <div className="border-t border-border-strong/40 my-1" />
                        <button
                          onClick={() => handleOpenInEditor("copy_path")}
                          className="w-full flex items-center gap-2.5 px-3 py-2 text-[13px] text-text-muted hover:bg-bg-sidebar hover:text-text-base transition-colors text-left"
                        >
                          <Copy size={13} />
                          Copy path
                        </button>
                      </DropdownMenu>
                    )}
                  </div>
                )}
                {!isCreating && selectedKey && (
                  <span className="relative group/keytip">
                    <button
                      onClick={() => handleRemove(selectedKey, project?.name ?? selectedKey)}
                      className="flex items-center justify-center h-7 w-7 bg-bg-input hover:bg-danger/10 text-text-base hover:text-danger rounded transition-colors"
                      aria-label="Remove project"
                    >
                      <Trash2 size={12} />
                    </button>
                    <span className="pointer-events-none absolute top-full right-0 mt-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
                      Remove
                    </span>
                  </span>
                )}
                {/* Read-only projects cannot be synced or saved: a quiet label replaces both. */}
                {readOnly && (
                  <span
                    className="flex items-center gap-1.5 px-2.5 py-1 bg-bg-input text-text-muted rounded text-[12px] font-medium"
                    title={
                      project.read_only_owner
                        ? `This folder is inside "${project.read_only_owner}", which is read only. Automatic does not change its files.`
                        : "Automatic reads this project but does not change its files. Turn this off in Configuration > Settings."
                    }
                  >
                    <Lock size={12} /> Read only
                    {readOnlyNotice && (
                      <span className="font-normal text-text-muted/80">
                        {project.read_only_owner
                          ? `· turn off read only on "${project.read_only_owner}" to make changes`
                          : "· turn off in Settings to make changes"}
                      </span>
                    )}
                  </span>
                )}
                {/* Archived projects are not synced: the Sync button stays, turned off. */}
                {archived && !readOnly && !dirty && (
                  <button
                    disabled
                    aria-label="Sync Configs"
                    className="flex items-center gap-1.5 px-3 py-1 bg-bg-input text-text-muted rounded text-[12px] font-medium opacity-60 cursor-not-allowed"
                    title="This project is archived. Unarchive it to sync."
                  >
                    <Archive size={12} /> Archived
                  </button>
                )}
                {/* Sync / in-sync indicator — shown when project has directory + agents configured */}
                {!readOnly && !archived && !dirty && project.directory && project.agents.length > 0 && (
                  syncStatus === "syncing" ? (
                    <button
                      disabled
                      className="flex items-center gap-1.5 px-3 py-1 bg-bg-input text-brand rounded text-[12px] font-medium transition-colors opacity-80 cursor-not-allowed"
                      title="Synchronising…"
                    >
                      <RefreshCw size={12} className="animate-spin" /> Syncing…
                    </button>
                  ) : driftReport?.drifted ? (
                    <button
                      onClick={handleSync}
                      className="flex items-center gap-1.5 px-3 py-1 bg-bg-input hover:bg-warning/10 text-warning rounded text-[12px] font-medium transition-colors"
                      title="Configuration has drifted — click to sync"
                    >
                      <RefreshCw size={12} /> Sync Configs
                    </button>
                  ) : driftReport && !driftReport.drifted ? (
                    <button
                      onClick={handleSync}
                      className="flex items-center gap-1.5 px-3 py-1 bg-bg-input hover:bg-success/10 text-success rounded text-[12px] font-medium transition-colors"
                      title="Configuration is up to date — click to force sync"
                    >
                      <Check size={12} /> In Sync
                    </button>
                  ) : driftCheckError !== null ? (
                    <button
                      onClick={handleSync}
                      className="flex items-center gap-1.5 px-3 py-1 bg-bg-input hover:bg-danger/10 text-danger rounded text-[12px] font-medium transition-colors"
                      title="Could not check for changes. Click to sync."
                    >
                      <AlertCircle size={12} /> Check failed
                    </button>
                  ) : (
                    /* driftReport === null: not yet checked */
                    <button
                      onClick={handleSync}
                      className="flex items-center gap-1.5 px-3 py-1 bg-bg-input hover:bg-surface-hover text-text-muted hover:text-text-base rounded text-[12px] font-medium transition-colors"
                      title="Sync agent configurations"
                    >
                      <RefreshCw size={12} /> Sync Configs
                    </button>
                  )
                )}
                {dirty && !readOnly && (
                  <button
                    onClick={handleSave}
                    disabled={(isCreating && !newName.trim()) || syncStatus === "syncing"}
                    className="flex items-center gap-1.5 px-3 py-1.5 bg-brand hover:bg-brand-hover text-white rounded text-[12px] font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed shadow-sm"
                  >
                    <Check size={12} /> {syncStatus === "syncing" ? "Saving…" : "Save"}
                  </button>
                )}
              </div>
              )}
            </div>

            {/* ── Sync progress bar ──────────────────────────────── */}
            {syncStatus === "syncing" && (
              <div className="h-1 w-full bg-brand/10 overflow-hidden flex-shrink-0">
                <div
                  className="h-full w-1/3 bg-brand rounded-full"
                  style={{
                    animation: "sync-progress 1.2s ease-in-out infinite",
                  }}
                />
              </div>
            )}

            {/* The editor body stays mounted under `areaContent`, so unsaved edits and the open tab are kept. */}
            {project && (
            <div className={areaContent === undefined ? "flex flex-1 min-h-0 flex-col" : "hidden"}>
            {selectedKey && !isCreating && <ProjectLockNotice projectKey={selectedKey} change={integrationChange} />}
            {/* ── Archived notice ─────────────────────────────────── */}
            {archived && (
              <div
                role="status"
                inert={locked}
                className="flex flex-shrink-0 items-center justify-between gap-3 border-b border-border-strong/35 bg-bg-input px-6 py-2 text-[12px] text-text-muted"
              >
                <span className="flex min-w-0 items-center gap-1.5">
                  <Archive size={12} className="flex-shrink-0" />
                  This project is archived. Automatic does not sync it.
                </span>
                <button
                  type="button"
                  onClick={() => void handleArchivedChange(false)}
                  // Unarchiving reloads the project, which would drop unsaved edits.
                  disabled={archiveBusy || dirty || projectFileDirty}
                  title={dirty || projectFileDirty ? "Save your changes first" : undefined}
                  className="flex flex-shrink-0 items-center gap-1.5 rounded-md border border-border-strong/40 px-2 py-0.5 text-[11px] font-medium text-text-base transition-colors hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-60"
                >
                  Unarchive
                </button>
              </div>
            )}
            {/* ── Library items gone while the project was archived ── */}
            {!archived && missingAfterUnarchive.length > 0 && (
              <div
                role="status"
                inert={locked}
                className="flex flex-shrink-0 items-start justify-between gap-3 border-b border-border-strong/35 bg-bg-input px-6 py-2 text-[12px] text-warning"
              >
                <span className="min-w-0">
                  This project uses items that are no longer in the library: {missingAfterUnarchive.join(", ")}.
                  Remove them from the project, or add them back to the library.
                </span>
                <button
                  type="button"
                  onClick={() => setMissingAfterUnarchive([])}
                  className="flex flex-shrink-0 items-center rounded-md border border-border-strong/40 px-2 py-0.5 text-[11px] font-medium text-text-base transition-colors hover:bg-surface-hover"
                >
                  Dismiss
                </button>
              </div>
            )}
            {/* ── Project title ───────────────────────────────────── */}
            {!isCreating && (
              <div
                className="flex flex-shrink-0 items-start justify-between gap-4 border-b border-border-strong/35 px-6 pt-4 pb-3 inert:opacity-60"
                inert={locked}
              >
                {/* Left: name + directory */}
                <div className="min-w-0 flex-1">
                  {isRenaming ? (
                    <input
                      type="text"
                      value={renameName}
                      onChange={(e) => setRenameName(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") handleRename();
                        if (e.key === "Escape") setIsRenaming(false);
                      }}
                      onBlur={handleRename}
                      autoFocus
                      className="w-full border-none bg-transparent text-[16px] font-semibold text-text-base outline-none placeholder-text-muted/50"
                    />
                  ) : (
                    <div className="flex min-w-0 items-center gap-3">
                      <h1
                        className="min-w-0 cursor-text text-[16px] font-semibold leading-snug text-text-base"
                        onDoubleClick={startRename}
                        title="Double-click to rename"
                      >
                        {project?.name ?? ""}
                        {headerHint !== null && (
                          <span className="font-normal text-text-muted"> · {headerHint}</span>
                        )}
                      </h1>
                    </div>
                  )}
                  {/* Directory path — click to change */}
                  <button
                    onClick={async () => {
                      let selected: string | null = null;
                      try {
                        selected = await invoke<string | null>("open_directory_dialog");
                      } catch (err) {
                        console.error("open_directory_dialog failed:", err);
                      }
                      if (selected) updateField("directory", selected);
                    }}
                    className="group mt-1 flex items-center gap-1.5 font-mono text-[11px] text-text-muted transition-colors hover:text-text-base"
                    title="Click to change directory"
                  >
                    <FolderOpen size={11} className="flex-shrink-0 text-text-muted/50 transition-colors group-hover:text-text-muted" />
                    {project.directory
                      ? <span className="max-w-[480px] truncate">{project.directory.replace(/^\/Users\/[^/]+/, "~")}</span>
                      : <span className="italic text-text-muted/50">No directory set — click to choose</span>
                    }
                  </button>
                </div>

                {/* Right: agent icons + group links */}
                <div className="flex flex-shrink-0 flex-col items-end gap-1.5 pt-0.5">
                  {project.agents.length > 0 && (
                    <button
                      type="button"
                      onClick={() => selectTab("agents")}
                      className="flex items-center gap-1.5"
                      title="Agents — click to manage"
                    >
                      {project.agents.map((agentId) => (
                        <span
                          key={agentId}
                          className="opacity-75 transition-opacity hover:opacity-100"
                          title={availableAgents.find(a => a.id === agentId)?.label ?? agentId}
                        >
                          <AgentIcon agentId={agentId} size={14} />
                        </span>
                      ))}
                    </button>
                  )}
                  {projectGroupMemberships.length > 0 && (
                    <div className="flex flex-wrap justify-end gap-x-2 gap-y-0.5">
                      {projectGroupMemberships.map((groupName) => (
                        <button
                          key={groupName}
                          type="button"
                          onClick={() => onNavigateToGroup?.(groupName)}
                          className="text-[11px] text-text-muted/55 transition-colors hover:text-text-base"
                          title={`View "${groupName}" group`}
                        >
                          {groupName}
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            )}

            {/* ── Notice list: problems, warnings and notices ──────── */}
            {!isCreating && selectedKey && project && (
              <div className="flex-shrink-0 inert:opacity-60" inert={locked}>
                <ProjectNoticeList
                  key={selectedKey}
                  projectKey={selectedKey}
                  notices={notices}
                  renderNotice={(notice) => (
                    <ProjectNoticeView
                      notice={notice}
                      project={project}
                      selectedKey={selectedKey}
                      readOnly={readOnly || archived}
                      dirty={dirty || projectFileDirty}
                      syncing={syncStatus === "syncing"}
                      onSync={handleSync}
                      onRelinkFolder={() => void handleRelinkFolder()}
                      onRemoveProject={() => handleRemove(selectedKey, project.name)}
                      onOpenDriftFile={(file, agentLabel) => setDriftDiffFile({ file, agentLabel })}
                      onOpenInstructionConflict={setInstructionConflict}
                      onOpenCustomConflict={setCustomAssetConflict}
                      reloadProject={refreshCheckoutDecisions}
                      refreshProblems={() => refreshProblemsReport(selectedKey)}
                      onValuesRemoved={handleValuesRemoved}
                      onSkillRepaired={handleSkillRepaired}
                      onDismissValuesRemoval={() =>
                        setValuesRemovals(({ [selectedKey]: _dismissed, ...others }) => others)
                      }
                    />
                  )}
                />
              </div>
            )}

            {/* ── New project wizard (7 steps) ─────────────────────── */}
            {isCreating && (
              <div className="flex-1 flex flex-col items-center justify-center p-8">
                <div className="w-full max-w-md relative">

                  {/* Cancel wizard button. On its own row: the seven-step
                      indicator is nearly as wide as the wizard and would sit under it. */}
                  <div className="flex justify-end mb-4">
                    <button
                      onClick={cancelCreate}
                      className="flex items-center gap-1.5 text-[12px] text-text-muted hover:text-text-base transition-colors"
                      title="Cancel project creation"
                    >
                      <X size={13} /> Cancel
                    </button>
                  </div>

                  {/* Template source badge */}
                  {wizardSourceTemplates.length > 0 && (
                    <div className="flex items-center justify-center gap-2 mb-5">
                      <div className="flex items-center gap-2 px-3 py-1.5 bg-brand/10 border border-brand/30 rounded-full">
                        <LayoutTemplate size={12} className="text-brand" />
                        <span className="text-[12px] text-brand font-medium">From template{wizardSourceTemplates.length > 1 ? "s" : ""}: {wizardSourceTemplates.join(", ")}</span>
                      </div>
                    </div>
                  )}

                  {/* Step indicator */}
                  <div className="flex items-center justify-center gap-1.5 mb-2">
                    {WIZARD_STEPS.map((s) => (
                      <div key={s} className="flex items-center gap-1.5">
                        <div title={WIZARD_STEP_LABELS[s]} className={`w-6 h-6 rounded-full flex items-center justify-center text-[11px] font-semibold transition-colors ${
                          wizardStep === s
                            ? "bg-brand text-white"
                            : wizardStep > s
                            ? "bg-brand/30 text-brand"
                            : "bg-bg-sidebar text-text-muted"
                        }`}>
                          {wizardStep > s ? <Check size={11} /> : s}
                        </div>
                        {s < WIZARD_STEPS.length && (
                          <div className={`w-4 h-px ${wizardStep > s ? "bg-brand/50" : "bg-surface"}`} />
                        )}
                      </div>
                    ))}
                  </div>
                  <p className="text-center text-[11px] text-text-muted mb-8">
                    Step {wizardStep} of {WIZARD_STEPS.length}: {WIZARD_STEP_LABELS[wizardStep]}
                  </p>

                  {/* ── Step 1: Directory ──────────────────────────────── */}
                  {wizardStep === 1 && (
                    <>
                      <div className="mb-8 text-center">
                        <div className="w-14 h-14 mx-auto mb-4 rounded-full bg-brand/10 border border-brand/30 flex items-center justify-center">
                          <FolderOpen size={24} className="text-brand" strokeWidth={1.5} />
                        </div>
                        <h2 className="text-[16px] font-semibold text-text-base mb-1">Where is this project?</h2>
                        <p className="text-[13px] text-text-muted leading-relaxed">
                          Choose an existing project directory — Automatic will scan it and detect your agents automatically.
                        </p>
                      </div>

                      <div className="space-y-3">
                        <div className="flex gap-2">
                          <input
                            type="text"
                            value={project.directory}
                            onChange={(e) => updateField("directory", e.target.value)}
                            placeholder="/path/to/your/project"
                            className="flex-1 bg-bg-input border border-border-strong/40 hover:border-border-strong focus:border-brand rounded-md px-3 py-2 text-[13px] text-text-base placeholder-text-muted/40 outline-none font-mono transition-colors"
                          />
                          <button
                            onClick={async () => {
                              let selected: string | null = null;
                              try {
                                selected = await invoke<string | null>("open_directory_dialog");
                              } catch (err) {
                                console.error("open_directory_dialog failed:", err);
                              }
                              if (!selected) return;
                              // The name follows via the folder-name effect unless the user edited it.
                              updateField("directory", selected);
                            }}
                            className="px-4 py-2 bg-brand hover:bg-brand-hover text-white text-[13px] font-medium rounded shadow-sm transition-colors whitespace-nowrap"
                          >
                            Browse
                          </button>
                        </div>

                        {project.directory && (
                          <div className="pt-1">
                            <label
                              htmlFor="wizard-project-name"
                              className="block text-[12px] font-medium text-text-base mb-1.5"
                            >
                              Project name
                            </label>
                            <input
                              id="wizard-project-name"
                              type="text"
                              value={newName}
                              onChange={(e) => {
                                setNewName(e.target.value);
                                setNameEdited(true);
                              }}
                              placeholder="my-project"
                              aria-invalid={!wizardNameReady}
                              aria-describedby="wizard-project-name-help"
                              className="w-full bg-bg-input border border-border-strong/40 hover:border-border-strong focus:border-brand rounded-md px-3 py-2 text-[13px] text-text-base placeholder-text-muted/40 outline-none transition-colors"
                            />
                            <div id="wizard-project-name-help" className="mt-1.5 text-[12px] leading-relaxed">
                              {/* An empty name the user has not touched (e.g. directory "/")
                                  only disables Continue; the message waits for an edit. */}
                              {wizardNameFormatProblem !== null && (nameEdited || wizardTrimmedName !== "") ? (
                                <p className="text-danger">{wizardNameFormatProblem}</p>
                              ) : wizardSharedNameNote !== null ? (
                                <p className="text-text-muted">{wizardSharedNameNote}</p>
                              ) : null}
                            </div>
                          </div>
                        )}

                        {project.directory && (
                          <button
                            disabled={wizardDiscovering || !wizardNameReady}
                            onClick={async () => {
                              const dir = project.directory.trim();
                              const name = wizardTrimmedName;
                              if (!dir || !wizardNameReady) return;
                              setError(null);
                              setRegisteredHere(null);
                              setWizardDiscovering(true);
                              let status: { kind: "Available" }
                                | { kind: "RegisteredHere"; name: string; local_key: string }
                                | { kind: "OrphanConfig"; name: string }
                                | null = null;
                              try {
                                status = await invoke("inspect_project_directory", { directory: dir });
                              } catch (err: unknown) {
                                const msg = err instanceof Error ? err.message : String(err);
                                setError(`Failed to inspect directory: ${msg}`);
                                setWizardDiscovering(false);
                                return;
                              }
                              if (status && status.kind === "RegisteredHere") {
                                setError(`This directory is already registered as project '${status.name}'.`);
                                setRegisteredHere({ directory: dir, name: status.name, local_key: status.local_key });
                                setWizardDiscovering(false);
                                return;
                              }
                              if (status && status.kind === "OrphanConfig") {
                                // A failed check still opens the dialog, which says so.
                                const libraryUse = await invoke<ProjectLibraryUse>("preview_project_library_use", {
                                  directory: dir,
                                }).catch(() => null);
                                setWizardDiscovering(false);
                                setOrphanError(null);
                                setOrphanDialog({
                                  directory: dir,
                                  existingName: status.name,
                                  pendingName: name,
                                  libraryUse,
                                });
                                return;
                              }
                              // Available — the spinner stays on for the create flow.
                              setWizardDiscovering(false);
                              await runCreateFromDirectory(dir, name);
                            }}
                            className="w-full flex items-center justify-center gap-2 px-4 py-2.5 bg-brand hover:bg-brand-hover disabled:opacity-50 disabled:cursor-not-allowed text-white text-[13px] font-medium rounded shadow-sm transition-colors"
                          >
                            {wizardDiscovering ? (
                              <><RefreshCw size={13} className="animate-spin" /> Scanning…</>
                            ) : (
                              <><ArrowRight size={13} /> Continue</>
                            )}
                          </button>
                        )}

                        {registeredHere !== null && registeredHere.directory === project.directory.trim() && (
                          <button
                            type="button"
                            onClick={async () => {
                              const key = registeredHere.local_key || registeredHere.name;
                              setRegisteredHere(null);
                              await cancelCreate();
                              setSelectedKey(key);
                            }}
                            className="w-full text-center text-[12px] font-medium text-brand hover:underline"
                          >
                            Open &ldquo;{registeredHere.name}&rdquo; instead
                          </button>
                        )}
                      </div>
                    </>
                  )}

                  {/* ── Step 2: Agents ────────────────────────────────── */}
                  {wizardStep === 2 && (
                    <>
                      <div className="mb-6 text-center">
                        <div className="w-14 h-14 mx-auto mb-4 rounded-full bg-brand/10 border border-brand/30 flex items-center justify-center">
                          <Bot size={24} className="text-brand" strokeWidth={1.5} />
                        </div>
                        <h2 className="text-[16px] font-semibold text-text-base mb-1">Which agents are you using?</h2>
                        <p className="text-[13px] text-text-muted leading-relaxed">
                          {wizardDiscoveredAgents.length > 0
                            ? `We detected ${wizardDiscoveredAgents.length} agent${wizardDiscoveredAgents.length !== 1 ? "s" : ""} in this directory. Other agents below may also come from your defaults or selected templates.`
                            : "No agents were detected. Add the ones you use."}
                        </p>
                      </div>

                      {/* Agent toggle list */}
                      <div className="space-y-2 mb-4 max-h-56 overflow-y-auto custom-scrollbar">
                        {project.agents.map((id, idx) => {
                          const info = availableAgents.find((a) => a.id === id);
                          const isDiscovered = wizardDiscoveredAgents.includes(id);
                          const isDefault = wizardDefaultAgents.includes(id);
                          const templateNames = availableProjectTemplates
                            .filter((tmpl) => selectedProjectTemplates.includes(tmpl.name) && tmpl.agents.includes(id))
                            .map((tmpl) => tmpl.name);
                          return (
                            <div
                              key={id}
                              className="flex items-center gap-3 px-3 py-2.5 bg-bg-input border border-border-strong/40 rounded-lg"
                            >
                              <AgentIcon agentId={id} size={18} />
                              <div className="flex-1 min-w-0">
                                <div className="text-[13px] font-medium text-text-base">{info?.label ?? id}</div>
                                {(isDiscovered || isDefault || templateNames.length > 0) && (
                                  <div className="flex flex-wrap items-center gap-1.5 mt-1">
                                    {isDiscovered && (
                                      <span className="inline-flex items-center px-1.5 py-0.5 rounded-full bg-brand/10 border border-brand/20 text-[10px] font-medium text-brand">
                                        Detected
                                      </span>
                                    )}
                                    {isDefault && (
                                      <span className="inline-flex items-center px-1.5 py-0.5 rounded-full bg-bg-sidebar border border-border-strong/40 text-[10px] font-medium text-text-muted">
                                        Default
                                      </span>
                                    )}
                                    {templateNames.length > 0 && (
                                      <span className="inline-flex items-center px-1.5 py-0.5 rounded-full bg-bg-sidebar border border-border-strong/40 text-[10px] font-medium text-text-base">
                                        {templateNames.length === 1
                                          ? `Template: ${templateNames[0]}`
                                          : `Templates: ${templateNames.join(", ")}`}
                                      </span>
                                    )}
                                  </div>
                                )}
                              </div>
                              <button
                                onClick={() => removeItem("agents", idx)}
                                className="p-1 text-text-muted hover:text-danger hover:bg-surface rounded transition-colors"
                                title="Remove"
                              >
                                <X size={12} />
                              </button>
                            </div>
                          );
                        })}
                        {project.agents.length === 0 && (
                          <p className="text-[12px] text-text-muted italic px-1">No agents selected.</p>
                        )}
                      </div>

                      {/* Add more agents inline */}
                      {(() => {
                        const unaddedAgents = availableAgents.filter((a) => !project.agents.includes(a.id));
                        return unaddedAgents.length > 0 ? (
                          <div className="mt-1">
                            <div className="text-[11px] font-semibold text-text-muted tracking-wider uppercase mb-2">Add agent</div>
                            <div className="space-y-1 max-h-36 overflow-y-auto custom-scrollbar">
                              {unaddedAgents.map((a) => (
                                <button
                                  key={a.id}
                                  onClick={() => addItem("agents", a.id)}
                                  className="w-full flex items-center gap-2.5 px-3 py-2 bg-bg-input hover:bg-bg-sidebar border border-border-strong/40 hover:border-border-strong rounded-md text-left transition-colors"
                                >
                                  <AgentIcon agentId={a.id} size={14} />
                                  <div className="flex-1 min-w-0">
                                    <span className="text-[13px] text-text-base font-medium">{a.label}</span>
                                    {a.description && (
                                      <span className="text-[11px] text-text-muted ml-2">{a.description}</span>
                                    )}
                                  </div>
                                  <Plus size={11} className="text-brand flex-shrink-0" />
                                </button>
                              ))}
                            </div>
                          </div>
                        ) : null;
                      })()}

                      <div className="flex gap-2 mt-6">
                        <button
                          onClick={() => void backToDirectoryStep()}
                          className="flex-1 px-4 py-2.5 bg-bg-sidebar hover:bg-surface text-text-muted hover:text-text-base text-[13px] font-medium rounded transition-colors"
                        >
                          Back
                        </button>
                        <button
                          onClick={() => setWizardStep(3)}
                          className="flex-1 flex items-center justify-center gap-2 px-4 py-2.5 bg-brand hover:bg-brand-hover text-white text-[13px] font-medium rounded shadow-sm transition-colors"
                        >
                          <ArrowRight size={13} /> Continue
                        </button>
                      </div>
                    </>
                  )}

                  {/* ── Step 3: Group ─────────────────────────────────── */}
                  {wizardStep === 3 && (
                    <WizardGroupStep
                      groups={allGroups}
                      loading={wizardGroupsLoading}
                      selected={wizardGroups}
                      onChange={setWizardGroups}
                      onBack={() => setWizardStep(2)}
                      onNext={() => setWizardStep(4)}
                    />
                  )}

                  {/* ── Step 4: Profile ───────────────────────────────── */}
                  {wizardStep === 4 && (
                    <WizardProfileStep
                      profiles={availableProfileData}
                      providedByGroup={profilesProvidedByGroups(wizardGroups, wizardGroupProfiles)}
                      selected={wizardProfiles}
                      onChange={setWizardProfiles}
                      onBack={() => setWizardStep(3)}
                      onNext={() => setWizardStep(5)}
                    />
                  )}

                  {/* ── Step 5: Templates ─────────────────────────────── */}
                  {wizardStep === 5 && (
                    <>
                      <div className="mb-6 text-center">
                        <div className="w-14 h-14 mx-auto mb-4 rounded-full bg-brand/10 border border-brand/30 flex items-center justify-center">
                          <LayoutTemplate size={24} className="text-brand" strokeWidth={1.5} />
                        </div>
                        <h2 className="text-[16px] font-semibold text-text-base mb-1">Apply templates</h2>
                        <p className="text-[13px] text-text-muted leading-relaxed">
                          Optionally select one or more templates to pre-configure skills, MCP servers, and instructions.
                        </p>
                      </div>

                      {availableProjectTemplates.length > 0 ? (
                        <div className="space-y-1 max-h-56 overflow-y-auto custom-scrollbar mb-3">
                          {availableProjectTemplates.map((tmpl) => {
                            const isSelected = selectedProjectTemplates.includes(tmpl.name);
                            return (
                              <button
                                key={tmpl.name}
                                onClick={() => toggleProjectTemplateSelection(tmpl.name)}
                                className={`w-full text-left px-3 py-2.5 rounded-md transition-colors flex items-start gap-2 border ${
                                  isSelected
                                    ? "bg-brand/15 border-brand/40"
                                    : "bg-bg-input border-border-strong/40 hover:border-border-strong hover:bg-bg-sidebar"
                                }`}
                              >
                                <div className="flex-1 min-w-0">
                                  <div className="text-[13px] font-medium text-text-base">{tmpl.name}</div>
                                  {tmpl.description && (
                                    <div className="text-[11px] text-text-muted mt-0.5 truncate">{tmpl.description}</div>
                                  )}
                                  <div className="flex items-center gap-3 mt-1">
                                    {tmpl.agents.length > 0 && (
                                      <span className="text-[10px] text-text-muted flex items-center gap-1">
                                        <Bot size={10} /> {tmpl.agents.length}
                                      </span>
                                    )}
                                    {tmpl.skills.length > 0 && (
                                      <span className="text-[10px] text-text-muted flex items-center gap-1">
                                        <Code size={10} /> {tmpl.skills.length}
                                      </span>
                                    )}
                                    {tmpl.mcp_servers.length > 0 && (
                                      <span className="text-[10px] text-text-muted flex items-center gap-1">
                                        <Server size={10} /> {tmpl.mcp_servers.length}
                                      </span>
                                    )}
                                  </div>
                                </div>
                                {isSelected && (
                                  <Check size={13} className="text-brand flex-shrink-0 mt-0.5" />
                                )}
                              </button>
                            );
                          })}
                        </div>
                      ) : (
                        <div className="mb-5 px-3 py-4 bg-bg-input border border-border-strong/40 rounded-md text-center">
                          <p className="text-[12px] text-text-muted italic">No project templates configured.</p>
                        </div>
                      )}

                      {selectedProjectTemplates.length > 0 && (
                        <button
                          onClick={() => setSelectedProjectTemplates([])}
                          className="flex items-center gap-1.5 text-[12px] text-text-muted hover:text-text-base mb-3 transition-colors"
                        >
                          <X size={11} /> Clear selection ({selectedProjectTemplates.length})
                        </button>
                      )}

                      <WizardNav
                        onBack={() => setWizardStep(4)}
                        onNext={() => setWizardStep(6)}
                        nextLabel={continueLabel(selectedProjectTemplates.length)}
                      />
                    </>
                  )}

                  {/* ── Step 6: Tools ─────────────────────────────────── */}
                  {wizardStep === 6 && (
                    <WizardToolsStep
                      entries={toolEntries}
                      loading={toolEntriesLoading}
                      detected={wizardDetectedTools}
                      selected={project.tools ?? []}
                      onChange={(tools) => setProject({ ...project, tools })}
                      onBack={() => setWizardStep(5)}
                      onNext={() => setWizardStep(7)}
                    />
                  )}

                  {/* ── Step 7: Settings ──────────────────────────────── */}
                  {wizardStep === 7 && (
                    <WizardSettingsStep
                      settings={{
                        mode: project.mode,
                        manage_gitignore: project.manage_gitignore,
                        read_only: project.read_only,
                      }}
                      onChange={(patch) => setProject({ ...project, ...patch })}
                      onBack={() => setWizardStep(6)}
                      onCreate={handleSave}
                    />
                  )}

                </div>
              </div>
            )}

            {/* Tab bar + content (hidden while in new-project setup) */}
            {!isCreating && <>
            {/* A secondary (controls bar) view replaces the primary tab strip. When the view
                has sub-tabs, the close button sits at the end of that sub-tab bar (VEL-503).
                A single-tab view has no sub-tab bar, so it keeps a thin bar holding only the
                close button. */}
            {activeToolName === null && isSecondaryGroup(projectGroup) && !secondaryGroupHasSubTabs(projectGroup) && (
              <div className="flex items-center justify-end px-6 py-1 border-b border-border-strong/40 bg-bg-input/20 flex-shrink-0">
                {secondaryCloseButton}
              </div>
            )}
            {/* Primary group tabs — hidden when a secondary (controls bar) view is active, or when using sidebar layout. */}
            {navLayout === "horizontal" && !(activeToolName === null && isSecondaryGroup(projectGroup)) && (
            <div className="flex flex-shrink-0 items-center gap-0 border-b border-border-strong/35 px-6">
              {PROJECT_GROUPS.map((group) => (
                <button
                  key={group.id}
                  onClick={() => selectGroup(group.id)}
                  className={`relative flex items-center gap-1.5 px-3 py-2 text-[12px] font-medium transition-colors ${
                    activeToolName === null && projectGroup === group.id
                      ? "text-text-base"
                      : "text-text-muted/70 hover:text-text-base"
                  }`}
                >
                  {group.label}
                  {activeToolName === null && projectGroup === group.id && (
                    <span className="absolute bottom-0 left-2 right-2 h-px bg-brand/70" />
                  )}
                </button>
              ))}
              {/* Enabled tools that declare provides_tab get a top-level tab. */}
              {toolEntries.filter((e) =>
                e.provides_tab && (project?.tools ?? []).includes(e.name)
              ).map((entry) => (
                <button
                  key={entry.name}
                  onClick={() => selectTopLevelTool(entry.name)}
                  className={`relative flex items-center gap-1.5 px-3 py-2 text-[12px] font-medium transition-colors ${
                    activeToolName === entry.name
                      ? "text-text-base"
                      : "text-text-muted/70 hover:text-text-base"
                  }`}
                >
                  {entry.display_name}
                  {activeToolName === entry.name && (
                    <span className="absolute bottom-0 left-2 right-2 h-px bg-brand/70" />
                  )}
                </button>
              ))}

            </div>
            )}
            {(() => {
              const isSecondaryActive = activeToolName === null && isSecondaryGroup(projectGroup);
              const bodyContent = (
                <>
            {/* Secondary sub-tabs (only shown when a static group with sub-tabs is active) */}
            {activeToolName === null && projectGroup !== "summary" && (() => {
              const activeGroup =
                PROJECT_GROUPS.find((g) => g.id === projectGroup) ??
                PROJECT_CONTROLS.find((g) => g.id === projectGroup);
              if (!activeGroup || !showsSubTabBar(activeGroup.tabs)) return null;
              return (
                <div className="flex flex-shrink-0 items-center gap-0 border-b border-border-strong/20 bg-bg-input/20 px-6">
                  {activeGroup.tabs.map((tab) => (
                    <button
                      key={tab.id}
                      onClick={() => selectTab(tab.id)}
                      className={`relative flex items-center gap-1.5 px-3 py-1.5 text-[12px] font-medium transition-colors ${
                        projectTab === tab.id
                          ? "text-text-base"
                          : "text-text-muted/70 hover:text-text-base"
                      }`}
                    >
                      {tab.label}
                      {projectTab === tab.id && (
                        <span className="absolute bottom-0 left-2 right-2 h-px bg-brand/50" />
                      )}
                    </button>
                  ))}
                  {isSecondaryActive && (
                    <div className="ml-auto flex items-center">{secondaryCloseButton}</div>
                  )}
                </div>
              );
            })()}

            {/* Tab content */}
            <div ref={editorBody} tabIndex={-1} inert={locked} className="flex min-h-0 flex-1 flex-col outline-none inert:opacity-60">

            {/* ── Project File tab (full-bleed layout) ──────────── */}
            {projectTab === "project_file" && project && (
              <ProjectFilePanel
                project={project}
                setProject={setProject}
                setDirty={setDirty}
                selectedKey={selectedKey}
                projectFiles={projectFiles}
                activeProjectFile={activeProjectFile}
                setActiveProjectFile={setActiveProjectFile}
                projectFileContent={projectFileContent}
                setProjectFileContent={setProjectFileContent}
                projectFileEditing={projectFileEditing}
                setProjectFileEditing={setProjectFileEditing}
                projectFileDirty={projectFileDirty}
                setProjectFileDirty={setProjectFileDirty}
                projectFileSaving={projectFileSaving}
                projectFileGenerating={projectFileGenerating}
                projectFileUpdating={projectFileUpdating}
                agentFeaturesEnabled={agentFeaturesEnabled}
                availableTemplates={availableTemplates}
                showTemplatePicker={showTemplatePicker}
                setShowTemplatePicker={setShowTemplatePicker}
                loadProjectFiles={loadProjectFiles}
                loadProjectFileContent={loadProjectFileContent}
                notifyProjectUpdated={notifyProjectUpdated}
                handleGenerateInstruction={handleGenerateInstruction}
                handleUpdateInstruction={handleUpdateInstruction}
                handleSaveProjectFile={handleSaveProjectFile}
                handleApplyTemplate={handleApplyTemplate}
                setUnifiedSourcePicker={setUnifiedSourcePicker}
              />
            )}

            {/* ── Top-level tool tab panels ──────────────────────── */}
            {activeToolName === "build" && selectedKey && (
              <div className="flex-1 overflow-hidden">
                <Features projectKey={selectedKey} />
              </div>
            )}
            {activeToolName === "dev-servers" && !serversAreaShown && selectedKey && project && (
              <div className="flex-1 overflow-hidden">
                <ServersPanel projectKey={selectedKey} projectDirectory={project.directory} onSendToAgent={onSendToAgent} />
              </div>
            )}
            {/* ── Tools tab (under Configuration) ──────────────────── */}
            {activeToolName === null && projectTab === "tools" && project && (
              <div className="flex-1 overflow-y-auto p-6 custom-scrollbar">
                <div className="space-y-8">
                  <ToolsPanel
                    project={project}
                    toolTab={toolTab}
                    toolEntries={toolEntries}
                    toolEntriesLoading={toolEntriesLoading}
                    loadToolEntries={loadToolEntries}
                    setProject={setProject}
                    setDirty={setDirty}
                    saveProjectSnapshot={saveProjectSnapshot}
                  />
                </div>
              </div>
            )}

            {/* Other tabs (padded container) */}
            {activeToolName === null && projectTab !== "tools" && projectTab !== "project_file" && (
            <div className="flex-1 overflow-y-auto p-6 custom-scrollbar">
              <div className="space-y-8">

                {/* ── Rules tab ─────────────────────────────────────────── */}
                {projectTab === "rules" && project && (
                  <RulesPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    dirty={dirty}
                    pluginLockedRules={pluginLockedRules}
                    profileLocks={profileLocks}
                    availableRules={availableRules}
                    customRuleEditingIdx={customRuleEditingIdx}
                    setCustomRuleEditingIdx={setCustomRuleEditingIdx}
                    customRuleEditName={customRuleEditName}
                    setCustomRuleEditName={setCustomRuleEditName}
                    customRuleEditContent={customRuleEditContent}
                    setCustomRuleEditContent={setCustomRuleEditContent}
                    globalRuleSearch={globalRuleSearch}
                    setGlobalRuleSearch={setGlobalRuleSearch}
                    globalRuleAdding={globalRuleAdding}
                    setGlobalRuleAdding={setGlobalRuleAdding}
                    globalRuleContentCache={globalRuleContentCache}
                    syncStatus={syncStatus}
                    handleSave={handleSave}
                    onPromoteCustomRule={handlePromoteCustomRule}
                    onNavigateToRule={onNavigateToRule}
                  />
                )}

                {/* ── Commands tab ─────────────────────────────────────────── */}
                {projectTab === "commands" && project && (
                  <CommandsPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    dirty={dirty}
                    syncStatus={syncStatus}
                    handleSave={handleSave}
                    customCommandEditingIdx={customCommandEditingIdx}
                    setCustomCommandEditingIdx={setCustomCommandEditingIdx}
                    customCommandEditName={customCommandEditName}
                    setCustomCommandEditName={setCustomCommandEditName}
                    customCommandEditContent={customCommandEditContent}
                    setCustomCommandEditContent={setCustomCommandEditContent}
                    availableUserCommands={availableUserCommands}
                    profileLocks={profileLocks}
                    userCommandAdding={userCommandAdding}
                    setUserCommandAdding={setUserCommandAdding}
                    userCommandSearch={userCommandSearch}
                    setUserCommandSearch={setUserCommandSearch}
                    expandedCommandId={expandedCommandId}
                    setExpandedCommandId={setExpandedCommandId}
                    expandedCommandContent={expandedCommandContent}
                    setExpandedCommandContent={setExpandedCommandContent}
                    expandedCommandError={expandedCommandError}
                    setExpandedCommandError={setExpandedCommandError}
                    expandedCommandLoading={expandedCommandLoading}
                    setExpandedCommandLoading={setExpandedCommandLoading}
                    onNavigateToCommand={onNavigateToCommand}
                  />
                )}

                {/* ── Hooks tab ────────────────────────────────────────────── */}
                {projectTab === "hooks" && project && (
                  <HooksPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    dirty={dirty}
                    syncStatus={syncStatus}
                    handleSave={handleSave}
                    availableAgents={availableAgents}
                    availableHooks={availableHooks}
                    profileLocks={profileLocks}
                    hookAdding={hookAdding}
                    setHookAdding={setHookAdding}
                    hookSearch={hookSearch}
                    setHookSearch={setHookSearch}
                    selectTab={selectTab}
                  />
                )}

                {/* ── Agents tab (custom_agents) ───────────────────────────── */}
                {projectTab === "custom_agents" && project && (
                  <CustomAgentsPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    dirty={dirty}
                    syncStatus={syncStatus}
                    handleSave={handleSave}
                    customAgentEditingIdx={customAgentEditingIdx}
                    setCustomAgentEditingIdx={setCustomAgentEditingIdx}
                    customAgentEditName={customAgentEditName}
                    setCustomAgentEditName={setCustomAgentEditName}
                    customAgentEditContent={customAgentEditContent}
                    setCustomAgentEditContent={setCustomAgentEditContent}
                    availableUserAgents={availableUserAgents}
                    profileLocks={profileLocks}
                    userAgentAdding={userAgentAdding}
                    setUserAgentAdding={setUserAgentAdding}
                    userAgentSearch={userAgentSearch}
                    setUserAgentSearch={setUserAgentSearch}
                    userAgentDropdownRef={userAgentDropdownRef}
                  />
                )}

                {/* ── Summary tab ──────────────────────────────────────── */}
                {projectTab === "summary" && project && (
                  <SummaryPanel
                    project={project}
                    projectKey={selectedKey}
                    isCreating={isCreating}
                    memories={selectedMemories}
                    projectFiles={projectFiles}
                    linkDocEntries={linkDocEntries}
                    recsDisplayCount={recsDisplayCount}
                    activityEntries={activityEntries}
                    loadingActivity={loadingActivity}
                    activityLoadFailed={activityLoadFailed}
                    loadingMemories={loadingMemories}
                    memoriesLoadFailed={memoriesLoadFailed}
                    driftReport={driftReport}
                    driftCheckFailed={driftCheckError !== null}
                    availableAgents={availableAgents}
                    selectTab={selectTab}
                    updateField={updateField}
                    actions={summaryActions}
                  />
                )}

                {/* ── Details tab ──────────────────────────────────────── */}
                 {/* ── Agents tab ───────────────────────────────────────── */}
                {projectTab === "agents" && project && (
                  <AgentsPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    availableAgents={availableAgents}
                    profileLocks={profileLocks}
                    addItem={addItem}
                    handleRemoveAgent={handleRemoveAgent}
                  />
                )}

                {/* ── Skills tab ───────────────────────────────────────── */}
                {projectTab === "skills" && project && (
                  <SkillsPanel
                    project={project}
                    setProject={setProject}
                    selectedKey={selectedKey}
                    setProjectDetailsMap={setProjectDetailsMap}
                    setDirty={markDirty}
                    setSyncStatus={setSyncStatus}
                    setError={setError}
                    markSynced={markSynced}
                    customSkillEditingIdx={customSkillEditingIdx}
                    setCustomSkillEditingIdx={setCustomSkillEditingIdx}
                    customSkillEditName={customSkillEditName}
                    setCustomSkillEditName={setCustomSkillEditName}
                    customSkillEditContent={customSkillEditContent}
                    setCustomSkillEditContent={setCustomSkillEditContent}
                    availableSkills={availableSkills}
                    pluginLockedSkills={pluginLockedSkills}
                    profileLocks={profileLocks}
                    addItem={addItem}
                    addSkills={addSkills}
                    removeItem={removeItem}
                    loadAvailableSkills={loadAvailableSkills}
                    notifyProjectUpdated={notifyProjectUpdated}
                    aiSkillsSuggestions={aiSkillsSuggestions}
                    aiSkillsLoading={aiSkillsLoading}
                    handleSuggestSkills={handleSuggestSkills}
                    removeRecommendation={removeRecommendation}
                    onNavigateToSkill={onNavigateToSkill}
                    onNavigateToSkillStore={onNavigateToSkillStore}
                    onNavigateToSkillStoreWithResult={onNavigateToSkillStoreWithResult}
                  />
                )}

                {/* ── Integrations tab ─────────────────────────────────── */}
                {projectTab === "integrations" && project && selectedKey && !isCreating && (
                  <IntegrationsPanel
                    key={selectedKey}
                    project={project}
                    projectKey={selectedKey}
                    integrations={integrations}
                    readOnly={readOnly}
                    archived={archived}
                    dirty={dirty || projectFileDirty}
                    onOpenInLibrary={onNavigateToIntegration}
                    onOpenInDiscover={onNavigateToDiscoverIntegration}
                  />
                )}

                {/* ── MCP Servers tab ──────────────────────────────────── */}
                {projectTab === "mcp_servers" && project && (
                  <McpServersPanel
                    project={project}
                    availableAgents={availableAgents}
                    availableMcpServers={availableMcpServers.filter((name) => {
                      // Another project's server is not offered here, nor one
                      // this checkout has not accepted: the id can be copied.
                      const owner = mcpServerScopes[name];
                      if (owner === undefined) return true;
                      const pending = project.pending_project_mcp_servers ?? [];
                      return !!project.id && owner === project.id && !pending.includes(name);
                    })}
                    mcpServerScopes={mcpServerScopes}
                    serverTitles={serverTitles}
                    projectKey={selectedKey}
                    onMcpServersChanged={loadAvailableMcpServers}
                    onProjectServersAccepted={async () => {
                      if (!selectedKey) return;
                      await refreshCheckoutDecisions(selectedKey);
                      // As the notice does: sync now unless edits are unsaved,
                      // so the accepted servers reach the agent files.
                      if (!readOnly && !archived && !dirty && !projectFileDirty) handleSync();
                    }}
                    profileLocks={profileLocks}
                    addItem={addItem}
                    removeItem={removeItem}
                    isMcpServerEnabled={isMcpServerEnabled}
                    toggleMcpServerEnabled={toggleMcpServerEnabled}
                    aiMcpSuggestions={aiMcpSuggestions}
                    aiMcpLoading={aiMcpLoading}
                    handleSuggestMcpServers={handleSuggestMcpServers}
                    removeRecommendation={removeRecommendation}
                    onNavigateToMcpServer={onNavigateToMcpServer}
                    onNavigateToDiscoverMcp={onNavigateToDiscoverMcp}
                  />
                )}

                {/* ── Documentation: Files & Dirs tab ─────────────── */}
                {projectTab === "docs_files" && project && (
                  <DocsArea projectDocs={projectDocs} hasFolder={Boolean(project.directory)} onRetry={() => selectedKey && void loadDocs(selectedKey)}>
                    <DocsFilesPanel
                      project={project}
                      fileDocEntries={fileDocEntries}
                      showDocPathForm={docDrafts.path.open}
                      setShowDocPathForm={(open) => changeDocDrafts((d) => ({ path: { ...d.path, open } }))}
                      docNewPath={docDrafts.path.path}
                      setDocNewPath={setDocPath}
                      docNewPathSummary={docDrafts.path.summary}
                      setDocNewPathSummary={(summary) => changeDocDrafts((d) => ({ path: { ...d.path, summary } }))}
                      handleAddDocPath={handleAddDocPath}
                      handleBrowseDocPath={handleBrowseDocPath}
                      handleBrowseDocFile={handleBrowseDocFile}
                      removeDocEntry={removeDocEntry}
                    />
                  </DocsArea>
                )}

                 {/* ── Documentation: Links tab ─────────────────────── */}
                 {projectTab === "docs_links" && project && (
                   <DocsArea projectDocs={projectDocs} hasFolder={Boolean(project.directory)} onRetry={() => selectedKey && void loadDocs(selectedKey)}>
                     <DocsLinksPanel
                       project={project}
                       linkDocEntries={linkDocEntries}
                       showDocLinkForm={docDrafts.link.open}
                       setShowDocLinkForm={(open) => changeDocDrafts((d) => ({ link: { ...d.link, open } }))}
                       docNewLinkUrl={docDrafts.link.url}
                       setDocNewLinkUrl={(url) => changeDocDrafts((d) => ({ link: { ...d.link, url } }))}
                       docNewLinkLabel={docDrafts.link.label}
                       setDocNewLinkLabel={(label) => changeDocDrafts((d) => ({ link: { ...d.link, label } }))}
                       handleAddDocLink={handleAddDocLink}
                       removeDocEntry={removeDocEntry}
                       handleExternalLinkClick={handleExternalLinkClick}
                     />
                   </DocsArea>
                 )}

                {/* ── Documentation: Notes tab ─────────────────────── */}
                {projectTab === "docs_notes" && project && (
                  <DocsArea projectDocs={projectDocs} hasFolder={Boolean(project.directory)} onRetry={() => selectedKey && void loadDocs(selectedKey)}>
                    <DocsNotesPanel
                      project={project}
                      docs={projectDocs.docs ?? {}}
                      note={docDrafts.note}
                      editNote={(content) => changeDocDrafts((d) => (d.note ? { note: { ...d.note, content, dirty: true } } : {}))}
                      docNoteSaving={docDrafts.noteSaving}
                      docNewNoteCreating={docDrafts.newNote.open}
                      setDocNewNoteCreating={(open) => changeDocDrafts((d) => ({ newNote: { ...d.newNote, open } }))}
                      docNewNoteName={docDrafts.newNote.name}
                      setDocNewNoteName={(name) => changeDocDrafts((d) => ({ newNote: { ...d.newNote, name } }))}
                      createDocNote={createDocNote}
                      loadDocNote={loadDocNote}
                      saveDocNote={saveDocNote}
                      removeDocEntry={removeDocEntry}
                    />
                  </DocsArea>
                )}

                {/* ── Contexts tab ─────────────────────────────────── */}
                {projectTab === "contexts" && project && (
                  <ContextsPanel
                    project={project}
                    setProject={setProject}
                    dirty={dirty}
                    setDirty={markDirty}
                    isCreating={isCreating}
                    selectedKey={selectedKey}
                    reloadProject={reloadProject}
                    onUnsavedAttach={noteUnsavedAttach}
                    onNavigateToGroup={onNavigateToGroup}
                    onNavigateToContexts={onNavigateToContexts}
                  />
                )}

                {/* ── Memory tab ──────────────────────────────────── */}
                {projectTab === "memory" && selectedKey && (
                  <MemoryPanel
                    projectKey={selectedKey}
                    project={project}
                    memories={selectedMemories}
                    loadingMemories={loadingMemories}
                    reloadMemories={async (projectKey) => {
                      await loadMemories(projectKey);
                      await loadActivity(projectKey);
                    }}
                    onError={setError}
                    onDraftSession={
                      agentSessionsEnabled === true && onShowAgentSessions
                        ? (prompt) => {
                            startDraft(selectedKey, prompt);
                            onShowAgentSessions();
                          }
                        : undefined
                    }
                  />
                )}

                {/* ── Activity tab ─────────────────────────────────── */}
                {projectTab === "activity" && selectedKey && (
                  <ActivityPanel
                    projectKey={selectedKey}
                    activityPageEntries={activityPageEntries}
                    activityPage={activityPage}
                    activityTotalCount={activityTotalCount}
                    loadingActivityPage={loadingActivityPage}
                    reloadActivityPage={loadActivityPage}
                  />
                )}

                {/* ── Recommendations tab ──────────────────────────── */}
                {projectTab === "recommendations" && (
                  <RecommendationsPanel
                    project={project}
                    normalRecs={normalRecs}
                    aiSkillsRollupCount={aiSkillsRollupCount}
                    aiMcpRollupCount={aiMcpRollupCount}
                    recsDisplayCount={recsDisplayCount}
                    aiRecsLoading={aiRecsLoading}
                    aiRecsLastRunAt={aiRecsLastRunAt}
                    handleUpdateAiRecommendations={handleUpdateAiRecommendations}
                    handleDismissRecommendation={handleDismissRecommendation}
                    removeRecommendation={removeRecommendation}
                    addItem={addItem}
                    selectTab={selectTab}
                    onNavigateToSkillStore={onNavigateToSkillStore}
                    onNavigateToSkillStoreWithResult={onNavigateToSkillStoreWithResult}
                    onNavigateToDiscoverMcp={onNavigateToDiscoverMcp}
                  />
                )}

                {/* ── Groups tab ───────────────────────────────────── */}
                {projectTab === "groups" && selectedKey && (
                  <GroupsPanel
                    projectKey={selectedKey}
                    projectGroupMemberships={projectGroupMemberships}
                    joinedGroups={project?.local_confirmed_groups ?? []}
                    allGroups={allGroups}
                    loadingGroups={loadingGroups}
                    reloadGroups={loadGroups}
                    onAddToGroup={handleAddToGroup}
                    onJoinGroup={handleJoinGroup}
                    onRemoveFromGroup={handleRemoveFromGroup}
                    onRemoveFromAllGroups={handleRemoveFromAllGroups}
                    onNavigateToGroup={onNavigateToGroup}
                  />
                )}

                {/* ── Profiles tab ─────────────────────────────────── */}
                {projectTab === "profiles" && project && (
                  <ProfilesPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    isCreating={isCreating}
                    selectedKey={selectedKey}
                    availableProfiles={availableProfiles}
                    readOnly={readOnly}
                    unjoinedGroupProfiles={unjoinedGroupProfiles}
                    reloadProject={reloadProject}
                    onNavigateToGroup={onNavigateToGroup}
                  />
                )}

                {/* ── Settings tab ─────────────────────────────────────── */}
                {projectTab === "settings" && (
                  <SettingsPanel
                    project={project}
                    setProject={setProject}
                    setDirty={markDirty}
                    onReadOnlyChange={handleReadOnlyChange}
                    onArchivedChanged={async (missing) => {
                      if (selectedKey) await afterArchivedChange(selectedKey, missing);
                    }}
                    hasUnsavedChanges={dirty || projectFileDirty}
                    projectKey={selectedKey}
                    onCheckoutChanged={async () => {
                      if (!selectedKey) return;
                      await refreshCheckoutDecisions(selectedKey);
                      await refreshProblemsReport(selectedKey);
                    }}
                    onNavigateToGroup={onNavigateToGroup}
                    checksVersion={problemsReport}
                  />
                )}

              </div>
            </div>
            )}
            </div>
                </>
              );
              if (navLayout === "sidebar" && !isSecondaryActive) {
                return (
                  <div className="flex-1 flex min-h-0">
                    <aside className="w-[168px] flex-shrink-0 border-r border-border-strong/35 bg-bg-input/10 py-2 overflow-y-auto">
                      <nav className="flex flex-col gap-0.5 px-2">
                        {PROJECT_GROUPS.map((group) => (
                          <button
                            key={group.id}
                            onClick={() => selectGroup(group.id)}
                            className={`relative flex items-center gap-1.5 pl-3 pr-2 py-1.5 text-[12px] font-medium rounded transition-colors text-left ${
                              activeToolName === null && projectGroup === group.id
                                ? "bg-bg-input text-text-base"
                                : "text-text-muted/80 hover:text-text-base hover:bg-bg-input/60"
                            }`}
                          >
                            {activeToolName === null && projectGroup === group.id && (
                              <span className="absolute left-0 top-1.5 bottom-1.5 w-0.5 bg-brand rounded-r" />
                            )}
                            {group.label}
                          </button>
                        ))}
                        {toolEntries.filter((e) =>
                          e.provides_tab && (project?.tools ?? []).includes(e.name)
                        ).map((entry) => (
                          <button
                            key={entry.name}
                            onClick={() => selectTopLevelTool(entry.name)}
                            className={`relative flex items-center gap-1.5 pl-3 pr-2 py-1.5 text-[12px] font-medium rounded transition-colors text-left ${
                              activeToolName === entry.name
                                ? "bg-bg-input text-text-base"
                                : "text-text-muted/80 hover:text-text-base hover:bg-bg-input/60"
                            }`}
                          >
                            {activeToolName === entry.name && (
                              <span className="absolute left-0 top-1.5 bottom-1.5 w-0.5 bg-brand rounded-r" />
                            )}
                            {entry.display_name}
                          </button>
                        ))}
                      </nav>
                    </aside>
                    <div className="flex-1 flex flex-col min-w-0 min-h-0">
                      {bodyContent}
                    </div>
                  </div>
                );
              }
              return bodyContent;
            })()}
            </>}

            {/* ── Project controls bar (Configuration, Insights, Activity, Memory) — pinned to bottom ── */}
            {!isCreating && (
              <div className="flex items-center justify-end gap-0 px-6 border-t border-border-strong/20 bg-bg-input/20 flex-shrink-0">
                {PROJECT_CONTROLS.map((ctrl) => (
                  <button
                    key={ctrl.id}
                    onClick={() => selectGroup(ctrl.id)}
                    className={`px-3 py-1.5 text-[12px] font-medium transition-colors relative flex items-center gap-1.5 ${
                      activeToolName === null && projectGroup === ctrl.id
                        ? "text-text-base"
                        : "text-text-muted hover:text-text-base"
                    }`}
                  >
                    {ctrl.label}
                    {ctrl.id === "insights" && recsDisplayCount > 0 && (
                      <span className="text-[11px] tabular-nums text-text-muted/50 leading-none">
                        {recsDisplayCount}
                      </span>
                    )}
                    {activeToolName === null && projectGroup === ctrl.id && (
                      <span className="absolute top-0 left-0 right-0 h-[2px] bg-brand rounded-b" />
                    )}
                  </button>
                ))}
              </div>
            )}
            </div>
            )}
            {areaShownWhileLoading && readError !== null && (
              <div className="flex-shrink-0 px-6 py-2">
                <ErrorNote
                  message={`The settings of ${openName} could not be read: ${readError}`}
                  onRetry={() => void selectProject(selectedKey)}
                />
              </div>
            )}
            {areaContent !== undefined && <div className="flex-1 min-h-0">{areaContent}</div>}
          </div>
        ) : (
          // Loading: SEAM 1 (selectProject) or SEAM 2 (startCreate) will
          // populate `project` shortly. Render an empty pane to avoid flashing
          // the old "No Project Selected" empty state — the router now owns
          // the no-selection screen (ProjectsOverview). A project that is
          // locked says so, and one that could not be read says why.
          openKey !== null && (
            <>
              {readError !== null && topBarAccessory && (
                <div className="flex h-11 flex-shrink-0 items-center border-b border-border-strong/40 px-4 ui2:border-line ui2:px-2">
                  {topBarAccessory}
                </div>
              )}
              <ProjectLockNotice projectKey={openKey} change={integrationChange} />
              {!locked && (readError === null ? (
                <p role="status" className="px-6 pt-4 text-[13px] text-text-muted">Loading {openName}…</p>
              ) : (
                <ProjectReadFailure
                  name={openName}
                  error={readError}
                  onRetry={() => void selectProject(openKey)}
                  onRemove={() => void handleRemove(openKey, openName)}
                />
              ))}
            </>
          )
        )}
      </div>
    </div>

    {!locked && <>
    {/* ── Drift diff modal ─────────────────────────────────────────────── */}
    {driftDiffFile && (
      <DriftDiffModal
        file={driftDiffFile.file}
        agentLabel={driftDiffFile.agentLabel}
        projectKey={selectedKey ?? undefined}
        onClose={() => setDriftDiffFile(null)}
        onResolved={handleDriftResolved}
      />
    )}

    {/* ── Instruction file conflict modal ──────────────────────────────── */}
    {instructionConflict && selectedKey && (
      <InstructionConflictModal
        conflict={instructionConflict}
        projectKey={selectedKey}
        onAdopt={() => handleAdoptInstructionFile(instructionConflict.filename)}
        onOverwrite={() => handleOverwriteInstructionFile(instructionConflict.filename)}
        onClose={() => setInstructionConflict(null)}
      />
    )}

    {/* ── Project custom asset conflict modal ──────────────────────────── */}
    {customAssetConflict && selectedKey && (
      <CustomAssetConflictModal
        conflict={customAssetConflict}
        onAdopt={() => handleAdoptCustomAsset(customAssetConflict.kind, customAssetConflict.name)}
        onOverwrite={() => handleOverwriteCustomAsset(customAssetConflict.kind, customAssetConflict.name)}
        onClose={() => setCustomAssetConflict(null)}
      />
    )}

    {agentRemoval && (
      <RemoveAgentModal
        agentLabel={agentRemoval.agentLabel}
        hasDirectory={agentRemoval.hasDirectory}
        preview={agentRemoval.preview}
        previewError={agentRemoval.previewError}
        busy={agentRemoval.busy}
        onChoose={confirmRemoveAgent}
        onClose={() => setAgentRemoval(null)}
      />
    )}

    {rebuildPreview && (
      <RebuildConfirmationModal
        preview={rebuildPreview}
        busy={rebuildBusy}
        onConfirm={confirmRebuild}
        onClose={() => {
          if (!rebuildBusy) {
            setRebuildPreview(null);
            setSyncStatus(null);
          }
        }}
      />
    )}

    {orphanDialog && (
      <OrphanConfigDialog
        directory={orphanDialog.directory}
        existingName={orphanDialog.existingName}
        libraryUse={orphanDialog.libraryUse}
        busy={orphanBusy}
        error={orphanError}
        onImport={handleOrphanImport}
        onStartFresh={handleOrphanStartFresh}
        onCancel={handleOrphanCancel}
      />
    )}

    {unifiedSourcePicker && selectedKey && (
      <SwitchToUnifiedModal
        candidates={unifiedSourcePicker}
        busy={unifiedSourcePickerBusy}
        onConfirm={async (filename) => {
          if (!project) {
            return;
          }
          setUnifiedSourcePickerBusy(true);
          try {
            await invoke("switch_to_unified_mode", {
              name: selectedKey,
              sourceFilename: filename,
            });
            setProject({
              ...project,
              instruction_mode: "unified",
              updated_at: new Date().toISOString(),
            });
            setDirty(false);
            await loadProjectFiles(selectedKey);
            notifyProjectUpdated();
            setUnifiedSourcePicker(null);
          } catch (e) {
            console.error("switch_to_unified_mode failed", e);
          } finally {
            setUnifiedSourcePickerBusy(false);
          }
        }}
        onClose={() => { if (!unifiedSourcePickerBusy) setUnifiedSourcePicker(null); }}
      />
    )}

    {/* Apply-template modal */}
    {showProjectTemplatePicker && project && !isCreating && (
      <ApplyProjectTemplateModal
        templates={[...availableProjectTemplates].sort((a, b) => a.name.localeCompare(b.name))}
        selected={templateApplySelection}
        onSelect={setTemplateApplySelection}
        onCancel={() => {
          setShowProjectTemplatePicker(false);
          setTemplateApplySelection(null);
          setTemplateApplyResult(null);
        }}
        onConfirm={() => {
          if (!templateApplySelection) return;
          applyProjectTemplate(templateApplySelection);
        }}
        result={templateApplyResult}
        onAcknowledge={() => {
          setShowProjectTemplatePicker(false);
          setTemplateApplySelection(null);
          setTemplateApplyResult(null);
        }}
      />
    )}

    {/* Attach-profile modal */}
    {showAttachProfilePicker && project && !isCreating && selectedKey && (
      <AttachProfileModal
        profiles={[...availableProfileData].sort((a, b) => a.name.localeCompare(b.name))}
        attached={project.profiles ?? []}
        selected={profileAttachSelection}
        onSelect={setProfileAttachSelection}
        onCancel={() => {
          setShowAttachProfilePicker(false);
          setProfileAttachSelection(null);
        }}
        onConfirm={async () => {
          if (!profileAttachSelection || !selectedKey) return;
          try {
            await invoke("attach_profile_to_project", {
              projectName: selectedKey,
              profileName: profileAttachSelection,
            });
            await reloadProject(selectedKey);
          } catch (err) {
            setError(`Failed to attach profile "${profileAttachSelection}": ${err}`);
          } finally {
            setShowAttachProfilePicker(false);
            setProfileAttachSelection(null);
          }
        }}
      />
    )}
    </>}

    </>
  );
}

