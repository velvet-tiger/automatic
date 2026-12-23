// The History tab's branch panel. Branches that share a prefix sit in folders
// that open and close, as in the Branches list.

import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ChevronRight } from "lucide-react";
import { nextOptionIndex } from "../../../../components/FooterSelect";
import type { Branches } from "./gitTypes";
import { filterSections, folderOf, type FilterChoice, type FilterEntry, type HistoryFilter } from "./logic";
import { Box, ErrorLine, LoadingLine, Pill } from "./parts";
import { SwitchQuestion } from "./RefTabs";
import { readValue, type GitRead } from "./useGitRead";
import { useGitWrite } from "./useGitWrite";
import { useOpenGroups } from "./useOpenGroups";
import { switchBlock, switchTargetName, useSwitchBranch, type SwitchChoice, type SwitchTarget } from "./useSwitchBranch";
import { ActionButton } from "./writeParts";

/** localStorage key prefix for the folders open in the panel. Kept apart from the Branches list's. */
const OPEN_FOLDERS_STORAGE_KEY = "automatic.git.openFilterGroups";

const ROW =
  "flex min-w-0 flex-1 items-center gap-1.5 py-1.5 pr-2 text-left text-[12px] focus:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-brand/50";

/** The branches that a row can switch to, by full ref. The current branch and a remote's HEAD are not among them. */
function switchTargets(branches: Branches | null): Map<string, SwitchTarget> {
  const targets = new Map<string, SwitchTarget>();
  for (const branch of branches?.local ?? []) if (!branch.current) targets.set(branch.fullRef, { kind: "local", branch });
  for (const branch of branches?.remote ?? []) if (!branch.name.endsWith("/HEAD")) targets.set(branch.fullRef, { kind: "remote", branch });
  return targets;
}

/** The key of a folder's row. A branch row's key is its filter value. */
function folderKey(id: string): string {
  return `folder:${id}`;
}

/**
 * The branches beside the history. Choosing one shows its commits; the
 * Switch or Check out button on its row, shown on hover and focus, puts it
 * in the working tree. With uncommitted changes it asks first what happens
 * to them, and focus goes to the question and back to the row.
 *
 * The list is a tree with one Tab stop. Arrow Up and Down, Home and End move
 * between rows. Arrow Right opens a folder, and Arrow Left closes it or moves
 * to its folder. Tab moves from a row to its button.
 */
