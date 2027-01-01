// Extracted verbatim from Projects.tsx (behavior-preserving refactor).

import { useState, useEffect, useCallback, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AgentIcon } from "../../../../components/AgentIcon";
import {
  AlertCircle, Archive, ChevronDown, FolderOpen, FolderSearch, Layers, LayoutGrid, MessagesSquare, Plus, RefreshCw, Search, Settings, Table2,
} from "lucide-react";
import { mostUrgentState, type SessionCounts, type SessionState } from "../../../../lib/agentSessions";
import AreaSwitcher, { type SwitcherArea } from "../AreaSwitcher";
import SessionDot from "../../../utilities/agent-sessions/SessionDot";
import { isCheckFailed, isDrifted, isInSync, relativeTime } from "../helpers";
import type { Project, ProjectDriftState, ProjectSummary } from "../types";
import {
  archivedProjectKeys,
  projectKeyOf,
  projectLabelFor,
  projectLabels,
  projectLabelText,
  type ProjectLabel,
} from "../../../../lib/projectIdentity";
import { ProjectNameLabel } from "../../../../components/ProjectNameLabel";
import { useShowArchivedProjects } from "../../../../lib/showArchivedProjects";
import {
  TOOLBAR_FIELD,
  TOOLBAR_ICON_SIZE,
  TOOLBAR_LABEL,
  TOOLBAR_SEGMENTED_GROUP,
  toolbarButton,
  toolbarSegment,
} from "./toolbar";

/** One section in the grouped projects view (a named group, or ungrouped). */
interface ProjectGroupSection {
  id: string;
  label: string;
  /** Project local_keys. */
  projects: string[];
}

interface ProjectsOverviewProps {
  /** Project local_keys, in display order. */
  projects: string[];
  /** Registered projects, for display names and group-member lookup. */
  summaries: ProjectSummary[];
  projectsLoading: boolean;
  /** Keyed by local_key. */
  projectDetails: Map<string, Project>;
  /** Keyed by local_key. */
  driftByProject: Record<string, ProjectDriftState>;
  onSelect: (projectKey: string) => void;
  onCreate: () => void;
  /** Opens the Find projects dialog. */
  onFindProjects?: () => void;
  onSyncAll?: () => void;
  syncAllStatus?: "idle" | "syncing";
  /** Checks every project for drift now, ignoring the 5-minute throttle. */
  onRefreshChecks?: () => void;
  /** True while a check of every project runs. */
  checksRunning?: boolean;
  /** Epoch milliseconds when the last check of every project finished, or null. */
  lastCheckedAt?: number | null;
  /** When set, only show projects belonging to this group. */
  filterGroup?: string | null;
  /** Opens a project group's settings page. Shown as a button when a group is selected (VEL-507). */
  onOpenGroupSettings?: (groupName: string) => void;
  /**
   * Agent session counts, keyed by local_key. A project with no entry has
   * no sessions. Only read when `onShowSessions` is set.
   */
  sessionCounts?: ReadonlyMap<string, SessionCounts>;
  /**
   * Opens a project's Sessions area. When unset (agents are off), cards
   * show nothing about sessions.
   */
  onShowSessions?: (projectKey: string) => void;
  /**
   * Opens the Sessions view of this page's scope: every project, the
   * group, or Other Projects. When set (agents are on), the switcher shows
   * Sessions. With it or `onShowScopePulls` set, an area switcher replaces
   * the Group Settings button.
   */
  onShowScopeSessions?: () => void;
  /**
   * Opens the Agent Map of this page's scope. When set (agents are on),
   * the switcher shows Map after Sessions.
   */
  onShowScopeMap?: () => void;
  /** Opens Queues. Set on the All page only, while agents are on. */
  onShowScopeQueues?: () => void;
  /**
   * Opens the Pull Requests view of this page's scope. When set (the
   * GitHub plugin is on), the switcher shows Pull Requests.
   */
  onShowScopePulls?: () => void;
}

/** The most urgent running state in `counts`, or null when nothing runs. */
function countsState(counts: SessionCounts): SessionState | null {
  if (counts.needsYou > 0) return "needsYou";
  if (counts.waiting > 0) return "waiting";
  if (counts.working > 0) return "working";
  if (counts.onOthers > 0) return "onOthers";
  return null;
}

/** Read-only on this machine, on its own or through a read-only parent folder. */
function isReadOnlyHere(project: Project | undefined): boolean {
  return project?.local_read_only === true || Boolean(project?.read_only_owner);
}

/** The label an archived project shows in place of its sync state. */
function ArchivedBadge() {
  return (
    <span className="inline-flex items-center gap-1 text-[11px] text-text-muted/60">
      <Archive size={10} className="flex-shrink-0" />
      Archived
    </span>
  );
}

function ProjectStatusBadge({
  drift,
  missingDir,
  readOnly,
  archived,
}: {
  drift: ProjectDriftState | undefined;
  missingDir?: boolean;
  readOnly?: boolean;
  archived?: boolean;
}) {
  // Archived projects are not synced or checked for drift.
  if (archived) {
    return <ArchivedBadge />;
  }
  if (missingDir) {
    return <span className="text-[11px] text-danger">Missing folder</span>;
  }
  // Read-only projects are never synced or checked for drift.
  if (readOnly) {
    return <span className="text-[11px] text-text-muted/45">Read only</span>;
  }
  if (isCheckFailed(drift)) {
    return (
      <span className="text-[11px] text-danger" title={drift.error}>
        Check failed
      </span>
    );
  }
  if (isDrifted(drift)) {
    return <span className="text-[11px] text-warning">Drifted</span>;
  }
  if (isInSync(drift)) {
    return <span className="text-[11px] text-text-muted/45">Synced</span>;
  }
  return <span className="text-[11px] text-text-muted/30">Checking…</span>;
}

