import { useMemo, useState } from "react";
import { ChevronDown, ChevronRight, LayoutGrid } from "lucide-react";
import { projectKeyOf, projectLabelFor, projectLabels, projectNameForKey } from "../../../lib/projectIdentity";
import { useProjectGroups } from "../../../lib/useProjectGroups";
import { ProjectNameLabel } from "../../../components/ProjectNameLabel";
import { useAgentSessions } from "./AgentSessionsProvider";

/** Where the collapsed groups of this column are kept, apart from the Projects sidebar's. */
const COLLAPSED_KEY = "automatic.sessionProjects.collapsedGroups";
/** Collapse key for the ungrouped section. Group names cannot start with "_". */
const OTHER_PROJECTS = "__ungrouped__";

function loadCollapsed(): Set<string> {
  try {
    const saved = localStorage.getItem(COLLAPSED_KEY);
    return saved ? new Set(JSON.parse(saved) as string[]) : new Set();
  } catch (err) {
    // Unreadable or missing storage: every group starts open.
    console.warn("[agent-sessions] could not read the collapsed groups", err);
    return new Set();
  }
}

/**
 * The Workspace's project column, beside the session list. It lists the
 * projects the way the Projects sidebar does: groups first, then the
 * ungrouped ones. Selecting a project narrows the session list to it and
 * makes it the new session's project. It only selects: editing groups and
 * projects stays on the Projects page.
 *
 * It lists projects that have a folder, since only those can host a
 * session, and any other project that already has sessions.
 */
export default function ProjectColumn({ onShowSessions }: {
  /** Shows the Agent Sessions pane, for when another tab is in front. */
  onShowSessions: () => void;
}) {
  const { sessions, projectFilter, setProjectFilter } = useAgentSessions();
  const { summaries, projects, groups } = useProjectGroups();
  const [collapsed, setCollapsed] = useState<Set<string>>(loadCollapsed);

  const counts = useMemo(() => {
    const byProject = new Map<string, number>();
    for (const s of sessions) byProject.set(s.project, (byProject.get(s.project) ?? 0) + 1);
    return byProject;
  }, [sessions]);

  const shown = useMemo(() => {
    const withFolder = new Set(summaries.filter((s) => s.directory).map(projectKeyOf));
    return projects.filter((key) => withFolder.has(key) || counts.has(key));
  }, [summaries, projects, counts]);

  const labels = useMemo(() => projectLabels(summaries), [summaries]);
  const labelForKey = (key: string) => projectLabelFor(labels, key, projectNameForKey(summaries, key) ?? key);

  const grouped = new Set(groups.flatMap((g) => g.projects));
  const ungrouped = shown.filter((key) => !grouped.has(key));

  const select = (key: string | null) => {
    setProjectFilter(key);
    onShowSessions();
  };

  const toggle = (name: string) => {
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      try {
        localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next]));
      } catch (err) {
        // The state still changes for this visit.
        console.warn("[agent-sessions] could not save the collapsed groups", err);
      }
      return next;
    });
  };

  const countBadge = (n: number) => (
    <span className="shrink-0 text-[11px] tabular-nums text-text-muted/40">{n > 0 ? n : ""}</span>
  );

  const projectRow = (key: string) => {
    const selected = projectFilter === key;
    const count = counts.get(key) ?? 0;
    return (
      <li key={key}>
        <button
          onClick={() => select(key)}
          aria-pressed={selected}
          className={`flex w-full items-center gap-2 rounded-md py-1.5 pl-[34px] pr-3 text-left text-[13px] transition-colors hover:bg-bg-sidebar hover:text-text-base ${
            selected ? "bg-bg-sidebar text-text-base" : count > 0 ? "text-text-muted" : "text-text-muted/50"
          }`}
        >
          <span className="min-w-0 flex-1 truncate">
            <ProjectNameLabel label={labelForKey(key)} />
          </span>
          {countBadge(count)}
        </button>
      </li>
    );
  };

  const header = (id: string, label: string, open: boolean, count: number) => {
    const Chevron = open ? ChevronDown : ChevronRight;
    return (
      <button
        onClick={() => toggle(id)}
        aria-expanded={open}
        className="flex w-full items-center gap-2 rounded-md py-1.5 pl-3 pr-3 text-[13px] font-medium text-text-muted transition-colors hover:bg-bg-sidebar hover:text-text-base"
      >
        <Chevron size={14} className="shrink-0 text-text-muted/60" />
        <span className="min-w-0 flex-1 truncate text-left">{label}</span>
        <span className="shrink-0 text-[11px] tabular-nums text-text-muted/40">{count}</span>
      </button>
    );
  };

  return (
    <div className="space-y-3">
      <button
        onClick={() => select(null)}
        aria-pressed={projectFilter === null}
        className={`flex w-full items-center gap-2.5 rounded-md px-3 py-1.5 text-[13px] font-medium transition-colors ${
          projectFilter === null ? "bg-bg-sidebar text-text-base" : "text-text-muted hover:bg-bg-sidebar hover:text-text-base"
        }`}
      >
        <LayoutGrid size={14} className="shrink-0" />
        <span className="flex-1 text-left">All projects</span>
        {countBadge(sessions.length)}
      </button>

      <div className="space-y-0.5">
        {groups.map((group) => {
          const members = shown.filter((key) => group.projects.includes(key));
          if (members.length === 0) return null;
          const open = !collapsed.has(group.name);
          return (
            <div key={group.name}>
              {header(group.name, group.name, open, members.length)}
              {open && <ul>{members.map(projectRow)}</ul>}
            </div>
          );
        })}
        {ungrouped.length > 0 && (
          <div>
            {header(OTHER_PROJECTS, "Other Projects", !collapsed.has(OTHER_PROJECTS), ungrouped.length)}
            {!collapsed.has(OTHER_PROJECTS) && <ul>{ungrouped.map(projectRow)}</ul>}
          </div>
        )}
      </div>
    </div>
  );
}