export function BranchPanel({
  projectKey,
  read,
  value,
  onChange,
  onNewBranch,
}: {
  projectKey: string;
  read: GitRead<Branches | null>;
  /** The branches the history shows. */
  value: HistoryFilter;
  onChange: (value: HistoryFilter) => void;
  onNewBranch: () => void;
}) {
  const write = useGitWrite();
  const switchBranch = useSwitchBranch();
  const folders = useOpenGroups(OPEN_FOLDERS_STORAGE_KEY, projectKey);
  const [asking, setAsking] = useState<SwitchTarget | null>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const treeRef = useRef<HTMLDivElement>(null);
  const questionRef = useRef<HTMLDivElement>(null);

  // The question opens away from the row that asked it, so focus goes to it.
  useEffect(() => {
    if (asking !== null) questionRef.current?.focus();
  }, [asking]);

  const branches = readValue(read);
  const sections = useMemo(() => filterSections(branches), [branches]);
  const targets = useMemo(() => switchTargets(branches), [branches]);
  const localNames = useMemo(() => new Set((branches?.local ?? []).map((b) => b.name)), [branches]);
  const currentRef = branches?.local.find((b) => b.current)?.fullRef ?? null;
  const shownFolder = folderOf(sections, value);
  const currentFolder = currentRef === null ? null : folderOf(sections, currentRef);

  const rowKeys = sections.flatMap((s) => s.entries).flatMap((entry) => {
    if (entry.kind === "choice") return [entry.choice.value];
    return [folderKey(entry.id), ...(folders.isOpen(entry.id) ? entry.choices.map((c) => c.value) : [])];
  });
  // The row Tab reaches: the last one focused, else the one shown or its closed folder, else the first.
  const tabStop = [focused, value, shownFolder === null ? null : folderKey(shownFolder)].find((key) => key !== null && rowKeys.includes(key)) ?? rowKeys[0];

  const focusRow = (key: string) => {
    const row = (k: string) => treeRef.current?.querySelector<HTMLElement>(`[data-row="${CSS.escape(k)}"]`);
    const folder = folderOf(sections, key);
    (row(key) ?? (folder === null ? null : row(folderKey(folder))))?.focus();
  };
  const closeQuestion = (target: SwitchTarget) => {
    setAsking(null);
    focusRow(target.branch.fullRef);
  };
  const answer = async (target: SwitchTarget, changes: SwitchChoice) => {
    const switched = await switchBranch(target, changes);
    // A switch can be slow. Leave focus alone if the user has moved it elsewhere since.
    const active = document.activeElement;
    const focusHere = active === null || active === document.body || questionRef.current?.contains(active) === true;
    if (switched) setAsking(null);
    if (!focusHere) return;
    if (switched) focusRow(target.branch.fullRef);
    else questionRef.current?.focus();
  };
  const askSwitch = (target: SwitchTarget) => {
    if (write.dirty) {
      setAsking(target);
      return;
    }
    // The row's button goes away once its branch is current, so its row takes focus first.
    closeQuestion(target);
    void switchBranch(target, "bring");
  };

  const onTreeKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement;
    // Keys pressed on a row's button are the button's own.
    if (target.getAttribute("role") !== "treeitem") return;
    const { folder, parent } = target.dataset;
    if (e.key === "ArrowRight") {
      e.preventDefault();
      if (folder !== undefined && !folders.isOpen(folder)) folders.toggle(folder);
      return;
    }
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (folder !== undefined && folders.isOpen(folder)) folders.toggle(folder);
      if (parent !== undefined) treeRef.current?.querySelector<HTMLElement>(`[data-folder="${CSS.escape(parent)}"]`)?.focus();
      return;
    }
    const items = Array.from(treeRef.current?.querySelectorAll<HTMLElement>('[role="treeitem"]') ?? []);
    const next = nextOptionIndex(e.key, items.indexOf(target), items.length);
    if (next === null) return;
    e.preventDefault();
    items[next]?.focus();
  };

  const choiceRow = (choice: FilterChoice, parent: string | null) => {
    const selected = choice.value === value;
    const target = targets.get(choice.value);
    const block = target === undefined ? null : switchBlock(target, localNames);
    return (
      <div key={choice.value} role="presentation" className={`group flex items-center ${selected ? "bg-brand/15" : "hover:bg-surface-hover"}`}>
        <button
          type="button"
          role="treeitem"
          aria-selected={selected}
          data-row={choice.value}
          data-parent={parent ?? undefined}
          tabIndex={tabStop === choice.value ? 0 : -1}
          title={choice.name}
          onFocus={() => setFocused(choice.value)}
          onClick={() => onChange(choice.value)}
          className={`${ROW} ${parent !== null ? "pl-8" : "pl-3"} ${selected ? "text-text-base" : "text-text-muted group-hover:text-text-base"}`}
        >
          <span className="truncate">{choice.label}</span>
          {choice.value === currentRef && <Pill tone="info">current</Pill>}
        </button>
        {target !== undefined && (
          <span className="hidden shrink-0 pr-1.5 group-hover:flex group-focus-within:flex">
            <ActionButton
              onClick={() => askSwitch(target)}
              disabled={block !== null}
              title={block ?? (target.kind === "remote" ? `Makes a local branch ${switchTargetName(target)} that tracks it` : undefined)}
              label={`${target.kind === "local" ? "Switch to" : "Check out"} ${choice.name}`}
            >
              {target.kind === "local" ? "Switch" : "Check out"}
            </ActionButton>
          </span>
        )}
      </div>
    );
  };

  const folderRows = (entry: Extract<FilterEntry, { kind: "folder" }>) => {
    const isOpen = folders.isOpen(entry.id);
    const key = folderKey(entry.id);
    // A closed folder stands in for the shown branch inside it.
    const holdsShown = !isOpen && shownFolder === entry.id;
    const holdsCurrent = !isOpen && currentFolder === entry.id;
    return (
      <div key={entry.id} role="presentation">
        <div role="presentation" className={`group flex ${holdsShown ? "bg-brand/15" : "hover:bg-surface-hover"}`}>
          <button
            type="button"
            role="treeitem"
            aria-expanded={isOpen}
            aria-selected={false}
            data-row={key}
            data-folder={entry.id}
            aria-label={`${entry.prefix}/, ${entry.choices.length} branches${holdsCurrent ? ", holds the current branch" : ""}`}
            tabIndex={tabStop === key ? 0 : -1}
            title={`${entry.prefix}/`}
            onFocus={() => setFocused(key)}
            onClick={() => folders.toggle(entry.id)}
            className={`${ROW} pl-3 ${holdsShown ? "text-text-base" : "text-text-muted group-hover:text-text-base"}`}
          >
            <ChevronRight size={11} aria-hidden="true" className={`shrink-0 transition-transform ${isOpen ? "rotate-90" : ""}`} />
            <span className="min-w-0 flex-1 truncate">{entry.prefix}/</span>
            {holdsCurrent && <Pill tone="info">current</Pill>}
            <span className="shrink-0 text-[11px] text-text-muted">{entry.choices.length}</span>
          </button>
        </div>
        {isOpen && (
          <div role="group" aria-label={`${entry.prefix}/ branches`}>
            {entry.choices.map((choice) => choiceRow(choice, entry.id))}
          </div>
        )}
      </div>
    );
  };

  return (
    <Box className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-border-strong/40 py-1.5 pl-3 pr-1.5">
        <span className="min-w-0 flex-1 truncate text-[10.5px] font-semibold uppercase tracking-wider text-text-muted">Branches</span>
        <ActionButton onClick={onNewBranch}>New branch</ActionButton>
      </div>
      {asking !== null && (
        <div
          ref={questionRef}
          tabIndex={-1}
          onKeyDown={(e) => e.key === "Escape" && closeQuestion(asking)}
          className="shrink-0 focus:outline-none"
        >
          <SwitchQuestion target={switchTargetName(asking)} onChoose={(changes) => void answer(asking, changes)} onCancel={() => closeQuestion(asking)} />
        </div>
      )}
      {branches !== null && branches.worktreesUnavailable !== null && (
        <p role="note" className="shrink-0 px-3 pt-2 text-[11px] text-text-muted">
          {branches.worktreesUnavailable}
        </p>
      )}
      {read.status === "failed" && <ErrorLine>Could not read the branches: {read.error}</ErrorLine>}
      {read.status === "loading" ? (
        <LoadingLine>Reading the branches</LoadingLine>
      ) : (
        <div ref={treeRef} role="tree" aria-label="Branches shown" onKeyDown={onTreeKeyDown} className="min-h-0 flex-1 overflow-y-auto py-1 custom-scrollbar">
          {sections.map((section) => (
            <div key={section.title ?? ""} role={section.title === null ? "presentation" : "group"} aria-label={section.title ?? undefined}>
              {section.title !== null && (
                <div aria-hidden="true" className="truncate px-3 pb-1 pt-2.5 text-[10px] font-semibold uppercase tracking-wider text-text-muted">
                  {section.title}
                </div>
              )}
              {section.entries.map((entry) => (entry.kind === "choice" ? choiceRow(entry.choice, null) : folderRows(entry)))}
            </div>
          ))}
        </div>
      )}
    </Box>
  );
}