/** The running states a card counts, in the order it shows them, with their words. */
const CARD_SESSION_STATES: readonly { state: SessionState; label: string }[] = [
  { state: "needsYou", label: "needs you" },
  { state: "working", label: "working" },
  { state: "waiting", label: "waiting for you" },
  { state: "onOthers", label: "waiting on others" },
];

/**
 * A card's session line: a dot and count for each running state with
 * sessions in it, then a button that opens the project's session list.
 */
function ProjectSessionsRow({
  counts,
  projectName,
  onShow,
}: {
  counts: SessionCounts;
  projectName: string;
  onShow: () => void;
}) {
  const shown = CARD_SESSION_STATES.filter(({ state }) => counts[state] > 0);
  return (
    <div className="flex w-full items-center justify-between gap-2 pl-11 pr-3 pb-2.5 -mt-1">
      <div className="min-w-0 truncate text-[11px] text-text-muted" data-testid="project-session-status">
        {shown.length === 0
          ? <span className="text-text-muted/45">No sessions running</span>
          : shown.map(({ state, label }, i) => (
              <span key={state} className={state === "needsYou" ? "font-medium text-warning" : undefined}>
                {i > 0 && <span className="text-text-muted/45"> · </span>}
                <SessionDot state={state} /> {counts[state]} {label}
              </span>
            ))}
      </div>
      <button
        type="button"
        onClick={onShow}
        aria-label={`Show sessions for ${projectName}`}
        title="Open this project's sessions"
        className="flex flex-shrink-0 items-center gap-1 rounded-md border border-border-strong/40 px-1.5 py-0.5 text-[11px] text-text-muted transition-colors hover:bg-bg-sidebar hover:text-text-base"
      >
        <MessagesSquare size={12} className="flex-shrink-0" />
        Sessions
      </button>
    </div>
  );
}

/** Group members from `read_group`: local_keys, or stored values no project has. */
function groupMembers(group: { projects?: unknown }): string[] {
  return Array.isArray(group.projects)
    ? group.projects.filter((m): m is string => typeof m === "string")
    : [];
}

function ProjectCard({
  projectKey,
  label,
  project,
  drift,
  onSelect,
  sessionCounts,
  onShowSessions,
  archived,
}: {
  projectKey: string;
  /** Name, plus a folder hint where another project has the same name. */
  label: ProjectLabel;
  /** Archived on this machine: shown with an Archived label, not a sync state. */
  archived: boolean;
  project: Project | undefined;
  drift: ProjectDriftState | undefined;
  onSelect: (projectKey: string) => void;
  /** Undefined when the project has no sessions. */
  sessionCounts: SessionCounts | undefined;
  /** Unset when agents are off. */
  onShowSessions: ((projectKey: string) => void) | undefined;
}) {
  const isMissingDir = project?.directory_missing === true;
  const isConfigured = !!(project?.directory && (project?.agents?.length ?? 0) > 0);
  // Read-only and archived projects are never checked, so a leftover
  // failure is not shown.
  const checkError =
    isConfigured && !isMissingDir && !isReadOnlyHere(project) && !archived && isCheckFailed(drift)
      ? drift.error
      : null;

  const totalSkills = (project?.skills?.length ?? 0) + (project?.custom_skills?.length ?? 0);
  const mcpCount = project?.mcp_servers?.length ?? 0;
  const totalRules =
    Object.values(project?.file_rules ?? {}).reduce((sum, arr) => sum + arr.length, 0) +
    (project?.custom_rules?.length ?? 0);
  const subAgentCount = (project?.custom_agents?.length ?? 0) + (project?.user_agents?.length ?? 0);
  const commandCount = (project?.custom_commands?.length ?? 0) + (project?.user_commands?.length ?? 0);
  const dateLabel = project?.updated_at
    ? new Date(project.updated_at).toLocaleDateString(undefined, { month: "short", day: "numeric" })
    : null;

  const metricParts = [
    `${totalSkills} skills`,
    `${mcpCount} mcp`,
    `${totalRules} rules`,
    `${subAgentCount} agents`,
    `${commandCount} cmds`,
  ];
  if (dateLabel) metricParts.push(dateLabel);

  const showSessions = onShowSessions !== undefined && sessionCounts !== undefined && sessionCounts.total > 0;

  // The card is a box holding two buttons, because the Sessions button
  // cannot sit inside the button that opens the project.
  return (
    <div className="group w-full bg-bg-input border border-border-strong/35 hover:border-border-strong/60 rounded-lg flex flex-col transition-colors hover:bg-surface-hover">
      <button
        type="button"
        onClick={() => onSelect(projectKey)}
        className="w-full text-left rounded-lg px-3 py-2.5 flex flex-col gap-1"
      >
        {/*
          Buttons shrink-wrap flex children unless the row is explicitly full-width.
          Use justify-between + w-full so agents pin to the right edge.
        */}
        <div className="flex w-full items-start justify-between gap-2.5">
          <div className="flex min-w-0 items-start gap-2.5">
            <div className="flex h-6 w-6 flex-shrink-0 items-center justify-center rounded-md border border-border-strong/40 text-text-muted/70">
              {isMissingDir ? (
                <AlertCircle size={13} className="flex-shrink-0 text-danger" />
              ) : (
                <FolderOpen size={13} className="flex-shrink-0" />
              )}
            </div>
            <div className="min-w-0">
              <ProjectNameLabel
                label={label}
                className="block text-[13px] font-medium text-text-base leading-snug truncate"
              />
              {isConfigured || archived ? (
                <ProjectStatusBadge
                  drift={drift}
                  missingDir={isMissingDir}
                  readOnly={isReadOnlyHere(project)}
                  archived={archived}
                />
              ) : (
                <div className="text-[11px] text-warning/80">No agents configured</div>
              )}
            </div>
          </div>
          {(project?.agents?.length ?? 0) > 0 && (
            <div className="flex flex-shrink-0 items-center gap-1.5 pt-0.5">
              {(project?.agents ?? []).map((agentId) => (
                <AgentIcon key={agentId} agentId={agentId} size={14} />
              ))}
            </div>
          )}
        </div>

        {isMissingDir && (
          <div className="pl-8 text-[11px] text-danger/80">Folder not found — relink required</div>
        )}

        {checkError && (
          <div className="pl-8 text-[11px] text-danger/80 leading-snug line-clamp-2 break-words" title={checkError}>
            Could not check for changes: {checkError}
          </div>
        )}

        <div className="pl-8 grid grid-rows-[0fr] group-hover:grid-rows-[1fr] group-has-[:focus-visible]:grid-rows-[1fr] transition-[grid-template-rows] duration-200 ease-out">
          <div className="overflow-hidden text-[11px] text-text-muted/40">
            {metricParts.join(" · ")}
          </div>
        </div>
      </button>
      {showSessions && (
        <ProjectSessionsRow
          counts={sessionCounts}
          projectName={projectLabelText(label)}
          onShow={() => onShowSessions(projectKey)}
        />
      )}
    </div>
  );
}

