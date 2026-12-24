import { uiText } from "../../../lib/i18n";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { FolderOpen, Plus, Users, X } from "lucide-react";
import { DropdownMenu } from "../../../components/DropdownMenu";
import { nextOptionIndex } from "../../../components/FooterSelect";

/** A project the picker can offer. The value is its key, the label its name. */
export interface ScopeProjectOption {
  value: string;
  label: string;
}

/**
 * The projects and groups an orchestrator works in: each chosen one with a
 * button that removes it, and an Add button that opens Automatic's list of
 * the rest. The list shows groups first, then projects, and a section with
 * nothing left is hidden. `projects` are the projects the user may pick.
 * `groups` are group names. `selectedProjects` holds project keys and
 * `selectedGroups` holds group names. A chosen project with no option, such
 * as one that became read-only, still shows, by its key, so the user can
 * remove it.
 *
 * Opening the list focuses its first choice. Arrow keys, Home and End move
 * between choices, and Escape closes the list and returns focus to Add.
 */
export default function ScopePicker({
  projects,
  groups,
  selectedProjects,
  selectedGroups,
  onChange,
}: {
  projects: ScopeProjectOption[];
  groups: string[];
  selectedProjects: string[];
  selectedGroups: string[];
  onChange: (projects: string[], groups: string[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const chosenProjects = selectedProjects.map((value) => ({
    value,
    label: projects.find((p) => p.value === value)?.label ?? value,
  }));
  const restProjects = projects.filter((p) => !selectedProjects.includes(p.value));
  const restGroups = groups.filter((g) => !selectedGroups.includes(g));
  const nothingChosen = selectedProjects.length === 0 && selectedGroups.length === 0;

  // A press outside closes the list.
  useEffect(() => {
    if (!open) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [open]);

  // Focus the first choice when the list opens, so the keyboard works at once.
  useEffect(() => {
    if (open) listRef.current?.querySelector<HTMLElement>('[role="option"]')?.focus();
  }, [open]);

  const onTriggerKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      setOpen(true);
    }
  };

  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      // Stop here, so an enclosing dialog does not also close.
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
      triggerRef.current?.focus();
      return;
    }
    if (e.key === "Tab") {
      setOpen(false);
      return;
    }
    const items = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[role="option"]') ?? []);
    const next = nextOptionIndex(e.key, items.findIndex((item) => item === e.target), items.length);
    if (next === null) return;
    e.preventDefault();
    items[next]?.focus();
  };

  const chipClass =
    "flex items-center gap-1 pl-2 pr-1 py-0.5 rounded-full bg-bg-input border border-border-strong/40 text-[12px] text-text-base";
  const removeClass = "p-0.5 rounded-full text-text-muted hover:text-text-base hover:bg-bg-sidebar";
  const optionClass =
    "w-full flex items-center gap-2 px-3 py-1.5 text-left text-[12px] text-text-base hover:bg-bg-input focus:bg-bg-input focus:outline-none";
  const headingClass = "px-3 pt-1.5 pb-0.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted";

  return (
    <div className="space-y-1.5">
      {nothingChosen ? (
        <p className="text-[12px] text-text-muted">{uiText("Choose projects or groups")}</p>
      ) : (
        <ul aria-label={uiText("Projects and groups it works in")} className="flex flex-wrap gap-1.5">
          {chosenProjects.map((p) => (
            <li key={`project:${p.value}`} className={chipClass}>
              <FolderOpen size={11} className="shrink-0 text-text-muted" aria-hidden="true" />
              <span className="truncate">{p.label}</span>
              <button
                type="button"
                aria-label={uiText("Remove {0}", p.label)}
                title={uiText("Remove")}
                onClick={() => onChange(selectedProjects.filter((v) => v !== p.value), selectedGroups)}
                className={removeClass}
              >
                <X size={11} />
              </button>
            </li>
          ))}
          {selectedGroups.map((g) => (
            <li key={`group:${g}`} className={chipClass}>
              <Users size={11} className="shrink-0 text-text-muted" aria-hidden="true" />
              <span className="truncate">{g}</span>
              <button
                type="button"
                aria-label={uiText("Remove {0}", g)}
                title={uiText("Remove")}
                onClick={() => onChange(selectedProjects, selectedGroups.filter((v) => v !== g))}
                className={removeClass}
              >
                <X size={11} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div ref={rootRef} className="relative inline-block">
        {/* type="button": this control sits inside a <form>, where an untyped button would submit it. */}
        <button
          ref={triggerRef}
          type="button"
          aria-haspopup="listbox"
          aria-expanded={open}
          disabled={restProjects.length + restGroups.length === 0}
          onClick={() => setOpen((v) => !v)}
          onKeyDown={onTriggerKeyDown}
          className="flex items-center gap-1 text-[12px] font-medium text-brand hover:text-brand-hover disabled:text-text-muted disabled:cursor-default"
        >
          <Plus size={12} aria-hidden="true" /> {uiText("Add a project or group")}
        </button>
        {open && (
          <DropdownMenu className="absolute left-0 w-64 bg-bg-sidebar border border-border-strong rounded-lg shadow-xl z-50 max-h-60 overflow-y-auto">
            <div ref={listRef} role="listbox" aria-label={uiText("Projects and groups")} onKeyDown={onListKeyDown} className="py-1">
              {restGroups.length > 0 && (
                <div role="group" aria-label={uiText("Groups")}>
                  <p className={headingClass}>{uiText("Groups")}</p>
                  {restGroups.map((g) => (
                    <button
                      key={`group:${g}`}
                      type="button"
                      role="option"
                      aria-selected={false}
                      onClick={() => {
                        onChange(selectedProjects, [...selectedGroups, g]);
                        setOpen(false);
                        triggerRef.current?.focus();
                      }}
                      className={optionClass}
                    >
                      <Users size={12} className="shrink-0 text-text-muted" aria-hidden="true" />
                      <span className="truncate">{g}</span>
                    </button>
                  ))}
                </div>
              )}
              {restProjects.length > 0 && (
                <div role="group" aria-label={uiText("Projects")}>
                  <p className={headingClass}>{uiText("Projects")}</p>
                  {restProjects.map((p) => (
                    <button
                      key={`project:${p.value}`}
                      type="button"
                      role="option"
                      aria-selected={false}
                      onClick={() => {
                        onChange([...selectedProjects, p.value], selectedGroups);
                        setOpen(false);
                        triggerRef.current?.focus();
                      }}
                      className={optionClass}
                    >
                      <FolderOpen size={12} className="shrink-0 text-text-muted" aria-hidden="true" />
                      <span className="truncate">{p.label}</span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </DropdownMenu>
        )}
      </div>
    </div>
  );
}
