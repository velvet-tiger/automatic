import { uiText } from "../../../lib/i18n";
// The project picker in the New session heading: a short list with search,
// and a button that opens the full picker.

import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Check, ChevronDown, Search, Star } from "lucide-react";
import { DropdownMenu } from "../../../components/DropdownMenu";
import { Highlighted, OpenSessionsBadge } from "./ProjectPickerParts";
import {
  activityFor,
  searchProjects,
  shortList,
  type PickerProject,
  type ProjectActivity,
  type ShortListSection,
} from "./projectPickerOptions";

/** A row the dropdown shows. `section` starts a new titled run when it changes. */
interface Row {
  project: PickerProject;
  section: ShortListSection | undefined;
}

export interface ProjectSelectProps {
  /** The chosen project's key. */
  value: string;
  projects: readonly PickerProject[];
  favourites: readonly string[];
  activity: ReadonlyMap<string, ProjectActivity>;
  /** Each project's group names, by project key. */
  groupNames: ReadonlyMap<string, readonly string[]>;
  onChange: (key: string) => void;
  /** Open the full picker, with the search text typed so far. */
  onOpenPicker: (query: string) => void;
  /** The full picker is open. Focus returns to the heading when it closes. */
  pickerOpen: boolean;
  disabled?: boolean;
}

/**
 * The project name in the New session heading, drawn as part of the heading
 * with a dotted underline. Choosing it opens a list with a search box.
 * Without a search, the list is the short list (see `shortList`). Typing
 * searches every project by name, folder and group. A button at the foot
 * opens the full picker, and so does Cmd/Ctrl+O while the picker is enabled.
 *
 * The search box keeps focus. Arrow keys move the highlighted row, Enter
 * picks it, and Escape closes the list and returns focus to the heading.
 */
