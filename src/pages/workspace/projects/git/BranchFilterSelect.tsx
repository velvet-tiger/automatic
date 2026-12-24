import { uiText } from "../../../../lib/i18n";
// The History tab's branch filter. It looks like a FooterSelect, but branches
// that share a prefix sit in folders that open and close, as in the Branches
// list.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Check, ChevronDown, ChevronRight } from "lucide-react";
import { DropdownMenu } from "../../../../components/DropdownMenu";
import { nextOptionIndex } from "../../../../components/FooterSelect";
import { folderOf, type FilterChoice, type FilterSection, type HistoryFilter } from "./logic";
import { useOpenGroups } from "./useOpenGroups";

/** localStorage key prefix for the folders open in the filter. Kept apart from the Branches list's. */
const OPEN_FILTER_GROUPS_STORAGE_KEY = "automatic.git.openFilterGroups";

const ROW = "flex w-full items-center gap-2 py-1.5 pr-3 text-left text-[12px] transition-colors focus:outline-none";
const IDLE = "text-text-muted hover:bg-bg-sidebar hover:text-text-base focus:bg-bg-sidebar focus:text-text-base";

/**
 * A picker for the branches History shows. Opening it opens the folder that
 * holds the current choice, so its check mark is in view.
 *
 * The list is a tree. Arrow Up and Down, Home and End move between rows.
 * Arrow Right opens a folder, and Arrow Left closes it or moves to its
 * folder. Enter or Space picks a branch or opens and closes a folder. Escape
 * closes the list and returns focus to the picker.
 */
