import { useState, useEffect, useMemo, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask, message } from "@tauri-apps/plugin-dialog";
import { Archive, ChevronDown, ChevronRight, Layers, LayoutGrid, Lock, Plus, ShieldAlert, Star, Trash2 } from "lucide-react";
import { trackProjectDeleted } from "../lib/analytics";
import { resolveGroupDrop, UNGROUPED_DROP_TARGET } from "../lib/groupDrop";
import { groupRenamedIn } from "../lib/groupEvents";
import { FAVOURITES_COLLAPSED_STORAGE_KEY, loadFavourites, saveFavourites, withFavourite } from "../lib/favouriteProjects";
import {
  archivedProjectKeys,
  membersWithoutProject,
  isHeldProject,
  projectKeyOf,
  projectLabelFor,
  projectLabels,
  projectLabelText,
  projectNameForKey,
} from "../lib/projectIdentity";
import { dialogName } from "../lib/dialogName";
import { integrationsChanging } from "../lib/projectIntegrationChanges";
import { ProjectNameLabel } from "./ProjectNameLabel";
import { useProjectGroups } from "../lib/useProjectGroups";
import { useShowArchivedProjects } from "../lib/showArchivedProjects";
import { mostUrgentState, SESSION_GROUPS, type SessionState, type SessionSummary } from "../lib/agentSessions";
import { sessionStatesByProject } from "../lib/workspaceSessions";
import { ALL_MAP_TAB, ALL_PULLS_TAB, ALL_QUEUES_TAB, ALL_SESSIONS_TAB } from "../lib/sections";
import SessionDot from "../pages/utilities/agent-sessions/SessionDot";

// ── Types ────────────────────────────────────────────────────────────────────

interface ProjectGroup {
  name: string;
  description: string;
  projects: string[];
  /** Carried through read-then-save untouched. Changed only on the group page. */
  contexts?: string[];
  profiles?: string[];
  created_at: string;
  updated_at: string;
}

interface WorkspaceSidebarProps {
  activeTab: string;
  onTabClick: (id: string) => void;
  onNavigateToProject: (projectKey: string) => void;
  /** Currently active group filter for the Projects page. */
  activeGroupFilter: string | null;
  /** Called when a group name is clicked — filters the Projects page to that group. */
  onFilterByGroup: (groupName: string | null) => void;
  /** local_key of the project currently open in the editor, if any. */
  activeProjectKey: string | null;
  /**
   * Every saved agent session, for a state dot on each project with a
   * running session. Null or unset (agents off, or not read yet) shows no dots.
   */
  sessions?: readonly SessionSummary[] | null;
  /**
   * The open project shows its Sessions area. Picking a scope then opens
   * the scope's Sessions view, as picking it from All sessions does.
   */
  projectSessionsShown?: boolean;
  /**
   * The open project shows its Pull Requests area. Picking a scope then
   * opens the scope's Pull Requests view, as picking it from there does.
   */
  projectPullsShown?: boolean;
}

/** Label for the key that adds a dragged project to a group without moving it. */
const ADD_MODIFIER_LABEL = navigator.userAgent.includes("Mac") ? "Option" : "Alt";

// ── NavItem (matches App.tsx pattern) ────────────────────────────────────────

function NavItem({ id, icon: Icon, label, isActive, onClick }: {
  id: string;
  icon: React.ComponentType<{ size?: number; className?: string }>;
  label: string;
  isActive: boolean;
  onClick: (id: string) => void;
}) {
  return (
    <button
      onClick={() => onClick(id)}
      className={`w-full flex items-center gap-2.5 px-3 py-1.5 rounded-md text-[13px] font-medium transition-colors ${
        isActive
          ? "bg-bg-sidebar text-text-base ui2:bg-selected"
          : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:hover:bg-hovered"
      }`}
    >
      <Icon size={14} className={`shrink-0 ${isActive ? "text-text-base" : "text-text-muted"}`} />
      <span className="flex-1 text-left">{label}</span>
    </button>
  );
}

/**
 * A state dot, with the state's name for screen readers. Nothing when no
 * session runs. The wrapper is `relative` so the absolutely positioned
 * `sr-only` label stays inside the scrolling list instead of overflowing
 * the app root.
 */
