/**
 * Projects page — thin router between the Workspace front page (the
 * project overview) and an open project, which shows its Settings area
 * (the editor) or its Sessions area (see `./projects/ProjectAreas`).
 *
 * Phase 2D split (docs/projects-phase2-refactor.md): list + selection state
 * + cross-project effects live here; everything else lives in
 * `./projects/editor/ProjectEditor`. The editor is mounted on demand so its
 * ~7k lines of state are only realised while a project is selected or being
 * created.
 */
import { useEffect, useLayoutEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ProjectsOverview } from "./projects/overview/ProjectsOverview";
import ProjectAreas from "./projects/ProjectAreas";
import SessionsStrip from "./projects/overview/SessionsStrip";
import type { Project, ProjectTemplate, ProjectSummary } from "./projects/types";
import { driftChecked, isDrifted } from "./projects/helpers";
import { useDriftSweep } from "./projects/useDriftSweep";
import { trackProjectCreated, trackProjectSynced } from "../../lib/analytics";
import { ProjectDiscoveryDialog } from "../../components/ProjectDiscoveryDialog";
import { announceAddedProjects, type AddedProject } from "../../components/ProjectDiscovery";
import { isArchived, loadProjectSummaries, projectKeyOf, projectNameForKey, resolveProjectKey } from "../../lib/projectIdentity";
import { PROJECT_ORDER_STORAGE_KEY, SELECTED_PROJECT_STORAGE_KEY } from "../../lib/projectStorageMigration";
import { countSessions, sessionsForProject, sessionsForProjects, type SessionCounts, type SessionSummary } from "../../lib/agentSessions";
import { useScopeProjectKeysState } from "../../lib/sessionScope";
import type { ProjectEditorTab } from "../../lib/contextRail";
import { DEFAULT_PROJECT_AREA, type ProjectArea } from "../../lib/projectAreas";
import { useAgentSessionsEnabled } from "../../lib/agentSessionsSetting";
import { useAgentSessions } from "../utilities/agent-sessions/AgentSessionsProvider";

interface ProjectsProps {
  /** Increment to navigate back to the projects list (deselects any open project). */
  resetKey?: number;
  /** local_key of the project to open. A name is resolved too (orphan rows). */
  initialProject?: string | null;
  onInitialProjectConsumed?: () => void;
  /** When set, switch to this project tab immediately after selecting the project. */
  initialProjectTab?: string | null;
  onInitialProjectTabConsumed?: () => void;
  onNavigateToSkill?: (skillName: string) => void;
  onNavigateToMcpServer?: (serverName: string) => void;
  onNavigateToSkillStore?: (skillId: string) => void;
  onNavigateToSkillStoreWithResult?: (result: { id: string; name: string; source: string; installs: number }) => void;
  onNavigateToDiscoverMcp?: (slug: string) => void;
  onNavigateToGroup?: (groupName: string) => void;
  onNavigateToCommand?: (commandId: string) => void;
  onNavigateToRule?: (ruleId: string) => void;
  onNavigateToContexts?: () => void;
  /** The area the open project shows. Settings when unset. */
  projectArea?: ProjectArea;
  /**
   * Opens a project on an area, at an editor tab for Settings when given.
   * Session links (cards, the front page strip, the switcher) need it; when
   * unset, nothing about sessions shows.
   */
  onOpenProjectArea?: (projectKey: string, area: ProjectArea, tab?: ProjectEditorTab) => void;
  /** Opens the All sessions view of every project, from the front page strip with no group filter. */
  onShowAllSessions?: () => void;
  /** Opens the Sessions view of the page's scope (`filterGroup`), from the switcher and from the strip of a group or Other Projects. */
  onShowScopeSessions?: () => void;
  /** Opens the Agent Map of the page's scope (`filterGroup`), from the switcher. */
  onShowScopeMap?: () => void;
  /** Opens the Pull Requests view of the page's scope (`filterGroup`), from the switcher. Unset while the GitHub plugin is off. */
  onShowScopePulls?: () => void;
  /** Every saved agent session, read once by the app. Null while not read or while agents are off. */
  sessions?: readonly SessionSummary[] | null;
  /** When set, opens the new project wizard at step 3 with this template pre-selected. */
  initialCreateWithTemplate?: string | null;
  onInitialCreateWithTemplateConsumed?: () => void;
  /** When set, filters the overview to show only projects in this group. */
  filterGroup?: string | null;
  /** Called with the open project's local_key whenever it changes, including to null when returning to the overview. */
  onActiveProjectChange?: (projectKey: string | null) => void;
}