// ── Projects Health Bar ───────────────────────────────────────────────────────

interface ProjectsHealthBarProps {
  projects: string[];
  projectDetails: Map<string, Project>;
  driftByProject: Record<string, ProjectDriftState>;
  /** Optional label shown on the left (group name or "Projects"). */
  label?: string;
  /** Runs the check now. The Refresh button is hidden without it. */
  onRefresh?: () => void;
  refreshing?: boolean;
  lastCheckedAt?: number | null;
}

function ProjectsHealthBar({
  projects,
  projectDetails,
  driftByProject,
  label,
  onRefresh,
  refreshing = false,
  lastCheckedAt = null,
}: ProjectsHealthBarProps) {
  if (projects.length === 0) return null;

  const total = projects.length;
  const synced = projects.filter((n) => isInSync(driftByProject[n])).length;
  const drifted = projects.filter((n) => isDrifted(driftByProject[n])).length;
  const failed = projects.filter(
    (n) => isCheckFailed(driftByProject[n]) && !isReadOnlyHere(projectDetails.get(n)),
  ).length;
  // Read-only projects are never checked, so they are not "checking" either.
  const checking = projects.filter(
    (n) => driftByProject[n] === undefined && !isReadOnlyHere(projectDetails.get(n)),
  ).length;

  let fullyConfigured = 0;
  for (const name of projects) {
    const p = projectDetails.get(name);
    if (!p) continue;
    if ((p.agents?.length ?? 0) > 0 && !!p.directory) fullyConfigured++;
  }

  const syncedPct = total > 0 ? Math.round((synced / total) * 100) : 0;
  const driftedPct = total > 0 ? Math.round((drifted / total) * 100) : 0;
  const failedPct = total > 0 ? Math.round((failed / total) * 100) : 0;
  const checkingPct = total > 0 ? Math.max(0, 100 - syncedPct - driftedPct - failedPct) : 0;
  const title = label && label.length > 0 ? label : "Projects";

  return (
    <div className="border-b border-border-strong/30 px-5 py-2.5 flex items-center gap-4 bg-bg-base">
      <div className="flex items-baseline gap-2 min-w-0 flex-shrink-0">
        <span className="text-[13px] font-semibold text-text-base truncate">{title}</span>
        <span className="text-[12px] text-text-muted/50 tabular-nums whitespace-nowrap">
          {total} {total === 1 ? "project" : "projects"}
        </span>
      </div>

      {checking < total && (
        <div
          className="w-40 max-w-[30%] h-1 rounded-full overflow-hidden flex flex-shrink-0"
          style={{ background: "var(--health-checking)" }}
          title={`${synced} synced, ${drifted} drifted, ${failed} check failed, ${checking} checking`}
        >
          {syncedPct > 0 && (
            <div className="h-full transition-all" style={{ width: `${syncedPct}%`, background: "var(--health-synced)" }} />
          )}
          {driftedPct > 0 && (
            <div className="h-full transition-all" style={{ width: `${driftedPct}%`, background: "var(--health-drifted)" }} />
          )}
          {failedPct > 0 && (
            <div className="h-full transition-all" style={{ width: `${failedPct}%`, background: "var(--health-failed)" }} />
          )}
          {checkingPct > 0 && (
            <div className="h-full transition-all" style={{ width: `${checkingPct}%`, background: "var(--health-checking)" }} />
          )}
        </div>
      )}

      <div className="flex items-center gap-2.5 text-[11px] text-text-muted/60 min-w-0 flex-wrap">
        {synced > 0 && <span>{synced} synced</span>}
        {drifted > 0 && (
          <span style={{ color: "var(--health-drifted)" }}>{drifted} drifted</span>
        )}
        {failed > 0 && <span className="text-danger">{failed} check failed</span>}
        {checking > 0 && <span>{checking} checking…</span>}
        {fullyConfigured < total && (
          <span>{total - fullyConfigured} unconfigured</span>
        )}
      </div>

      {onRefresh && (
        <button
          onClick={onRefresh}
          disabled={refreshing}
          title={
            lastCheckedAt === null
              ? "Check every project for changes now"
              : `Last checked at ${new Date(lastCheckedAt).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}. Check every project for changes now.`
          }
          className={`${toolbarButton()} ml-auto`}
        >
          <RefreshCw size={TOOLBAR_ICON_SIZE} className={refreshing ? "animate-spin" : ""} />
          {refreshing ? "Checking…" : "Refresh"}
        </button>
      )}
    </div>
  );
}