export function BranchFilterSelect({
  projectKey,
  value,
  sections,
  display,
  onChange,
}: {
  projectKey: string;
  value: HistoryFilter;
  sections: FilterSection[];
  /** The text the picker shows for `value`. */
  display: string;
  onChange: (value: HistoryFilter) => void;
}) {
  const label = "Branches shown";
  const folders = useOpenGroups(OPEN_FILTER_GROUPS_STORAGE_KEY, projectKey);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const treeRef = useRef<HTMLDivElement>(null);

  // A press outside must close the list even when nothing has focus. Safari
  // does not focus a button on click, so a focus check would miss the press.
  useEffect(() => {
    if (!open) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [open]);

  // Focus the current choice when the list opens, so arrow keys work at once.
  useEffect(() => {
    if (!open || !treeRef.current) return;
    const selected = treeRef.current.querySelector<HTMLElement>('[aria-selected="true"]');
    (selected ?? treeRef.current.querySelector<HTMLElement>('[role="treeitem"]'))?.focus();
  }, [open]);

  const show = () => {
    const holder = folderOf(sections, value);
    if (holder !== null && !folders.isOpen(holder)) folders.toggle(holder);
    setOpen(true);
  };

  const close = (returnFocus: boolean) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus();
  };

  const pick = (next: HistoryFilter) => {
    close(true);
    if (next !== value) onChange(next);
  };

  const onTriggerKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      show();
    }
  };

  const onTreeKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      // Stop here, so an enclosing dialog does not also close.
      e.preventDefault();
      e.stopPropagation();
      close(true);
      return;
    }
    if (e.key === "Tab") {
      close(false);
      return;
    }
    const target = e.target as HTMLElement;
    const folder = target.dataset.folder;
    if (e.key === "ArrowRight" && folder !== undefined) {
      e.preventDefault();
      if (!folders.isOpen(folder)) folders.toggle(folder);
      return;
    }
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (folder !== undefined) {
        if (folders.isOpen(folder)) folders.toggle(folder);
        return;
      }
      const parent = target.dataset.parent;
      if (parent !== undefined) treeRef.current?.querySelector<HTMLElement>(`[data-folder="${CSS.escape(parent)}"]`)?.focus();
      return;
    }
    const items = Array.from(treeRef.current?.querySelectorAll<HTMLElement>('[role="treeitem"]') ?? []);
    const next = nextOptionIndex(e.key, items.findIndex((item) => item === target), items.length);
    if (next === null) return;
    e.preventDefault();
    items[next]?.focus();
  };

  const choiceRow = (choice: FilterChoice, parent: string | null) => {
    const selected = choice.value === value;
    return (
      <button
        key={choice.value}
        type="button"
        role="treeitem"
        aria-selected={selected}
        data-parent={parent ?? undefined}
        tabIndex={-1}
        title={choice.name}
        onClick={() => pick(choice.value)}
        className={`${ROW} ${parent !== null ? "pl-9" : "pl-3"} ${selected ? "text-text-base bg-bg-sidebar" : IDLE}`}
      >
        <Check size={11} className={`shrink-0 ${selected ? "opacity-100 text-brand" : "opacity-0"}`} aria-hidden="true" />
        <span className="truncate">{choice.label}</span>
      </button>
    );
  };

  return (
    <div ref={rootRef} className="relative min-w-0 text-[12px] text-text-base border border-border-strong/50 rounded-md bg-bg-input">
      <button
        ref={triggerRef}
        type="button"
        aria-label={label}
        aria-haspopup="tree"
        aria-expanded={open}
        onClick={() => (open ? setOpen(false) : show())}
        onKeyDown={onTriggerKeyDown}
        className={`flex max-w-full min-w-0 items-center gap-1.5 px-1.5 py-1 rounded-md cursor-pointer transition-colors hover:bg-surface-hover hover:text-text-base focus-visible:bg-surface-hover ${
          open ? "bg-surface-hover" : ""
        }`}
      >
        <span className="truncate">{display}</span>
        <ChevronDown size={12} className={`shrink-0 transition-transform ${open ? "rotate-180" : ""}`} aria-hidden="true" />
      </button>
      {open && (
        <DropdownMenu className="absolute left-0 z-50 min-w-56 max-w-80 max-h-80 overflow-y-auto py-1 rounded-md bg-bg-input border border-border-strong/40 shadow-lg custom-scrollbar">
          <div ref={treeRef} role="tree" aria-label={label} onKeyDown={onTreeKeyDown} className="flex flex-col">
            {sections.map((section, sectionIndex) => (
              <div key={section.title ?? ""} role={section.title === null ? "presentation" : "group"} aria-label={section.title ?? undefined} className="flex flex-col">
                {section.title !== null && (
                  <div aria-hidden="true" className={`px-3 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted/70 ${sectionIndex === 0 ? "pt-1" : "pt-2.5"}`}>
                    {section.title}
                  </div>
                )}
                {section.entries.map((entry) => {
                  if (entry.kind === "choice") return choiceRow(entry.choice, null);
                  const isOpen = folders.isOpen(entry.id);
                  return (
                    <div key={entry.id} role="presentation" className="flex flex-col">
                      <button
                        type="button"
                        role="treeitem"
                        aria-expanded={isOpen}
                        aria-selected={false}
                        data-folder={entry.id}
                        aria-label={uiText("{0}/, {1} branches", entry.prefix, entry.choices.length)}
                        tabIndex={-1}
                        onClick={() => folders.toggle(entry.id)}
                        className={`${ROW} pl-3 ${IDLE}`}
                      >
                        <ChevronRight size={11} aria-hidden="true" className={`shrink-0 transition-transform ${isOpen ? "rotate-90" : ""}`} />
                        <span className="min-w-0 flex-1 truncate font-mono">{entry.prefix}/</span>
                        <span className="shrink-0 text-[11px] text-text-muted">{entry.choices.length}</span>
                      </button>
                      {isOpen && (
                        <div role="group" aria-label={uiText("{0}/ branches", entry.prefix)} className="flex flex-col">
                          {entry.choices.map((choice) => choiceRow(choice, entry.id))}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
        </DropdownMenu>
      )}
    </div>
  );
}