const LAST_PROJECT_KEY = SELECTED_PROJECT_STORAGE_KEY;
const PROJECT_ORDER_KEY = PROJECT_ORDER_STORAGE_KEY;

/**
 * Add several projects to a group in one write, then sync each member once.
 * Every member's peer list changes when the group does. Throws when the
 * group cannot be read or saved.
 */
export async function addProjectsToGroup(groupName: string, projectKeys: string[]): Promise<void> {
  const raw: string = await invoke("read_group", { name: groupName });
  const group = JSON.parse(raw) as { projects: string[]; updated_at?: string };
  const fresh = projectKeys.filter((k) => !group.projects.includes(k));
  if (fresh.length === 0) return;
  group.projects.push(...fresh);
  group.updated_at = new Date().toISOString();
  await invoke("save_group", { name: groupName, data: JSON.stringify(group), joining: fresh });
  for (const name of group.projects) {
    invoke("sync_project", { name }).catch((e: unknown) => {
      console.warn(`Group sync: could not sync project '${name}':`, e);
    });
  }
  window.dispatchEvent(new CustomEvent("groups-updated"));
}

export default function Projects({
  resetKey,
  initialProject = null,
  onInitialProjectConsumed,
  initialProjectTab = null,
  onInitialProjectTabConsumed,
  onNavigateToSkill,
  onNavigateToMcpServer,
  onNavigateToSkillStore,
  onNavigateToSkillStoreWithResult,
  onNavigateToDiscoverMcp,
  onNavigateToGroup,
  onNavigateToCommand,
  onNavigateToRule,
  onNavigateToContexts,
  projectArea = DEFAULT_PROJECT_AREA,
  onOpenProjectArea,
  onShowAllSessions,
  onShowScopeSessions,
  onShowScopeMap,
  onShowScopePulls,
  sessions = null,
  initialCreateWithTemplate = null,
  onInitialCreateWithTemplateConsumed,
  filterGroup = null,
  onActiveProjectChange,
}: ProjectsProps = {}) {
  // ── List state ────────────────────────────────────────────────────────────
  // Every map and list below is keyed by the project's local_key.
  const [summaries, setSummaries] = useState<ProjectSummary[]>([]);
  const [projects, setProjects] = useState<string[]>([]);
  const [projectsLoading, setProjectsLoading] = useState(true);
  const [projectDetailsMap, setProjectDetailsMap] = useState<Map<string, Project>>(new Map());
  const [syncAllStatus, setSyncAllStatus] = useState<"idle" | "syncing">("idle");

  // ── Selection / wizard state ─────────────────────────────────────────────
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  /** Resolved templates seeded into the wizard via initialCreateWithTemplate. */
  const [createFromTemplates, setCreateFromTemplates] = useState<ProjectTemplate[] | null>(null);
  /** The group the user was viewing when they clicked Add Project, so the wizard can start with it. */
  const [createInGroup, setCreateInGroup] = useState<string | null>(null);

  // Report the currently open project up to the parent (drives sidebar
  // highlighting and the session list's project). A layout effect, so the
  // parent's update lands before the browser paints: with a plain effect,
  // one frame showed the new project over the previous project's sessions.
  useLayoutEffect(() => {
    onActiveProjectChange?.(selectedKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedKey]);

  // ── Legacy localStorage migration ────────────────────────────────────────
  useEffect(() => {
    const legacyKeys = [
      ["nexus.projects.selected", LAST_PROJECT_KEY],
      ["nexus.projects.order", PROJECT_ORDER_KEY],
    ];
    for (const [oldKey, newKey] of legacyKeys) {
      const val = localStorage.getItem(oldKey);
      if (val) {
        localStorage.setItem(newKey, val);
        localStorage.removeItem(oldKey);
      }
    }
  }, []);

  // ── Project list loader ──────────────────────────────────────────────────
  /**
   * Order project keys by the stored order, then the rest by name. The
   * stored order holds keys (see `projectStorageMigration.ts`).
   */
  const applyStoredOrder = (list: ProjectSummary[]): string[] => {
    const byName = [...list].sort((a, b) => a.name.localeCompare(b.name)).map(projectKeyOf);
    try {
      const stored = localStorage.getItem(PROJECT_ORDER_KEY);
      if (!stored) return byName;
      const order: string[] = JSON.parse(stored);
      const known = new Set(byName);
      const ordered = order.filter((k) => known.has(k));
      const placed = new Set(ordered);
      return [...ordered, ...byName.filter((k) => !placed.has(k))];
    } catch {
      return byName;
    }
  };

  const loadProjects = async (): Promise<void> => {
    try {
      const result = await loadProjectSummaries();
      setSummaries(result);
      const ordered = applyStoredOrder(result);
      setProjects(ordered);
      const entries = await Promise.all(
        ordered.map(async (key) => {
          try {
            const raw: string = await invoke("read_project", { name: key });
            return [key, JSON.parse(raw) as Project] as const;
          } catch {
            return null;
          }
        }),
      );
      setProjectDetailsMap(new Map(entries.filter(Boolean) as [string, Project][]));
    } catch {
      // Failing the list load is surfaced via the empty grid; no global error UI here.
    } finally {
      setProjectsLoading(false);
    }
  };

  // Initial list load
  useEffect(() => {
    void loadProjects();
  }, []);

  // Read-only and archived projects are never synced, so drift is not
  // checked for them.
  const readOnlyKeys = useMemo(
    () => new Set(summaries.filter((s) => s.read_only === true || isArchived(s)).map(projectKeyOf)),
    [summaries],
  );

  // ── Drift sweep for all projects (overview badges and health bar) ───────
  // Throttled to once every 5 minutes across visits (VEL-505). Sync, save and
  // the editor's own poll still write results straight away.
  const {
    driftByProject,
    setDriftByProject,
    sweeping: driftSweeping,
    lastSweepAt: lastDriftSweepAt,
    refresh: refreshDrift,
  } = useDriftSweep(projects, readOnlyKeys);

  // ── Window event listeners (cross-app navigation) ────────────────────────
  useEffect(() => {
    const handler = () => {
      setCreateFromTemplates(null);
      setCreateInGroup(null);
      setSelectedKey(null);
      setIsCreating(true);
    };
    window.addEventListener("create-project", handler);
    return () => window.removeEventListener("create-project", handler);
  }, []);

  useEffect(() => {
    const handler = (event: Event) => {
      const detail = (event as CustomEvent<{ name?: string; local_key?: string }>).detail;
      const removedKey = detail?.local_key || detail?.name;
      if (!removedKey) return;
      setSelectedKey((current) => (current === removedKey ? null : current));
      void loadProjects();
    };
    window.addEventListener("project-removed", handler);
    return () => window.removeEventListener("project-removed", handler);
  }, []);

  // Read-only mode and other per-machine state shown in the list.
  useEffect(() => {
    const handler = () => { void loadProjects(); };
    window.addEventListener("project-updated", handler);
    return () => window.removeEventListener("project-updated", handler);
  }, []);

  // resetKey: a click on View All or the Workspace pill while already in the
  // section. It is the only way back to the front page, so it also forgets
  // the last project, as the old back button did.
  useEffect(() => {
    if (resetKey === undefined || resetKey === 0) return;
    setSelectedKey(null);
    setIsCreating(false);
    setCreateFromTemplates(null);
    setCreateInGroup(null);
    localStorage.removeItem(LAST_PROJECT_KEY);
  }, [resetKey]);

  // initialProject: open this project's editor directly. Callers pass a
  // local_key; a name is resolved as well, for rows about a project whose
  // key the caller did not have. A layout effect, so the project replaces
  // the front page before the browser paints. With a plain effect, the
  // front page could show for a frame between the request and the project.
  useLayoutEffect(() => {
    if (!initialProject) return;
    const key = resolveProjectKey(summaries, initialProject);
    if (key !== null && projects.includes(key)) {
      setSelectedKey(key);
      setIsCreating(false);
      onInitialProjectConsumed?.();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialProject, projects, summaries]);

  // initialCreateWithTemplate: resolve the template name, seed the wizard
  useEffect(() => {
    if (!initialCreateWithTemplate) return;
    let cancelled = false;
    (async () => {
      try {
        const names: string[] = await invoke("get_templates");
        if (cancelled || !names.includes(initialCreateWithTemplate)) {
          onInitialCreateWithTemplateConsumed?.();
          return;
        }
        const raw: string = await invoke("read_template", { name: initialCreateWithTemplate });
        const tmpl = JSON.parse(raw) as ProjectTemplate;
        if (cancelled) return;
        setCreateFromTemplates([tmpl]);
        setCreateInGroup(null);
        setSelectedKey(null);
        setIsCreating(true);
        onInitialCreateWithTemplateConsumed?.();
      } catch {
        onInitialCreateWithTemplateConsumed?.();
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialCreateWithTemplate]);

  // ── Handlers ─────────────────────────────────────────────────────────────
  const handleSyncAll = async () => {
    const driftedProjects = projects.filter((n) => isDrifted(driftByProject[n]) && !readOnlyKeys.has(n));
    if (driftedProjects.length === 0) return;
    setSyncAllStatus("syncing");
    try {
      for (const key of driftedProjects) {
        try {
          const result: string = await invoke("sync_project", { name: key });
          const files: string[] = JSON.parse(result);
          trackProjectSynced(projectDetailsMap.get(key)?.name ?? key);
          setDriftByProject((prev) => ({ ...prev, [key]: driftChecked(false) }));
          void files;
        } catch {
          // continue
        }
      }
    } finally {
      setSyncAllStatus("idle");
    }
  };

  const [showDiscovery, setShowDiscovery] = useState(false);

  // "__ungrouped__" is the Other Projects view, not a group.
  const activeGroup = filterGroup && filterGroup !== "__ungrouped__" ? filterGroup : null;

  const handleDiscoveredAdded = async (added: AddedProject[]): Promise<string | null> => {
    for (const p of added) trackProjectCreated(p.name);
    let problem: string | null = null;
    if (activeGroup) {
      try {
        await addProjectsToGroup(activeGroup, added.map((p) => p.localKey));
      } catch (err: unknown) {
        problem = `The projects were added, but could not join the group ${activeGroup}: ${String(err)}`;
      }
    }
    // The project-updated event this sends reloads the list.
    announceAddedProjects(added);
    return problem;
  };


  // ── Agent sessions on the overview cards ────────────────────────────────
  const agentSessionsEnabled = useAgentSessionsEnabled();
  const { open: openSession } = useAgentSessions();
  const showingOverview = !selectedKey && !isCreating;
  const cardSessions = agentSessionsEnabled === true && onOpenProjectArea !== undefined;
  const sessionCounts = useMemo(() => {
    const counts = new Map<string, SessionCounts>();
    if (!sessions || !cardSessions) return counts;
    for (const summary of summaries) {
      const key = projectKeyOf(summary);
      const mine = sessionsForProject(sessions, key, summary.name);
      if (mine.length > 0) counts.set(key, countSessions(mine));
    }
    return counts;
  }, [sessions, summaries, cardSessions]);

  const handleShowSessions = (key: string) => onOpenProjectArea?.(key, "sessions");

  // The strip lists the sessions of the page's scope: every project, the
  // group, or Other Projects. Until a group's projects are read it shows
  // nothing, so other groups' sessions never flash in. A failed first read
  // shows its error in place of the list.
  const stripScope = useScopeProjectKeysState(cardSessions ? filterGroup : null);
  const stripSessionList: readonly SessionSummary[] | null =
    !sessions ? null
      : stripScope.status === "all" ? sessions
        : stripScope.status === "ready"
          ? sessionsForProjects(sessions, stripScope.keys, (key) => projectNameForKey(summaries, key) ?? key)
          : stripScope.status === "error" ? [] : null;
  const stripError = stripScope.status === "error" || stripScope.status === "ready" ? stripScope.error : null;
  const stripShowAll = filterGroup ? onShowScopeSessions : onShowAllSessions;

  // A session saved under a project name (before keys existed) opens that
  // project too. A session of a removed or unregistered project has no
  // Sessions area, so it opens in the All sessions view.
  const handleOpenStripSession = (session: SessionSummary) => {
    void openSession(session.id);
    const key = resolveProjectKey(summaries, session.project);
    if (key === null) onShowAllSessions?.();
    else onOpenProjectArea?.(key, "sessions");
  };
  const stripProjectName = (project: string) => {
    const key = resolveProjectKey(summaries, project);
    return (key !== null ? projectNameForKey(summaries, key) : null) ?? project;
  };

  // ── Render ───────────────────────────────────────────────────────────────
  // While a project is asked to open, the page stays empty rather than show
  // the front page, with its full-width sessions strip, for a moment. That
  // covers the list still loading and a known project not yet selected. A
  // project the loaded list does not have falls back to the front page; it
  // opens if a later reload of the list brings it.
  const openPending =
    Boolean(initialProject) &&
    (projectsLoading || resolveProjectKey(summaries, initialProject ?? "") !== null);
  if (showingOverview && openPending) {
    return <div className="h-full w-full bg-bg-base" />;
  }

  if (showingOverview) {
    return (
      <div className="h-full w-full bg-bg-base overflow-hidden">
        <ProjectsOverview
          projects={projects}
          summaries={summaries}
          projectsLoading={projectsLoading}
          projectDetails={projectDetailsMap}
          driftByProject={driftByProject}
          onSelect={(key) => setSelectedKey(key)}
          onCreate={() => {
            setCreateFromTemplates(null);
            // "__ungrouped__" is the Other Projects view, not a group.
            setCreateInGroup(filterGroup && filterGroup !== "__ungrouped__" ? filterGroup : null);
            setIsCreating(true);
          }}
          onFindProjects={() => setShowDiscovery(true)}
          onSyncAll={handleSyncAll}
          syncAllStatus={syncAllStatus}
          onRefreshChecks={refreshDrift}
          checksRunning={driftSweeping}
          lastCheckedAt={lastDriftSweepAt}
          filterGroup={filterGroup}
          onOpenGroupSettings={onNavigateToGroup}
          sessionCounts={sessionCounts}
          onShowSessions={cardSessions ? handleShowSessions : undefined}
          onShowScopeSessions={cardSessions ? onShowScopeSessions : undefined}
          onShowScopeMap={cardSessions ? onShowScopeMap : undefined}
          onShowScopePulls={onShowScopePulls}
          sessionsStrip={
            cardSessions && stripSessionList && stripShowAll ? (
              <SessionsStrip
                sessions={stripSessionList}
                error={stripError}
                projectName={stripProjectName}
                onOpen={handleOpenStripSession}
                onShowAll={stripShowAll}
              />
            ) : null
          }
        />
        <ProjectDiscoveryDialog
          isOpen={showDiscovery}
          groupName={activeGroup}
          onClose={() => setShowDiscovery(false)}
          onAdded={handleDiscoveredAdded}
        />
      </div>
    );
  }

  const editorProps = {
    selectedKey,
    setSelectedKey,
    isCreating,
    setIsCreating,
    reloadProjects: loadProjects,
    setProjectDetailsMap,
    setDriftByProject,
    initialProject: selectedKey ? projectDetailsMap.get(selectedKey) ?? null : null,
    initialProjectTab,
    onInitialProjectTabConsumed,
    createFromTemplates,
    onCreateFromTemplatesConsumed: () => setCreateFromTemplates(null),
    createInGroup,
    onNavigateToSkill,
    onNavigateToMcpServer,
    onNavigateToSkillStore,
    onNavigateToSkillStoreWithResult,
    onNavigateToDiscoverMcp,
    onNavigateToGroup,
    onNavigateToCommand,
    onNavigateToRule,
    onNavigateToContexts,
  };

  // The new project wizard (no key yet) has no areas. It renders through
  // ProjectAreas too, so the editor is not remounted once the project saves.
  const openKey = isCreating ? null : selectedKey;
  const openSummary = openKey === null ? undefined : summaries.find((s) => projectKeyOf(s) === openKey);
  return (
    <ProjectAreas
      projectKey={openKey}
      projectName={(openKey !== null ? projectDetailsMap.get(openKey)?.name : undefined) ?? openSummary?.name ?? openKey ?? ""}
      hasFolder={Boolean(openSummary?.directory)}
      directory={openSummary?.directory ? openSummary.directory : null}
      readOnly={openSummary?.read_only === true}
      area={projectArea}
      onOpenArea={(area, tab) => {
        if (openKey !== null) onOpenProjectArea?.(openKey, area, tab);
      }}
      onOpenSession={(key) => onOpenProjectArea?.(key, "sessions")}
      sessions={agentSessionsEnabled === true ? sessions : null}
      editorProps={editorProps}
    />
  );
}