/** Compact section heading used when projects are partitioned by group. */
function GroupSectionHeader({
  label,
  projects,
  projectDetails,
  driftByProject,
}: {
  label: string;
  projects: string[];
  projectDetails: Map<string, Project>;
  driftByProject: Record<string, ProjectDriftState>;
}) {
  const total = projects.length;
  const synced = projects.filter((n) => isInSync(driftByProject[n])).length;
  const drifted = projects.filter((n) => isDrifted(driftByProject[n])).length;
  // Read-only projects are never checked, so a leftover failure is not counted.
  const failed = projects.filter(
    (n) => isCheckFailed(driftByProject[n]) && !isReadOnlyHere(projectDetails.get(n)),
  ).length;
  const parts: { key: string; text: string; className?: string }[] = [];
  if (synced > 0) parts.push({ key: "synced", text: `${synced} synced` });
  if (drifted > 0) parts.push({ key: "drifted", text: `${drifted} drifted`, className: "text-health-drifted" });
  if (failed > 0) parts.push({ key: "failed", text: `${failed} check failed`, className: "text-danger" });

  return (
    <div className="flex items-baseline gap-2.5 min-w-0">
      <h2 className="text-[13px] font-semibold text-text-base truncate">{label}</h2>
      <span className="text-[12px] text-text-muted/50 tabular-nums whitespace-nowrap">
        {total} {total === 1 ? "project" : "projects"}
      </span>
      {parts.length > 0 && (
        <span className="text-[11px] text-text-muted/50 whitespace-nowrap">
          {parts.map((part, i) => (
            <span key={part.key}>
              {i > 0 && " · "}
              <span className={part.className}>{part.text}</span>
            </span>
          ))}
        </span>
      )}
    </div>
  );
}


// ─────────────────────────────────────────────────────────────────────────────

