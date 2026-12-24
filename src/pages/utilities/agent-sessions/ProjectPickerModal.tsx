import { uiText } from "../../../lib/i18n";
// The full project picker for a new session: every project, browsed by
// list or searched.

import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Search, Star, X } from "lucide-react";
import { whenLabel } from "../../../lib/agentSessions";
import { Highlighted, OpenSessionsBadge } from "./ProjectPickerParts";
import {
  activityFor,
  pickerLists,
  searchProjects,
  sortByActivity,
  type PickerProject,
  type ProjectActivity,
} from "./projectPickerOptions";
import type { SidebarGroup } from "../../../lib/useProjectGroups";

export interface ProjectPickerModalProps {
  projects: readonly PickerProject[];
  favourites: readonly string[];
  activity: ReadonlyMap<string, ProjectActivity>;
  groups: readonly SidebarGroup[];
  /** Each project's group names, by project key. */
  groupNames: ReadonlyMap<string, readonly string[]>;
  /** The chosen project's key. */
  chosen: string;
  /** Search text to start with, such as what was typed in the dropdown. */
  initialQuery: string;
  onChoose: (key: string) => void;
  /** Star or unstar a project. */
  onFavourite: (key: string, on: boolean) => void;
  onClose: () => void;
}

/**
 * A dialog that lists every project the New session form offers. The left
 * rail picks a list: All projects, Favourites, Open sessions, each project
 * group, and Other projects. Without a search, a list shows its projects by
 * latest session activity. A search always covers every project, best match
 * first; the rail then counts the matches in each list, and picking a list
 * narrows the results. Typing the first letter of a search moves the rail
 * back to All projects.
 *
 * Each row has a star, the name, the folder, an open-sessions badge and the
 * time of the last session. A click, or Enter on the highlighted row,
 * chooses the project and closes the dialog. Escape or a click outside
 * closes it without a change.
 */