export function ProjectSelect({
  value,
  projects,
  favourites,
  activity,
  groupNames,
  onChange,
  onOpenPicker,
  pickerOpen,
  disabled = false,
}: ProjectSelectProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const isOpen = open && !disabled;
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const listId = useId();
  const valueId = useId();

  const short = useMemo(() => shortList(projects, favourites, activity, value), [projects, favourites, activity, value]);
  const searching = query.trim() !== "";
  const rows: Row[] = useMemo(
    () =>
      searching
        ? searchProjects(projects, groupNames, query).map((project) => ({ project, section: undefined }))
        : short.rows,
    [searching, projects, groupNames, query, short.rows],
  );
  const current = projects.find((p) => p.key === value)?.name ?? value;

  const close = (returnFocus: boolean) => {
    setOpen(false);
    setQuery("");
    if (returnFocus) triggerRef.current?.focus();
  };

  const openList = () => {
    setQuery("");
    setActive(Math.max(0, short.rows.findIndex((r) => r.project.key === value)));
    setOpen(true);
  };

  const pick = (key: string) => {
    close(true);
    if (key !== value) onChange(key);
  };

  const openPicker = () => {
    const typed = query;
    close(false);
    onOpenPicker(typed);
  };

  // A press outside closes the list. Safari does not focus a button on
  // click, so a focus check would miss the press.
  useEffect(() => {
    if (!isOpen) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) close(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [isOpen]);

  useEffect(() => {
    if (isOpen) inputRef.current?.focus();
  }, [isOpen]);

  // Focus returns to the heading when the full picker closes, so the
  // keyboard user is where they started.
  const wasPickerOpen = useRef(pickerOpen);
  useEffect(() => {
    if (wasPickerOpen.current && !pickerOpen) triggerRef.current?.focus();
    wasPickerOpen.current = pickerOpen;
  }, [pickerOpen]);

  // Cmd/Ctrl+O opens the full picker from anywhere on the New session
  // screen, unless a dialog, such as the picker itself, is already open.
  useEffect(() => {
    if (disabled) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (document.querySelector('[aria-modal="true"]')) return;
      if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "o") {
        e.preventDefault();
        setOpen(false);
        setQuery("");
        onOpenPicker("");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [disabled, onOpenPicker]);

  // Keep the highlighted row in view as the arrow keys move it.
  useEffect(() => {
    if (!isOpen) return;
    const row = listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`);
    row?.scrollIntoView?.({ block: "nearest" });
  }, [isOpen, active]);

  const onInputKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    switch (e.key) {
      case "Escape":
        // Stop here, so an enclosing dialog does not also close.
        e.preventDefault();
        e.stopPropagation();
        close(true);
        return;
      case "Tab":
        close(false);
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
        if (row) pick(row.project.key);
        return;
      }
    }
  };

  const onTriggerKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (!isOpen && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      openList();
    }
  };

  return (
    <div ref={rootRef} className="relative min-w-0">
      <button
        ref={triggerRef}
        type="button"
        aria-label={uiText("Project")}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-describedby={valueId}
        disabled={disabled}
        onClick={() => (isOpen ? close(false) : openList())}
        onKeyDown={onTriggerKeyDown}
        className={`flex max-w-full min-w-0 items-center gap-1 px-1 rounded-lg cursor-pointer transition-colors hover:bg-surface-hover hover:text-text-base focus-visible:bg-surface-hover focus-visible:text-text-base disabled:cursor-default ${
          isOpen ? "bg-surface-hover text-text-base" : ""
        }`}
      >
        <span
          id={valueId}
          className="truncate underline decoration-dotted decoration-2 decoration-text-muted/50 underline-offset-[6px]"
        >
          {current}
        </span>
        <ChevronDown
          size={18}
          className={`shrink-0 transition-transform text-text-muted ${isOpen ? "rotate-180" : ""}`}
          aria-hidden="true"
        />
      </button>
      {isOpen && (
        <DropdownMenu className="absolute left-0 z-50 w-80 flex flex-col rounded-md font-normal tracking-normal leading-normal text-left bg-bg-input border border-border-strong/40 shadow-lg overflow-hidden">
          <div className="flex items-center gap-2 px-3 py-2 border-b border-border-strong/40">
            <Search size={13} className="shrink-0 text-text-muted" aria-hidden="true" />
            <input
              ref={inputRef}
              type="text"
              role="combobox"
              aria-label={uiText("Search projects")}
              aria-controls={listId}
              aria-expanded="true"
              aria-autocomplete="list"
              aria-activedescendant={rows[active] ? `${listId}-${active}` : undefined}
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setActive(0);
              }}
              onKeyDown={onInputKeyDown}
              placeholder={uiText("Search projects")}
              className="min-w-0 flex-1 bg-transparent text-[12px] text-text-base placeholder:text-text-muted/70 focus:outline-none"
            />
          </div>
          <div
            ref={listRef}
            id={listId}
            role="listbox"
            aria-label={uiText("Project")}
            className="max-h-72 overflow-y-auto py-1 custom-scrollbar"
          >
            {rows.length === 0 && (
              <p className="px-3 py-2 text-[12px] text-text-muted">{uiText("No projects match “")}{query.trim()}”.</p>
            )}
            {rows.map((row, i) => (
              <ProjectRow
                key={`${row.section ?? ""}:${row.project.key}`}
                id={`${listId}-${i}`}
                index={i}
                row={row}
                sectionStarts={row.section !== undefined && row.section !== rows[i - 1]?.section}
                first={i === 0}
                selected={row.project.key === value}
                active={i === active}
                activity={activityFor(activity, row.project.key)}
                groups={searching ? (groupNames.get(row.project.key) ?? []) : []}
                query={query}
                onHover={() => setActive(i)}
                onPick={() => pick(row.project.key)}
              />
            ))}
            {!searching && !short.complete && favourites.length === 0 && (
              <p className="px-3 py-2 text-[11px] text-text-muted/80">{uiText("Star projects in the full list to keep them here.")}</p>
            )}
          </div>
          {!short.complete && (
            <button
              type="button"
              onClick={openPicker}
              className="flex items-center justify-between gap-2 px-3 py-2 border-t border-border-strong/40 text-[12px] text-text-muted hover:bg-bg-sidebar hover:text-text-base cursor-pointer"
            >
              <span>{searching ? uiText("Search in the full list…") : uiText("All projects ({0})…", projects.length)}</span>
              <kbd className="font-mono text-[10px] text-text-muted/70 border border-border-strong/40 rounded px-1">⌘O</kbd>
            </button>
          )}
        </DropdownMenu>
      )}
    </div>
  );
}

const SECTION_ICON: Partial<Record<ShortListSection, boolean>> = { Favourites: true };

/** One project in the dropdown, with its section title when a section starts there. */
function ProjectRow({
  id,
  index,
  row,
  sectionStarts,
  first,
  selected,
  active,
  activity,
  groups,
  query,
  onHover,
  onPick,
}: {
  id: string;
  index: number;
  row: Row;
  sectionStarts: boolean;
  first: boolean;
  selected: boolean;
  active: boolean;
  activity: ProjectActivity;
  groups: readonly string[];
  query: string;
  onHover: () => void;
  onPick: () => void;
}) {
  return (
    <>
      {sectionStarts && row.section !== undefined && (
        <div
          aria-hidden="true"
          className={`flex items-center gap-1 px-3 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted/70 ${first ? "pt-1" : "pt-2.5"}`}
        >
          {SECTION_ICON[row.section] && <Star size={9} className="fill-current" />}
          {row.section}
        </div>
      )}
      <div
        id={id}
        data-index={index}
        role="option"
        aria-selected={selected}
        data-section={row.section}
        title={row.project.directory}
        onMouseEnter={onHover}
        // Keep focus in the search box.
        onMouseDown={(e) => e.preventDefault()}
        onClick={onPick}
        className={`flex w-full items-center gap-2 px-3 py-1.5 text-[12px] cursor-pointer ${
          active ? "bg-bg-sidebar text-text-base" : selected ? "text-text-base" : "text-text-muted"
        }`}
      >
        <Check
          size={11}
          className={`shrink-0 ${selected ? "opacity-100 text-brand" : "opacity-0"}`}
          aria-hidden="true"
        />
        <span className="min-w-0 flex-1 truncate">
          <Highlighted text={row.project.name} query={query} />
        </span>
        {groups.length > 0 && (
          <span className="shrink-0 max-w-24 truncate text-[11px] text-text-muted/70">{groups.join(", ")}</span>
        )}
        <OpenSessionsBadge activity={activity} />
      </div>
    </>
  );
}