function StateMark({ state }: { state: SessionState | null }) {
  if (state === null) return null;
  const title = SESSION_GROUPS.find((group) => group.key === state)?.title ?? state;
  return (
    <span className="relative shrink-0 text-[10px] leading-none ui2:flex">
      <SessionDot state={state} />
      <span className="sr-only">{title}</span>
    </span>
  );
}

/** The local_key a `project-removed` event names, or null when it names none. */
function removedProjectKeyIn(event: Event): string | null {
  if (!(event instanceof CustomEvent)) return null;
  const detail: unknown = event.detail;
  if (typeof detail !== "object" || detail === null || !("local_key" in detail)) return null;
  return typeof detail.local_key === "string" ? detail.local_key : null;
}

// ── WorkspaceSidebar ─────────────────────────────────────────────────────────

/**
 * The Workspace project tree: View All, the Favourites (starred projects,
 * which also stay in their group), the groups and their projects, then the
 * ungrouped ones, and Groups at the bottom. Selecting a project opens it.
 * Projects can be dragged between groups, starred and removed from
 * Automatic. With `sessions` set, each project with a running session shows
 * the most urgent state as a dot, and a collapsed group shows its projects'
 * most urgent state.
 */
export default function WorkspaceSidebar({ activeTab, onTabClick, onNavigateToProject, activeGroupFilter, onFilterByGroup, activeProjectKey, sessions = null, projectSessionsShown = false, projectPullsShown = false }: WorkspaceSidebarProps) {
  // ── Project + group data ─────────────────────────────────────────────────
  const { summaries, projects, groups, reload: loadData } = useProjectGroups();

  // View All, a group and Other Projects are scopes. Each has a front page,
  // a Sessions view (All sessions) and a Pull Requests view. Picking a scope
  // from a Sessions view or a project's Sessions area opens the scope's
  // Sessions view, as picking a project in a Sessions area keeps Sessions.
  // Pull Requests works the same way, and the Map keeps the Map. Queues
  // covers every project, so a group picked there opens its Sessions. From
  // anywhere else it opens the front page, which is the scope's Projects.
  const sessionsViewShown = activeTab === ALL_SESSIONS_TAB;
  const mapViewShown = activeTab === ALL_MAP_TAB;
  const queuesViewShown = activeTab === ALL_QUEUES_TAB;
  const pullsViewShown = activeTab === ALL_PULLS_TAB;
  const scopePageShown = (activeTab === "projects" && !activeProjectKey) || sessionsViewShown || mapViewShown || queuesViewShown || pullsViewShown;
  const openScope = (scope: string | null) => {
    onFilterByGroup(scope);
    if (mapViewShown) onTabClick(ALL_MAP_TAB);
    else if (queuesViewShown) onTabClick(scope === null ? ALL_QUEUES_TAB : ALL_SESSIONS_TAB);
    else if (sessionsViewShown || projectSessionsShown) onTabClick(ALL_SESSIONS_TAB);
    else if (pullsViewShown || projectPullsShown) onTabClick(ALL_PULLS_TAB);
    else onTabClick("projects");
  };
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(() => {
    try {
      const saved = localStorage.getItem("automatic.collapsedGroups");
      return saved ? new Set(JSON.parse(saved)) : new Set();
    } catch {
      return new Set();
    }
  });

  // ── Favourites ───────────────────────────────────────────────────────────
  const [favourites, setFavourites] = useState<readonly string[]>(() => loadFavourites());
  // Kept apart from collapsedGroups, so a group named "Favourites" cannot share its state.
  const [favouritesCollapsed, setFavouritesCollapsed] = useState<boolean>(() => {
    try {
      return localStorage.getItem(FAVOURITES_COLLAPSED_STORAGE_KEY) === "true";
    } catch {
      return false;
    }
  });
  const toggleFavouritesCollapse = () => {
    setFavouritesCollapsed((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(FAVOURITES_COLLAPSED_STORAGE_KEY, String(next));
      } catch {
        // Storage can be unavailable. The section still folds for this session.
      }
      return next;
    });
  };

  // ── Group creation state ─────────────────────────────────────────────────
  const [creatingGroup, setCreatingGroup] = useState(false);
  const [newGroupName, setNewGroupName] = useState("");
  const newGroupInputRef = useRef<HTMLInputElement>(null);

  // ── Drag state ───────────────────────────────────────────────────────────
  const [dragGhost, setDragGhost] = useState<{ name: string; x: number; y: number; fromGroup: boolean; adding: boolean } | null>(null);
  const [dragOverGroup, setDragOverGroup] = useState<string | null>(null);

  // A renamed group keeps its collapsed state.
  useEffect(() => {
    const handler = (event: Event) => {
      const renamed = groupRenamedIn(event);
      if (!renamed) return;
      setCollapsedGroups((prev) => {
        if (!prev.has(renamed.from)) return prev;
        const next = new Set(prev);
        next.delete(renamed.from);
        next.add(renamed.to);
        try {
          localStorage.setItem("automatic.collapsedGroups", JSON.stringify([...next]));
        } catch {
          // Storage can be unavailable. The state still follows the rename.
        }
        return next;
      });
    };
    window.addEventListener("groups-updated", handler);
    return () => window.removeEventListener("groups-updated", handler);
  }, []);

  // A removed project leaves Favourites, in storage as well.
  useEffect(() => {
    const handler = (event: Event) => {
      const removedKey = removedProjectKeyIn(event);
      if (removedKey === null) return;
      const next = withFavourite(loadFavourites(), removedKey, false);
      saveFavourites(next);
      setFavourites(next);
    };
    window.addEventListener("project-removed", handler);
    return () => window.removeEventListener("project-removed", handler);
  }, []);

  /** Notify other components that groups changed. */
  const emitGroupsUpdated = () => {
    window.dispatchEvent(new CustomEvent("groups-updated"));
  };

  const emitProjectRemoved = (name: string, localKey: string) => {
    window.dispatchEvent(new CustomEvent("project-removed", { detail: { name, local_key: localKey } }));
  };

  /** Display name for a project key. */
  const nameForKey = (key: string): string => projectNameForKey(summaries, key) ?? key;
  /** Name plus a folder hint where names repeat. */
  // Rows mark archived projects with an icon, so labels leave them plain.
  const labels = useMemo(() => projectLabels(summaries, { markArchived: false }), [summaries]);
  const labelForKey = (key: string) => projectLabelFor(labels, key, nameForKey(key));
  /** The most urgent running state of each project's sessions. */
  const sessionStates = useMemo(
    () => (sessions === null ? new Map<string, SessionState>() : sessionStatesByProject(sessions, summaries)),
    [sessions, summaries],
  );
  /** The most urgent state among the projects in `keys`. */
  const groupState = (keys: readonly string[]) => mostUrgentState(keys.map((key) => sessionStates.get(key) ?? null));

  // ── Derived data ─────────────────────────────────────────────────────────
  // Archived projects are listed only while Show archived is on (set on the
  // Projects overview). The open project stays listed, so the sidebar still
  // shows where the user is.
  const [showArchived] = useShowArchivedProjects();
  const archivedKeys = useMemo(() => archivedProjectKeys(summaries), [summaries]);
  const listedProjects = projects.filter(
    (key) => showArchived || !archivedKeys.has(key) || key === activeProjectKey,
  );
  const groupedProjectNames = new Set(groups.flatMap((g) => g.projects));
  const ungroupedProjects = listedProjects.filter((n) => !groupedProjectNames.has(n));
  // A favourite whose project is gone has no row, so it is left out here.
  const favouriteKeys = favourites
    .filter((key) => listedProjects.includes(key))
    .sort((a, b) => nameForKey(a).localeCompare(nameForKey(b)));

  /** Star or unstar a project as a favourite, and save the list. */
  const toggleFavourite = (projectKey: string) => {
    const next = withFavourite(favourites, projectKey, !favourites.includes(projectKey));
    saveFavourites(next);
    setFavourites(next);
  };

  // ── Group collapse ───────────────────────────────────────────────────────
  const toggleGroupCollapse = (groupName: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev);
      if (next.has(groupName)) next.delete(groupName);
      else next.add(groupName);
      localStorage.setItem("automatic.collapsedGroups", JSON.stringify([...next]));
      return next;
    });
  };

  // ── Group CRUD ───────────────────────────────────────────────────────────
  const handleCreateGroup = async () => {
    const name = newGroupName.trim();
    if (!name) { setCreatingGroup(false); return; }
    if (!/^[a-zA-Z0-9][a-zA-Z0-9 _-]*$/.test(name)) { return; }
    try {
      const now = new Date().toISOString();
      const newGroup: ProjectGroup = { name, description: "", projects: [], created_at: now, updated_at: now };
      await invoke("save_group", { name, data: JSON.stringify(newGroup) });
      setCreatingGroup(false);
      setNewGroupName("");
      await loadData();
      emitGroupsUpdated();
    } catch (err) {
      console.error("Failed to create group:", err);
    }
  };

  useEffect(() => {
    if (creatingGroup && newGroupInputRef.current) {
      newGroupInputRef.current.focus();
    }
  }, [creatingGroup]);

  // ── Drag: add project to group ───────────────────────────────────────────
  const addProjectToGroup = async (projectKey: string, groupName: string) => {
    try {
      const raw: string = await invoke("read_group", { name: groupName });
      const g: ProjectGroup = JSON.parse(raw);
      if (!g.projects.includes(projectKey)) {
        g.projects.push(projectKey);
        g.updated_at = new Date().toISOString();
        await invoke("save_group", { name: groupName, data: JSON.stringify(g), joining: [projectKey] });
        for (const name of g.projects) {
          invoke("sync_project", { name }).catch(() => {});
        }
      }
    } catch (err) {
      console.error("Failed to add to group:", err);
    }
  };

  const removeProjectFromGroup = async (projectKey: string, groupName: string) => {
    try {
      const raw: string = await invoke("read_group", { name: groupName });
      const g: ProjectGroup = JSON.parse(raw);
      const before = g.projects;
      g.projects = membersWithoutProject(before, projectKey, summaries);
      g.updated_at = new Date().toISOString();
      await invoke("save_group", { name: groupName, data: JSON.stringify(g) });
      // Every member is a local_key, including the checkouts just removed.
      const toSync = [...before];
      for (const name of toSync) {
        invoke("sync_project", { name }).catch(() => {});
      }
    } catch (err) {
      console.error("Failed to remove from group:", err);
    }
  };

  const removeProjectFromAllGroups = async (projectKey: string) => {
    for (const group of groups) {
      if (group.projects.includes(projectKey)) {
        await removeProjectFromGroup(projectKey, group.name);
      }
    }
  };

  const handleRemoveProject = async (projectKey: string, event: React.MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
    event.stopPropagation();
    const projectName = nameForKey(projectKey);
    if (integrationsChanging(projectKey)) {
      await message(`"${dialogName(projectLabelText(labelForKey(projectKey)))}" is being updated. Remove it when the update is done.`, {
        title: "Remove Project",
        kind: "warning",
      });
      return;
    }

    const confirmed = await ask(
      `Remove project "${dialogName(projectLabelText(labelForKey(projectKey)))}" from Automatic?\n\n(This only removes the project from this app. Your actual project files will NOT be deleted.)`,
      { title: "Remove Project", kind: "warning" },
    );
    if (!confirmed) return;

    try {
      await invoke("delete_project", { name: projectKey });
      trackProjectDeleted(projectName);
      await loadData();
      emitGroupsUpdated();
      emitProjectRemoved(projectName, projectKey);
    } catch (error) {
      console.error("Failed to remove project:", error);
    }
  };

  // ── Drag handlers ────────────────────────────────────────────────────────
  const handleDragStart = (projectKey: string, sourceGroup: string | null, e: React.PointerEvent) => {
    e.preventDefault();
    const projectName = projectLabelText(labelForKey(projectKey));
    const startX = e.clientX;
    const startY = e.clientY;

    const fromGroup = sourceGroup !== null;
    setDragGhost({ name: projectName, x: startX, y: startY, fromGroup, adding: e.altKey });

    const onMove = (ev: PointerEvent) => {
      setDragGhost({ name: projectName, x: ev.clientX, y: ev.clientY, fromGroup, adding: ev.altKey });

      // Resolve drop target from DOM
      const el = document.elementFromPoint(ev.clientX, ev.clientY);
      if (!el) { setDragOverGroup(null); return; }

      let current: Element | null = el;
      while (current) {
        const gn = current.getAttribute("data-sidebar-group");
        if (gn != null) {
          setDragOverGroup(gn);
          return;
        }
        current = current.parentElement;
      }
      setDragOverGroup(null);
    };

    const onUp = async (ev: PointerEvent) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      setDragGhost(null);

      // Resolve final drop target
      const el = document.elementFromPoint(ev.clientX, ev.clientY);
      let targetGroup: string | null = null;
      if (el) {
        let current: Element | null = el;
        while (current) {
          const gn = current.getAttribute("data-sidebar-group");
          if (gn != null) { targetGroup = gn; break; }
          current = current.parentElement;
        }
      }
      setDragOverGroup(null);

      const action = resolveGroupDrop(sourceGroup, targetGroup, ev.altKey);
      if (action.kind === "none") return;
      if (action.kind === "remove-all") {
        await removeProjectFromAllGroups(projectKey);
      } else {
        if (action.kind === "move") {
          await removeProjectFromGroup(projectKey, action.from);
        }
        await addProjectToGroup(projectKey, action.to);
      }
      await loadData();
      emitGroupsUpdated();
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  // ── Render ───────────────────────────────────────────────────────────────
  /**
   * One project row. `inFavourites` marks a row in the Favourites section,
   * which hides its star until hover (the heading already says it is a
   * favourite). The open project is highlighted on one row only: its
   * Favourites row while that section is open, else its other row.
   */
  const renderProjectRow = (projectKey: string, sourceGroup: string | null, inFavourites = false) => {
    const starred = favourites.includes(projectKey);
    const shownInFavourites = starred && !favouritesCollapsed && favouriteKeys.includes(projectKey);
    const isActive =
      activeTab === "projects" &&
      projectKey === activeProjectKey &&
      inFavourites === shownInFavourites;
    const label = labelForKey(projectKey);
    const readOnly = summaries.some((s) => projectKeyOf(s) === projectKey && s.read_only === true);
    const archived = archivedKeys.has(projectKey);
    const held = isHeldProject(summaries, projectKey);
    const labelText = projectLabelText(label);
    return (
      <div key={projectKey} className="group/project relative">
        <button
          onClick={() => onNavigateToProject(projectKey)}
          className={`flex w-full items-center gap-2 rounded-md py-1.5 pl-[34px] pr-8 text-left text-[13px] font-normal transition-colors hover:bg-bg-sidebar hover:text-text-base ui2:pr-3 ui2:group-focus-within/project:pr-8 ui2:group-hover/project:pr-8 ${
            isActive ? "bg-bg-sidebar text-text-base ui2:bg-selected ui2:hover:bg-selected" : "text-text-muted ui2:hover:bg-hovered"
          }`}
          onPointerDown={(e) => {
            if (e.button !== 0) return;
            const timeout = setTimeout(() => handleDragStart(projectKey, sourceGroup, e), 200);
            const cancel = () => { clearTimeout(timeout); window.removeEventListener("pointerup", cancel); };
            window.addEventListener("pointerup", cancel, { once: true });
          }}
        >
          <span className="min-w-0 flex-1 truncate">
            <ProjectNameLabel label={label} />
            {readOnly && (
              <Lock
                size={10}
                className="ml-1.5 inline -mt-0.5 text-text-muted/60"
                aria-label="Read only"
              />
            )}
            {archived && (
              <Archive
                size={10}
                className="ml-1.5 inline -mt-0.5 text-text-muted/60"
                aria-label="Archived"
              />
            )}
            {held && (
              <ShieldAlert
                size={10}
                className="ml-1.5 inline -mt-0.5 text-warning"
                aria-label="An agent added this project. Open it to keep or remove it."
              />
            )}
          </span>
          <StateMark state={sessionStates.get(projectKey) ?? null} />
        </button>
        {/* In a group, a starred project keeps a muted star showing. In Favourites, and for an
            unstarred project, the star shows on hover or focus. It sits in the left gutter,
            under the group chevron column. */}
        <button
          type="button"
          onClick={(event) => {
            event.preventDefault();
            event.stopPropagation();
            toggleFavourite(projectKey);
          }}
          className={`absolute left-[7px] top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded transition-[background-color,color,opacity] hover:bg-bg-sidebar ui2:hover:bg-hovered ${
            starred && !inFavourites
              ? "pointer-events-auto text-text-muted/60 opacity-100 hover:text-warning"
              : `pointer-events-none opacity-0 group-hover/project:pointer-events-auto group-hover/project:opacity-100 group-focus-within/project:pointer-events-auto group-focus-within/project:opacity-100 ${
                  starred ? "text-text-muted/60 hover:text-warning" : "text-text-muted/50 hover:text-text-base"
                }`
          }`}
          aria-label={starred ? `Remove ${labelText} from Favourites` : `Add ${labelText} to Favourites`}
          aria-pressed={starred}
          title={starred ? `Remove ${labelText} from Favourites` : `Add ${labelText} to Favourites`}
        >
          <Star size={12} fill={starred ? "currentColor" : "none"} />
        </button>
        <button
          type="button"
          onClick={(event) => void handleRemoveProject(projectKey, event)}
          className="pointer-events-none absolute right-1 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded text-text-muted/50 opacity-0 transition-[background-color,color,opacity] hover:bg-danger/10 hover:text-danger group-hover/project:pointer-events-auto group-hover/project:opacity-100 group-focus-within/project:pointer-events-auto group-focus-within/project:opacity-100"
          aria-label={`Remove ${labelText}`}
          title={`Remove ${labelText}`}
        >
          <Trash2 size={12} />
        </button>
      </div>
    );
  };

  return (
    <div className="flex min-h-full flex-col">
      <div className="flex-1">
        {/* View all projects — clears any group filter */}
        <div className="mb-3">
          <NavItem
            id="projects"
            icon={LayoutGrid}
            label="View All"
            isActive={scopePageShown && activeGroupFilter === null}
            onClick={() => openScope(null)}
          />
        </div>

        {/* Projects section header with create group button */}
        <div className="mb-1.5 flex items-center justify-between">
          <button
            onClick={() => openScope(null)}
            className="flex items-center gap-1 px-3 py-1 transition-colors hover:text-text-base"
          >
            <span className="text-[11px] font-semibold tracking-wider text-text-muted/50 hover:text-text-muted/80 ui2:font-medium ui2:tracking-normal ui2:text-text-subtle ui2:hover:text-text-base">
              Projects
            </span>
          </button>
          <button
            onClick={() => { setCreatingGroup(true); setNewGroupName(""); }}
            className="mr-1 flex h-[22px] w-[22px] items-center justify-center rounded text-text-muted/50 transition-colors hover:bg-bg-sidebar hover:text-text-base ui2:text-text-subtle ui2:hover:bg-hovered ui2:hover:text-text-base"
            title="New group"
          >
            <Plus size={12} />
          </button>
        </div>

        {/* Inline group creation */}
        {creatingGroup && (
          <div className="mb-1 px-3">
            <input
              ref={newGroupInputRef}
              value={newGroupName}
              onChange={(e) => setNewGroupName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") handleCreateGroup();
                if (e.key === "Escape") { setCreatingGroup(false); setNewGroupName(""); }
              }}
              onBlur={handleCreateGroup}
              placeholder="Group name..."
              className="w-full rounded border border-border-strong/40 bg-bg-base px-2 py-1 text-[13px] text-text-base focus:border-brand focus:outline-none"
            />
          </div>
        )}

        {/* Favourites: starred projects, also listed in their group. No drop target here. */}
        {favouriteKeys.length > 0 && (
          <div className="mb-1 space-y-0.5" role="group" aria-label="Favourites">
            <button
              type="button"
              onClick={toggleFavouritesCollapse}
              aria-expanded={!favouritesCollapsed}
              className="flex w-full items-center gap-2 rounded-md py-1.5 pl-3 pr-3 text-[13px] font-medium text-text-muted transition-colors hover:bg-bg-sidebar hover:text-text-base ui2:hover:bg-hovered"
            >
              {favouritesCollapsed ? (
                <ChevronRight size={14} className="shrink-0 text-text-muted/60 ui2:text-text-subtle" />
              ) : (
                <ChevronDown size={14} className="shrink-0 text-text-muted/60 ui2:text-text-subtle" />
              )}
              <span className="min-w-0 flex-1 truncate text-left">Favourites</span>
              {favouritesCollapsed && <StateMark state={groupState(favouriteKeys)} />}
              <span className="shrink-0 text-[11px] tabular-nums text-text-muted/40 ui2:text-text-subtle">
                {favouriteKeys.length}
              </span>
            </button>
            {!favouritesCollapsed && favouriteKeys.map((projectKey) => renderProjectRow(projectKey, null, true))}
          </div>
        )}

        {/* Groups first — matches overview "Show Groups" order */}
        <div className="mb-1 space-y-0.5">
          {groups.map((group) => {
            const isCollapsed = collapsedGroups.has(group.name);
            const isActiveFilter = scopePageShown && activeGroupFilter === group.name;
            const Chevron = isCollapsed ? ChevronRight : ChevronDown;
            const visibleProjects = group.projects
              .filter((p) => listedProjects.includes(p))
              .sort((a, b) => nameForKey(a).localeCompare(nameForKey(b)));
            return (
              <div key={group.name} data-sidebar-group={group.name}>
                <button
                  onClick={() => {
                    toggleGroupCollapse(group.name);
                    openScope(group.name);
                  }}
                  className={`flex w-full items-center gap-2 rounded-md py-1.5 pl-3 pr-3 text-[13px] font-medium transition-colors ${
                    isActiveFilter
                      ? "bg-bg-sidebar text-text-base ui2:bg-selected"
                      : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:hover:bg-hovered"
                  }`}
                >
                  <Chevron
                    size={14}
                    className={`shrink-0 ${isActiveFilter ? "text-text-base" : "text-text-muted/60 ui2:text-text-subtle"}`}
                  />
                  <span className="min-w-0 flex-1 truncate text-left">{group.name}</span>
                  {/* An open group's projects show their own dots. */}
                  {isCollapsed && <StateMark state={groupState(visibleProjects)} />}
                  <span className="shrink-0 text-[11px] tabular-nums text-text-muted/40 ui2:text-text-subtle">
                    {visibleProjects.length}
                  </span>
                </button>
                {!isCollapsed && (
                  <div>
                    {visibleProjects.map((projectKey) => renderProjectRow(projectKey, group.name))}
                    {visibleProjects.length === 0 && (
                      <div className="px-3 py-1.5 pl-[34px] text-[11px] italic text-text-muted/35 ui2:text-text-subtle">
                        Empty
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>

        {/* Ungrouped projects — after groups, as "Other Projects" */}
        {ungroupedProjects.length > 0 && (
          <div className="mb-1 space-y-0.5" data-sidebar-group={UNGROUPED_DROP_TARGET}>
            <button
              onClick={() => openScope("__ungrouped__")}
              className={`flex w-full items-center gap-2 rounded-md py-1.5 pl-3 pr-3 text-[13px] font-medium transition-colors ${
                scopePageShown && activeGroupFilter === "__ungrouped__"
                  ? "bg-bg-sidebar text-text-base ui2:bg-selected"
                  : "text-text-muted hover:bg-bg-sidebar hover:text-text-base ui2:hover:bg-hovered"
              }`}
            >
              {/* Spacer matches group chevron width so labels align */}
              <span className="inline-block w-3.5 shrink-0" aria-hidden />
              <span className="min-w-0 flex-1 truncate text-left">Other Projects</span>
              <span className="shrink-0 text-[11px] tabular-nums text-text-muted/40 ui2:text-text-subtle">
                {ungroupedProjects.length}
              </span>
            </button>
            {ungroupedProjects.map((projectKey) => renderProjectRow(projectKey, null))}
          </div>
        )}
      </div>

      {/* Groups management — pinned to bottom when space allows */}
      <div className="mt-auto border-t border-border-strong/30 pt-2 ui2:border-t-0">
        <NavItem
          id="project-groups"
          icon={Layers}
          label="Groups"
          isActive={activeTab === "project-groups"}
          onClick={onTabClick}
        />
      </div>

      {/* Drag ghost */}
      {dragGhost && (
        <div
          className="pointer-events-none fixed z-[9999] rounded-md border border-border-strong/60 bg-bg-sidebar px-3 py-1.5 text-[13px] text-text-base shadow-lg"
          style={{ left: dragGhost.x + 12, top: dragGhost.y - 10 }}
        >
          {dragGhost.name}
          {dragGhost.fromGroup && (
            <div className="mt-0.5 text-[11px] text-text-muted">
              {dragGhost.adding
                ? "Adding to group"
                : `Hold ${ADD_MODIFIER_LABEL} to add without moving`}
            </div>
          )}
        </div>
      )}

      {/* Drop highlight overlay on groups during drag */}
      {dragGhost && dragOverGroup && dragOverGroup !== UNGROUPED_DROP_TARGET && (
        <style>{`
          [data-sidebar-group="${dragOverGroup}"] {
            background: rgba(99, 102, 241, 0.08);
            border-radius: 6px;
          }
        `}</style>
      )}
    </div>
  );
}