export function ProjectPickerModal({
  projects,
  favourites,
  activity,
  groups,
  groupNames,
  chosen,
  initialQuery,
  onChoose,
  onFavourite,
  onClose,
}: ProjectPickerModalProps) {
  const [query, setQuery] = useState(initialQuery);
  const [listId, setListId] = useState("all");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const rowsRef = useRef<HTMLDivElement>(null);
  const searching = query.trim() !== "";

  const lists = useMemo(
    () => pickerLists(projects, favourites, activity, groups),
    [projects, favourites, activity, groups],
  );
  const matches = useMemo(
    () => (searching ? searchProjects(projects, groupNames, query) : [...projects]),
    [searching, projects, groupNames, query],
  );
  const list = lists.find((l) => l.id === listId) ?? lists[0];
  const rows = useMemo(() => {
    const inList = matches.filter((p) => list.keys.has(p.key));
    return searching ? inList : sortByActivity(inList, activity);
  }, [matches, list, searching, activity]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  // The highlight starts on the chosen project when it is in view, so Enter
  // keeps it. It moves back to the top only when the search or the list
  // changes, not when session activity reorders the rows.
  const [startedOn, setStartedOn] = useState<string | null>(null);
  const viewKey = `${listId}\u0000${query}`;
  if (startedOn !== viewKey) {
    setStartedOn(viewKey);
    setActive(Math.max(0, rows.findIndex((p) => p.key === chosen)));
  }

  useEffect(() => {
    const row = rowsRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    row?.scrollIntoView?.({ block: "nearest" });
  }, [active]);

  const choose = (key: string) => {
    onChoose(key);
    onClose();
  };

  const onInputKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    switch (e.key) {
      case "Escape":
        e.preventDefault();
        e.stopPropagation();
        onClose();
        return;
      case "ArrowDown":
        e.preventDefault();
        setActive((i) => Math.min(i + 1, rows.length - 1));
        return;
      case "ArrowUp":
        e.preventDefault();
        setActive((i) => Math.max(i - 1, 0));
        return;
      case "Enter": {
        e.preventDefault();
        const row = rows[active];
        if (row) choose(row.key);
        return;
      }
    }
  };

  const heading = searching
    ? `${rows.length} ${rows.length === 1 ? "project matches" : "projects match"} “${query.trim()}”${list.kind === "all" ? "" : ` in ${list.label}`}`
    : `${list.label} · ${rows.length} ${rows.length === 1 ? "project" : "projects"}`;
  const showGroups = searching || list.kind === "all" || list.kind === "favourites" || list.kind === "open";

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center pt-[8vh]"
      style={{ background: "rgba(0,0,0,0.6)" }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="project-picker-title"
        className="flex flex-col bg-bg-base border border-border-strong rounded-lg shadow-xl w-[min(860px,92vw)] h-[min(580px,82vh)] overflow-hidden text-left font-normal tracking-normal leading-normal"
      >
        <div className="flex items-center gap-3 px-4 py-3 border-b border-border-strong/40">
          <h2 id="project-picker-title" className="shrink-0 text-[14px] font-semibold text-text-base">
            {uiText("Choose a project")}
          </h2>
          <div className="relative flex-1">
            <Search size={13} className="absolute left-2 top-1/2 -translate-y-1/2 text-text-muted" aria-hidden="true" />
            <input
              ref={inputRef}
              type="text"
              aria-label={uiText("Search projects")}
              aria-controls="project-picker-rows"
              aria-activedescendant={rows[active] ? `project-picker-row-${active}` : undefined}
              value={query}
              onChange={(e) => {
                if (!searching && e.target.value.trim() !== "") setListId("all");
                setQuery(e.target.value);
              }}
              onKeyDown={onInputKeyDown}
              placeholder={uiText("Search by name, folder or group")}
              className="w-full pl-7 pr-2 py-1.5 text-[12px] bg-bg-input border border-border-strong/40 rounded-md text-text-base focus:outline-none focus:border-brand/60"
            />
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={uiText("Close")}
            className="text-text-muted hover:text-text-base cursor-pointer"
          >
            <X size={16} />
          </button>
        </div>

        <div className="flex flex-1 min-h-0">
          <nav aria-label={uiText("Project lists")} className="w-52 shrink-0 overflow-y-auto border-r border-border-strong/40 bg-bg-sidebar p-1.5 custom-scrollbar">
            {lists.map((l, i) => {
              const count = searching ? matches.filter((p) => l.keys.has(p.key)).length : l.keys.size;
              const firstGroup = (l.kind === "group" || l.kind === "other") && i > 0 && lists[i - 1].kind !== "group";
              return (
                <div key={l.id}>
                  {firstGroup && (
                    <div className="px-2.5 pt-3 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted/70">
                      {uiText("Groups")}
                    </div>
                  )}
                  <button
                    type="button"
                    aria-current={l.id === list.id ? "true" : undefined}
                    onClick={() => {
                      setListId(l.id);
                      inputRef.current?.focus();
                    }}
                    className={`flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-[12px] cursor-pointer ${
                      l.id === list.id
                        ? "bg-surface-hover text-text-base"
                        : "text-text-muted hover:bg-surface-hover hover:text-text-base"
                    } ${searching && count === 0 ? "opacity-45" : ""}`}
                  >
                    <span className="flex min-w-0 items-center gap-1.5">
                      {l.kind === "favourites" && <Star size={11} className="shrink-0 text-warning fill-current" aria-hidden="true" />}
                      <span className="truncate">{l.label}</span>
                    </span>
                    <span className="shrink-0 text-[11px] text-text-muted/70">{count}</span>
                  </button>
                </div>
              );
            })}
          </nav>

          <div className="flex min-w-0 flex-1 flex-col">
            <div className="flex items-center justify-between px-4 py-2 border-b border-border-strong/40 text-[11px] text-text-muted">
              <span aria-live="polite">{heading}</span>
              <span>{searching ? uiText("Best match first") : uiText("Recent activity first")}</span>
            </div>
            <div
              ref={rowsRef}
              id="project-picker-rows"
              role="listbox"
              aria-label={uiText("Projects")}
              className="flex-1 overflow-y-auto py-1 custom-scrollbar"
            >
              {rows.length === 0 && (
                <p className="px-4 py-3 text-[12px] text-text-muted">
                  {searching
                    ? uiText("No projects match.")
                    : list.kind === "favourites"
                      ? uiText("No favourites yet. Click a star to add one.")
                      : uiText("No projects here.")}
                </p>
              )}
              {rows.map((project, i) => (
                <PickerRow
                  key={project.key}
                  index={i}
                  project={project}
                  starred={favourites.includes(project.key)}
                  chosen={project.key === chosen}
                  active={i === active}
                  activity={activityFor(activity, project.key)}
                  groups={showGroups ? (groupNames.get(project.key) ?? []) : []}
                  query={query}
                  onHover={() => setActive(i)}
                  onChoose={() => choose(project.key)}
                  onFavourite={(on) => onFavourite(project.key, on)}
                />
              ))}
            </div>
            <div className="flex items-center justify-between px-4 py-2 border-t border-border-strong/40 text-[11px] text-text-muted/80">
              <span>{uiText("↑↓ move · ↵ choose · esc close")}</span>
              <button
                type="button"
                onClick={onClose}
                className="rounded-md border border-border-strong/40 px-3 py-1 text-[12px] text-text-muted hover:text-text-base cursor-pointer"
              >
                {uiText("Cancel")}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

/** One project in the full picker. */
function PickerRow({
  index,
  project,
  starred,
  chosen,
  active,
  activity,
  groups,
  query,
  onHover,
  onChoose,
  onFavourite,
}: {
  index: number;
  project: PickerProject;
  starred: boolean;
  chosen: boolean;
  active: boolean;
  activity: ProjectActivity;
  groups: readonly string[];
  query: string;
  onHover: () => void;
  onChoose: () => void;
  onFavourite: (on: boolean) => void;
}) {
  const when = activity.running ? "running" : activity.lastActive ? whenLabel(activity.lastActive) : "";
  return (
    <div
      id={`project-picker-row-${index}`}
      data-index={index}
      role="option"
      aria-selected={chosen}
      onMouseEnter={onHover}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onChoose}
      className={`grid grid-cols-[20px_minmax(0,1fr)_auto_auto_64px] items-center gap-2.5 px-4 py-2 cursor-pointer ${
        active ? "bg-surface-hover" : ""
      } ${chosen ? "shadow-[inset_2px_0_0_var(--color-brand)]" : ""}`}
    >
      <button
        type="button"
        aria-label={starred ? uiText("Remove {0} from favourites", project.name) : uiText("Add {0} to favourites", project.name)}
        aria-pressed={starred}
        onClick={(e) => {
          e.stopPropagation();
          onFavourite(!starred);
        }}
        className={`flex items-center justify-center cursor-pointer ${starred ? "text-warning" : "text-text-muted/50 hover:text-text-muted"}`}
      >
        <Star size={13} className={starred ? "fill-current" : ""} aria-hidden="true" />
      </button>
      <div className="min-w-0">
        <div className="truncate text-[13px] font-medium text-text-base">
          <Highlighted text={project.name} query={query} />
        </div>
        {/* rtl cuts the start of a long path, so the folder name stays visible. */}
        <div className="truncate text-left font-mono text-[11px] text-text-muted/80 [direction:rtl]" title={project.directory}>
          <bdi>
            <Highlighted text={project.directory} query={query} />
          </bdi>
        </div>
      </div>
      <div className="flex gap-1">
        {groups.map((g) => (
          <span key={g} className="rounded border border-border-strong/40 px-1.5 text-[10px] text-text-muted">
            {g}
          </span>
        ))}
      </div>
      <OpenSessionsBadge activity={activity} />
      <span className="text-right text-[11px] text-text-muted/80">{when}</span>
    </div>
  );
}