export function ProjectsOverview({ projects, summaries, projectsLoading, projectDetails, driftByProject, onSelect, onCreate, onFindProjects, onSyncAll, syncAllStatus, onRefreshChecks, checksRunning = false, lastCheckedAt = null, filterGroup = null, onOpenGroupSettings, sessionCounts, onShowSessions, onShowScopeSessions, onShowScopeMap, onShowScopeQueues, onShowScopePulls }: ProjectsOverviewProps) {
  const nameByKey = new Map(summaries.map((s) => [projectKeyOf(s), s.name] as const));
  const displayName = (key: string): string => nameByKey.get(key) ?? key;
  // Cards and rows mark archived projects with a badge, so labels leave them plain.
  const labels = useMemo(() => projectLabels(summaries, { markArchived: false }), [summaries]);
  const labelFor = (key: string): ProjectLabel => projectLabelFor(labels, key, displayName(key));

  const [searchQuery, setSearchQuery] = useState("");
  // Archived projects are hidden unless the user turns on Show archived.
  // The choice is shared with the sidebar (see showArchivedProjects.ts).
  const [showArchived, setShowArchived] = useShowArchivedProjects();
  const archivedKeys = useMemo(() => archivedProjectKeys(summaries), [summaries]);
  const shownProjects = useMemo(
    () => (showArchived ? projects : projects.filter((key) => !archivedKeys.has(key))),
    [projects, showArchived, archivedKeys],
  );
  /** Keys whose sync state is counted: archived projects are never checked. */
  const countable = (keys: string[]): string[] => keys.filter((key) => !archivedKeys.has(key));
  const [sortOrder, setSortOrder] = useState<"alphabetical" | "created" | "updated" | "last_activity">("alphabetical");
  // Projects can be displayed as a card grid or a compact table. The choice is
  // persisted per-machine so it survives navigation and restarts.
  const VIEW_MODE_KEY = "automatic.projects.viewMode";
  const SHOW_GROUPS_KEY = "automatic.projects.showGroups";
  const [viewMode, setViewMode] = useState<"grid" | "table">(() => {
    const stored = localStorage.getItem(VIEW_MODE_KEY);
    return stored === "table" ? "table" : "grid";
  });
  const selectViewMode = (mode: "grid" | "table") => {
    setViewMode(mode);
    localStorage.setItem(VIEW_MODE_KEY, mode);
  };
  // When true (and not filtered to a single group), render all projects in
  // sections by Project Group, with ungrouped projects last.
  const [showGroups, setShowGroups] = useState(() => {
    return localStorage.getItem(SHOW_GROUPS_KEY) === "true";
  });
  const toggleShowGroups = () => {
    setShowGroups((prev) => {
      const next = !prev;
      localStorage.setItem(SHOW_GROUPS_KEY, String(next));
      return next;
    });
  };
  const [groupProjectNames, setGroupProjectNames] = useState<Set<string> | null>(null);
  /** For "__ungrouped__" filter: set of all projects that ARE in some group. */
  const [allGroupedNames, setAllGroupedNames] = useState<Set<string> | null>(null);
  /** Sections for the "Show Groups" layout (all groups + ungrouped). null = not loaded yet. */
  const [groupSections, setGroupSections] = useState<ProjectGroupSection[] | null>(null);

  /** Load all grouped project keys (union of every group's members). */
  const loadAllGroupedNames = async (): Promise<Set<string>> => {
    const grouped = new Set<string>();
    try {
      const groupNames: string[] = await invoke("list_groups");
      for (const name of groupNames) {
        try {
          const raw: string = await invoke("read_group", { name });
          const g = JSON.parse(raw);
          for (const p of groupMembers(g)) grouped.add(p);
        } catch { /* skip */ }
      }
    } catch { /* skip */ }
    return grouped;
  };

  /** Build ordered sections: each group (A–Z), then ungrouped leftovers. */
  const loadGroupSections = useCallback(async (allProjects: string[]): Promise<ProjectGroupSection[]> => {
    const projectSet = new Set(allProjects);
    const sections: ProjectGroupSection[] = [];
    const inAnyGroup = new Set<string>();
    try {
      const groupNames: string[] = await invoke("list_groups");
      for (const name of [...groupNames].sort((a, b) => a.localeCompare(b))) {
        try {
          const raw: string = await invoke("read_group", { name });
          const g = JSON.parse(raw);
          const members = groupMembers(g).filter((p) => projectSet.has(p));
          for (const p of members) inAnyGroup.add(p);
          if (members.length === 0) continue;
          sections.push({ id: name, label: name, projects: members });
        } catch { /* skip unreadable group */ }
      }
    } catch { /* no groups */ }
    const ungrouped = allProjects.filter((p) => !inAnyGroup.has(p));
    if (ungrouped.length > 0) {
      sections.push({ id: "__ungrouped__", label: "Other Projects", projects: ungrouped });
    }
    return sections;
  }, []);

  // Load group members when filterGroup changes
  useEffect(() => {
    if (!filterGroup) { setGroupProjectNames(null); setAllGroupedNames(null); return; }
    let cancelled = false;
    if (filterGroup === "__ungrouped__") {
      loadAllGroupedNames().then((grouped) => {
        if (!cancelled) setAllGroupedNames(grouped);
      });
    } else {
      (async () => {
        try {
          const raw: string = await invoke("read_group", { name: filterGroup });
          const g = JSON.parse(raw);
          if (!cancelled) setGroupProjectNames(new Set(groupMembers(g)));
        } catch {
          if (!cancelled) setGroupProjectNames(new Set());
        }
      })();
    }
    return () => { cancelled = true; };
  }, [filterGroup]);

  // Re-load group members when groups change externally
  useEffect(() => {
    if (!filterGroup) return;
    const handler = () => {
      if (filterGroup === "__ungrouped__") {
        loadAllGroupedNames().then(setAllGroupedNames);
      } else {
        invoke<string>("read_group", { name: filterGroup }).then((raw) => {
          const g = JSON.parse(raw);
          setGroupProjectNames(new Set(groupMembers(g)));
        }).catch(() => setGroupProjectNames(new Set()));
      }
    };
    window.addEventListener("groups-updated", handler);
    return () => window.removeEventListener("groups-updated", handler);
  }, [filterGroup]);

  // Load group sections when "Show Groups" is on (and not filtered to one group)
  const groupingActive = showGroups && !filterGroup;
  useEffect(() => {
    if (!groupingActive) {
      setGroupSections(null);
      return;
    }
    let cancelled = false;
    loadGroupSections(shownProjects).then((sections) => {
      if (!cancelled) setGroupSections(sections);
    });
    return () => { cancelled = true; };
  }, [groupingActive, shownProjects, loadGroupSections]);

  useEffect(() => {
    if (!groupingActive) return;
    const handler = () => {
      loadGroupSections(shownProjects).then(setGroupSections);
    };
    window.addEventListener("groups-updated", handler);
    window.addEventListener("project-added", handler);
    window.addEventListener("project-removed", handler);
    return () => {
      window.removeEventListener("groups-updated", handler);
      window.removeEventListener("project-added", handler);
      window.removeEventListener("project-removed", handler);
    };
  }, [groupingActive, shownProjects, loadGroupSections]);

  const getSortTimestamp = (project: Project | undefined, key: "created" | "updated" | "last_activity"): number => {
    if (!project) return 0;
    if (key === "created") return new Date(project.created_at ?? 0).getTime();
    if (key === "updated") return new Date(project.updated_at ?? 0).getTime();
    return new Date(project.last_activity ?? project.updated_at ?? project.created_at ?? 0).getTime();
  };

  const sortNames = (names: string[]) => {
    return [...names].sort((a, b) => {
      if (sortOrder === "alphabetical") return displayName(a).localeCompare(displayName(b));
      const aTime = getSortTimestamp(projectDetails.get(a), sortOrder);
      const bTime = getSortTimestamp(projectDetails.get(b), sortOrder);
      return bTime - aTime;
    });
  };

  const matchesSearch = (key: string): boolean => {
    const query = searchQuery.trim().toLowerCase();
    if (!query) return true;
    const details = projectDetails.get(key);
    return (
      projectLabelText(labelFor(key)).toLowerCase().includes(query) ||
      (details?.directory ?? "").toLowerCase().includes(query) ||
      (details?.agents ?? []).some((agent) => agent.toLowerCase().includes(query))
    );
  };

  // Apply group filter then search filter. `scopeProjects` keeps archived
  // projects, so the empty state can tell "none here" from "all hidden".
  const scopeProjects = filterGroup === "__ungrouped__" && allGroupedNames
    ? projects.filter((n) => !allGroupedNames.has(n))
    : groupProjectNames
      ? projects.filter((n) => groupProjectNames.has(n))
      : projects;
  const baseProjects = showArchived ? scopeProjects : scopeProjects.filter((n) => !archivedKeys.has(n));
  const hiddenArchivedCount = scopeProjects.length - baseProjects.length;
  const filteredProjects = sortNames(baseProjects.filter(matchesSearch));

  // Grouped view: same search + sort, but partitioned into sections
  const filteredSections: ProjectGroupSection[] =
    groupingActive && groupSections
      ? groupSections
          .map((section) => ({
            ...section,
            projects: sortNames(section.projects.filter(matchesSearch)),
          }))
          .filter((section) => section.projects.length > 0)
      : [];
  const groupsReady = !groupingActive || groupSections !== null;

  const renderCardGrid = (names: string[]) => (
    <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
      {names.map((key) => (
        <ProjectCard
          key={key}
          projectKey={key}
          label={labelFor(key)}
          project={projectDetails.get(key)}
          drift={driftByProject[key]}
          onSelect={onSelect}
          sessionCounts={sessionCounts?.get(key)}
          onShowSessions={onShowSessions}
          archived={archivedKeys.has(key)}
        />
      ))}
    </div>
  );

  const renderTable = (names: string[]) => (
    <div className="overflow-x-auto rounded-lg border border-border-strong/40 bg-bg-input/40">
      <table className="w-full border-collapse text-[12px]">
        <thead>
          <tr className="border-b border-border-strong/40 text-left text-[11px] font-medium uppercase tracking-wide text-text-muted">
            <th className="px-3 py-2 font-medium">Project</th>
            <th className="px-3 py-2 font-medium">Status</th>
            <th className="px-3 py-2 font-medium text-right" title="Agents">Agents</th>
            <th className="px-3 py-2 font-medium text-right" title="Skills">Skills</th>
            <th className="px-3 py-2 font-medium text-right" title="MCP servers">MCP</th>
            <th className="px-3 py-2 font-medium text-right" title="Rules">Rules</th>
            <th className="px-3 py-2 font-medium text-right" title="Sub-agents">Sub-agents</th>
            <th className="px-3 py-2 font-medium text-right" title="Commands">Commands</th>
            <th className="px-3 py-2 font-medium text-right">Last activity</th>
          </tr>
        </thead>
        <tbody>
          {names.map((key) => {
            const project = projectDetails.get(key);
            const drift = driftByProject[key];
            const label = labelFor(key);
            // Mirror the per-card derivations so both views report identical counts
            // and an identical sync state. A project is only "synced/drifted" once
            // it is configured (has a directory and at least one agent); otherwise
            // the card suppresses the badge and surfaces the configuration gap, and
            // the table must do the same to stay consistent.
            const isMissingDir = project?.directory_missing === true;
            const isConfigured = !!(project?.directory && (project?.agents?.length ?? 0) > 0);
            const agentCount = project?.agents?.length ?? 0;
            const skillsCount = (project?.skills?.length ?? 0) + (project?.custom_skills?.length ?? 0);
            const mcpCount = project?.mcp_servers?.length ?? 0;
            const rulesCount =
              Object.values(project?.file_rules ?? {}).reduce((sum, arr) => sum + arr.length, 0) +
              (project?.custom_rules?.length ?? 0);
            const subAgentCount = (project?.custom_agents?.length ?? 0) + (project?.user_agents?.length ?? 0);
            const commandsCount = (project?.custom_commands?.length ?? 0) + (project?.user_commands?.length ?? 0);
            const directory = project?.directory ?? "";
            const lastActivity = project?.last_activity ?? project?.updated_at ?? project?.created_at ?? null;
            return (
              <tr
                key={key}
                onClick={() => onSelect(key)}
                className="group cursor-pointer border-b border-border-strong/20 last:border-b-0 transition-colors hover:bg-bg-input/70"
              >
                <td className="px-3 py-2">
                  <div className="flex items-center gap-2.5 min-w-0">
                    <div className="w-7 h-7 rounded-md border border-border-strong/40 flex items-center justify-center shrink-0 text-text-muted/70">
                      <FolderOpen size={13} />
                    </div>
                    <div className="min-w-0">
                      <ProjectNameLabel
                        label={label}
                        className="block text-[13px] font-medium text-text-base truncate group-hover:text-brand transition-colors"
                      />
                      {directory && (
                        <div className="text-[11px] text-text-muted truncate">{directory}</div>
                      )}
                    </div>
                  </div>
                </td>
                <td className="px-3 py-2">
                  {archivedKeys.has(key) ? (
                    <ArchivedBadge />
                  ) : isMissingDir ? (
                    <span className="text-[11px] text-danger">Missing folder</span>
                  ) : !isConfigured ? (
                    <span className="text-[11px] text-warning/80">No agents</span>
                  ) : isReadOnlyHere(project) ? (
                    <span className="text-[11px] text-text-muted/50">Read only</span>
                  ) : isCheckFailed(drift) ? (
                    <span className="text-[11px] text-danger" title={drift.error}>Check failed</span>
                  ) : isDrifted(drift) ? (
                    <span className="text-[11px] text-warning">Drifted</span>
                  ) : isInSync(drift) ? (
                    <span className="text-[11px] text-text-muted/50">Synced</span>
                  ) : (
                    <span className="text-[11px] text-text-muted">—</span>
                  )}
                </td>
                <td className="px-3 py-2 text-right tabular-nums text-text-base">{agentCount}</td>
                <td className="px-3 py-2 text-right tabular-nums text-text-base">{skillsCount}</td>
                <td className="px-3 py-2 text-right tabular-nums text-text-base">{mcpCount}</td>
                <td className="px-3 py-2 text-right tabular-nums text-text-base">{rulesCount}</td>
                <td className="px-3 py-2 text-right tabular-nums text-text-base">{subAgentCount}</td>
                <td className="px-3 py-2 text-right tabular-nums text-text-base">{commandsCount}</td>
                <td className="px-3 py-2 text-right text-[11px] text-text-muted whitespace-nowrap">
                  {lastActivity ? relativeTime(lastActivity) : "—"}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );

  // The area switcher: Sessions and Map (agents on), Projects, Settings (a
  // group only), Queues (agents on, All only) and Pull Requests (GitHub
  // plugin on). This page is Projects,
  // pressed here. With neither Sessions nor Pull Requests on there is no
  // switcher, and a group shows the Group Settings button.
  const realGroup = filterGroup && filterGroup !== "__ungrouped__" ? filterGroup : null;
  const otherViews = onShowScopeSessions !== undefined || onShowScopeMap !== undefined || onShowScopeQueues !== undefined || onShowScopePulls !== undefined;
  const scopeAreas: SwitcherArea[] = [
    ...(onShowScopeSessions ? (["sessions"] as const) : []),
    ...(onShowScopeMap ? (["map"] as const) : []),
    "projects",
    ...(realGroup ? (["settings"] as const) : []),
    ...(onShowScopeQueues ? (["queues"] as const) : []),
    ...(onShowScopePulls ? (["pulls"] as const) : []),
  ];
  const scopeState = onShowScopeSessions
    ? mostUrgentState(baseProjects.map((key) => {
      const counts = sessionCounts?.get(key);
      return counts ? countsState(counts) : null;
    }))
    : null;
  const scopeSwitcher = otherViews ? (
    <AreaSwitcher
      label={realGroup ? "Group area" : "Workspace area"}
      area="projects"
      areas={scopeAreas}
      sessionState={scopeState}
      onChange={(next) => {
        if (next === "sessions") onShowScopeSessions?.();
        else if (next === "map") onShowScopeMap?.();
        else if (next === "queues") onShowScopeQueues?.();
        else if (next === "pulls") onShowScopePulls?.();
        else if (next === "settings" && realGroup) onOpenGroupSettings?.(realGroup);
      }}
    />
  ) : null;

  const syncAllLabel = syncAllStatus === "syncing" ? "Syncing…" : "Sync all";

  return (
    <div className="flex-1 h-full overflow-y-auto custom-scrollbar bg-bg-base">
      {/* Top bar */}
      {/* The bar is a size container. Below 1200px the text buttons show only
          their icons, and if that still does not fit, the controls wrap to a
          second row instead of drawing over the area switcher. */}
      <div className="@container px-6 py-3 border-b border-border-strong/40 ui2:border-line ui2:px-2 ui2:py-2 flex flex-wrap items-center justify-between gap-x-3 gap-y-2 bg-bg-base/50 flex-shrink-0">
        <div className="flex min-w-0 items-center gap-3">
          {scopeSwitcher}
          {/* The plain Workspace page shows no title. Only a group or Other Projects is named. */}
          {filterGroup && (
            <span className="truncate text-[13px] font-semibold text-text-muted tracking-wide uppercase ui2:font-medium ui2:normal-case ui2:tracking-normal">
              {filterGroup === "__ungrouped__" ? "Other Projects" : filterGroup}
            </span>
          )}
          {/* "__ungrouped__" is the Other Projects view, not a group, so it has no settings. */}
          {!scopeSwitcher && onOpenGroupSettings && realGroup && (
            <button
              onClick={() => onOpenGroupSettings(realGroup)}
              title={`Open the settings for ${realGroup}`}
              className={toolbarButton()}
            >
              <Settings size={TOOLBAR_ICON_SIZE} /> Group Settings
            </button>
          )}
        </div>
        <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
          <div className="relative">
            <Search size={TOOLBAR_ICON_SIZE} className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-text-muted" />
            <input
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search projects"
              className={`${TOOLBAR_FIELD} w-32 @[1200px]:w-44 pl-7 pr-2`}
            />
          </div>
          <div className={TOOLBAR_SEGMENTED_GROUP} role="group" aria-label="Project view mode">
            <button
              onClick={() => selectViewMode("grid")}
              aria-label="Card view"
              aria-pressed={viewMode === "grid"}
              title="Card view"
              className={toolbarSegment(viewMode === "grid")}
            >
              <LayoutGrid size={TOOLBAR_ICON_SIZE} />
            </button>
            <button
              onClick={() => selectViewMode("table")}
              aria-label="Table view"
              aria-pressed={viewMode === "table"}
              title="Table view"
              className={toolbarSegment(viewMode === "table")}
            >
              <Table2 size={TOOLBAR_ICON_SIZE} />
            </button>
          </div>
          {!filterGroup && (
            <button
              onClick={toggleShowGroups}
              aria-pressed={showGroups}
              aria-label="Show Groups"
              title={showGroups ? "Show all projects in one list" : "Group projects by Project Group"}
              className={toolbarButton(showGroups ? "active" : "default")}
            >
              <Layers size={TOOLBAR_ICON_SIZE} />
              <span className={TOOLBAR_LABEL}>Show Groups</span>
            </button>
          )}
          {(showArchived || archivedKeys.size > 0) && (
            <button
              onClick={() => setShowArchived(!showArchived)}
              aria-pressed={showArchived}
              aria-label="Show archived"
              title={showArchived ? "Hide archived projects" : "Show archived projects"}
              className={toolbarButton(showArchived ? "active" : "default")}
            >
              <Archive size={TOOLBAR_ICON_SIZE} />
              <span className={TOOLBAR_LABEL}>Show archived</span>
            </button>
          )}
          <div className="relative">
            <select
              value={sortOrder}
              onChange={(e) => setSortOrder(e.target.value as "alphabetical" | "created" | "updated" | "last_activity")}
              className={`${TOOLBAR_FIELD} min-w-[120px] appearance-none px-2.5 pr-7 shadow-none`}
              aria-label="Sort projects"
            >
              <option value="alphabetical">Alphabetical</option>
              <option value="created">Created</option>
              <option value="updated">Updated</option>
              <option value="last_activity">Last Activity</option>
            </select>
            <ChevronDown
              size={TOOLBAR_ICON_SIZE}
              className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2 text-text-muted"
            />
          </div>
          {onSyncAll && projects.some((n) => isDrifted(driftByProject[n])) && (
            <button
              onClick={onSyncAll}
              disabled={syncAllStatus === "syncing"}
              aria-label={syncAllLabel}
              title={syncAllLabel}
              className={toolbarButton()}
            >
              <RefreshCw size={TOOLBAR_ICON_SIZE} className={syncAllStatus === "syncing" ? "animate-spin" : ""} />
              <span className={TOOLBAR_LABEL}>{syncAllLabel}</span>
            </button>
          )}
          {onFindProjects && (
            <button onClick={onFindProjects} aria-label="Find Projects" title="Find Projects" className={toolbarButton()}>
              <FolderSearch size={TOOLBAR_ICON_SIZE} /> <span className={TOOLBAR_LABEL}>Find Projects</span>
            </button>
          )}
          <button onClick={onCreate} aria-label="Add Project" title="Add Project" className={toolbarButton("primary")}>
            <Plus size={TOOLBAR_ICON_SIZE} /> <span className={TOOLBAR_LABEL}>Add Project</span>
          </button>
        </div>
      </div>

      {/* Health overview bar — flush full-width */}
      {!projectsLoading && baseProjects.length > 0 && (
        <ProjectsHealthBar
          projects={countable(baseProjects)}
          projectDetails={projectDetails}
          driftByProject={driftByProject}
          label={filterGroup === "__ungrouped__" ? "Other Projects" : filterGroup ? filterGroup : "Projects"}
          onRefresh={onRefreshChecks}
          refreshing={checksRunning}
          lastCheckedAt={lastCheckedAt}
        />
      )}

      <div className="p-6 space-y-5">
        {/* Every project here is archived and hidden. */}
        {!projectsLoading && baseProjects.length === 0 && hiddenArchivedCount > 0 ? (
          <div className="flex flex-col items-center justify-center py-16 text-center border border-border-strong/30 rounded-lg bg-bg-input/40">
            <p className="text-[13px] text-text-base mb-1">
              {hiddenArchivedCount === 1 ? "1 archived project is hidden" : `${hiddenArchivedCount} archived projects are hidden`}
            </p>
            <button
              onClick={() => setShowArchived(true)}
              className="text-[12px] text-text-muted hover:text-text-base underline-offset-2 hover:underline"
            >
              Show archived projects
            </button>
          </div>
        ) : /* Empty state */
        !projectsLoading && baseProjects.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-24 text-center">
            <div className="w-16 h-16 rounded-2xl border border-brand/20 bg-brand/10 flex items-center justify-center mb-5">
              <FolderOpen size={24} className="text-brand" />
            </div>
            <h2 className="text-[16px] font-semibold text-text-base mb-2">No projects yet</h2>
            <p className="text-[13px] text-text-muted mb-6 leading-relaxed max-w-xs">
              Projects group your agent configurations, skills, and MCP servers for a specific codebase.
            </p>
            <button
              onClick={onCreate}
              className="px-4 py-2 bg-brand hover:bg-brand-hover text-white text-[13px] font-medium rounded shadow-sm transition-colors"
            >
              Create Project
            </button>
            {onFindProjects && (
              <button
                onClick={onFindProjects}
                className="mt-3 text-[12px] text-text-muted hover:text-text-base underline-offset-2 hover:underline"
              >
                Or find existing projects in a folder
              </button>
            )}
          </div>
        ) : groupingActive ? (
          !groupsReady ? null : filteredSections.length === 0 ? (
            <div className="flex flex-col items-center justify-center py-16 text-center border border-border-strong/30 rounded-lg bg-bg-input/40">
              <p className="text-[13px] text-text-base mb-1">No matching projects</p>
              <p className="text-[12px] text-text-muted">Try another search term.</p>
            </div>
          ) : (
            <div className="space-y-8">
              {filteredSections.map((section) => (
                <section key={section.id} className="space-y-3">
                  <GroupSectionHeader
                    label={section.label}
                    projects={countable(section.projects)}
                    projectDetails={projectDetails}
                    driftByProject={driftByProject}
                  />
                  {viewMode === "table"
                    ? renderTable(section.projects)
                    : renderCardGrid(section.projects)}
                </section>
              ))}
            </div>
          )
        ) : filteredProjects.length === 0 ? (
          <div className="flex flex-col items-center justify-center py-16 text-center border border-border-strong/30 rounded-lg bg-bg-input/40">
            <p className="text-[13px] text-text-base mb-1">No matching projects</p>
            <p className="text-[12px] text-text-muted">Try another search term.</p>
          </div>
        ) : viewMode === "table" ? (
          renderTable(filteredProjects)
        ) : (
          renderCardGrid(filteredProjects)
        )}
      </div>
    </div>
  );
}
