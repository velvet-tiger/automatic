import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { Check, ChevronDown, Search } from "lucide-react";
import { AgentIcon } from "../../../components/AgentIcon";
import { DropdownMenu } from "../../../components/DropdownMenu";
import {
  effortLabel,
  effortsFor,
  fitChoice,
  listModels,
  modelShortLabel,
  type AgentChoice,
  type AgentId,
  type ModelChoice,
  type ModelOption,
} from "../../../lib/agentSessions";
import { nextOptionIndex } from "../../../components/FooterSelect";
import { IS_MAC } from "./useNewSessionShortcut";

/**
 * The models `agent` offers on `plan` (null: its Default plan). Empty until
 * the list arrives, and if it cannot be read: the picker then offers only
 * the default and the current value.
 */
export function useAgentModels(agent: AgentId, plan: string | null = null): ModelOption[] {
  const [models, setModels] = useState<{ agent: AgentId; plan: string | null; list: ModelOption[] } | null>(null);

  useEffect(() => {
    let current = true;
    listModels(agent, plan)
      .then((list) => {
        if (current) setModels({ agent, plan, list });
      })
      .catch((e: unknown) => {
        console.warn(`[agent-sessions] could not list the ${agent} models`, e);
      });
    return () => {
      current = false;
    };
  }, [agent, plan]);

  return models?.agent === agent && models.plan === plan ? models.list : [];
}

export type { AgentChoice };

/** The first letter of a plan label, to tell plans of one agent apart in the rail. */
function planInitial(label: string): string {
  const at = label.lastIndexOf(" · ");
  return at === -1 ? "" : label.slice(at + 3, at + 4).toUpperCase();
}

/** One row of the model list. `id` null is the CLI's default model. */
interface ModelRow {
  id: string | null;
  label: string;
  /** The 1-based number of its ⌘ shortcut, or null for none. */
  shortcut: number | null;
}

/** How many models get a ⌘1 to ⌘9 shortcut. */
const SHORTCUT_COUNT = 9;

/** The modifier shown before a shortcut number: ⌘ on macOS, Ctrl+ elsewhere. */
const SHORTCUT_PREFIX = IS_MAC ? "⌘" : "Ctrl+";

/**
 * The 0-based model index a key press picks: ⌘1 to ⌘9 on macOS, Ctrl+1 to
 * Ctrl+9 elsewhere, with no other modifier. Null for any other key.
 */
export function shortcutIndex(
  e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">,
  isMac: boolean = IS_MAC,
): number | null {
  const modifier = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  if (!modifier || e.altKey || e.shiftKey || !/^[1-9]$/.test(e.key)) return null;
  return Number(e.key) - 1;
}

/** The rows whose label or id holds `query`, ignoring case. All rows for a blank query. */
export function filterRows<T extends { id: string | null; label: string }>(rows: T[], query: string): T[] {
  const q = query.trim().toLowerCase();
  if (q === "") return rows;
  return rows.filter((r) => r.label.toLowerCase().includes(q) || (r.id ?? "").toLowerCase().includes(q));
}

/** True for a key that types a character, so focus can move to the search box. */
function typesCharacter(e: KeyboardEvent): boolean {
  return e.key.length === 1 && e.key !== " " && !e.metaKey && !e.ctrlKey && !e.altKey;
}

/**
 * The agent, model and effort picker for the message box footer. The
 * trigger shows the agent's icon, the model and the effort. It opens a
 * panel with three columns: the agents on the left, a searchable model
 * list in the middle, and the efforts the model accepts on the right.
 *
 * Picking an agent or a model keeps the panel open, so the effort can be
 * set next. Picking an effort closes it. ⌘1 to ⌘9 pick the listed models
 * while the panel is open. The effort column is hidden when the model
 * accepts no effort. A value the list does not hold, such as a saved model
 * the list has not loaded yet, still shows as itself.
 *
 * `compact` shows the model's short name on the trigger, for the footer of
 * a running session. With no model or effort chosen, the trigger shows the
 * one the CLI will use (`reportedModel`, `defaultEffort`) when known.
 */
export default function ModelPicker({
  agents,
  agent,
  plan = null,
  onAgentChange,
  agentDisabled = false,
  models,
  value,
  onChange,
  disabled = false,
  compact = false,
  reportedModel = null,
  defaultEffort = null,
}: {
  /** The agents in the left rail, one entry per plan. */
  agents: AgentChoice[];
  agent: AgentId;
  /** The plan of `agent`. Null: its Default plan. */
  plan?: string | null;
  onAgentChange: (agent: AgentId, plan: string | null) => void;
  /** Turns off switching agents. The rail still shows the current one. */
  agentDisabled?: boolean;
  models: ModelOption[];
  value: ModelChoice;
  /** Gets the new choice, with an effort the new model lacks reset. */
  onChange: (choice: ModelChoice) => void;
  disabled?: boolean;
  compact?: boolean;
  /** The model the CLI reported, or will use, when no model is chosen. */
  reportedModel?: string | null;
  /** The effort the CLI will use when no effort is chosen. */
  defaultEffort?: string | null;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const isOpen = open && !disabled;
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const modelListRef = useRef<HTMLDivElement>(null);
  const effortListRef = useRef<HTMLDivElement>(null);
  const valueId = useId();

  const reportedLabel = reportedModel
    ? (models.find((m) => m.id === reportedModel)?.label ?? modelShortLabel(reportedModel))
    : null;
  const efforts = effortsFor(models, value.model);
  const effortRows = [...efforts];
  if (value.effort !== null && !efforts.includes(value.effort)) effortRows.push(value.effort);
  // With no list, nothing can be checked, so the choice passes as it is.
  const fit = (next: ModelChoice) => (models.length === 0 ? next : fitChoice(next, models));

  const allRows: ModelRow[] = [
    { id: null, label: reportedLabel ? `Default (${reportedLabel})` : "Default model", shortcut: null },
    ...models.map((m) => ({ id: m.id, label: m.label, shortcut: null })),
  ];
  if (value.model !== null && !models.some((m) => m.id === value.model)) {
    allRows.push({ id: value.model, label: modelShortLabel(value.model), shortcut: null });
  }
  let nextShortcut = 1;
  const rows = filterRows(allRows, query).map((r) =>
    r.id !== null && nextShortcut <= SHORTCUT_COUNT ? { ...r, shortcut: nextShortcut++ } : r,
  );

  const agentText = agents.find((a) => a.agent === agent && a.plan === plan)?.label ?? agent;
  const modelText = value.model
    ? compact
      ? modelShortLabel(value.model)
      : (models.find((m) => m.id === value.model)?.label ?? modelShortLabel(value.model))
    : (reportedLabel ?? "Default");
  const shownEffort = value.effort ?? defaultEffort;
  const effortText = shownEffort !== null && effortRows.length > 0 ? effortLabel(shownEffort) : null;
  const effortHeading = value.model ? modelShortLabel(value.model) : (reportedLabel ?? "Default");

  // A press outside must close the panel even when nothing has focus. Safari
  // does not focus a button on click, so a focus check would miss the press.
  useEffect(() => {
    if (!isOpen) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [isOpen]);

  // Start each opening with an empty search, ready to type into.
  useEffect(() => {
    if (!isOpen) return;
    setQuery("");
    searchRef.current?.focus();
  }, [isOpen]);

  const close = (returnFocus: boolean) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus();
  };

  const pickModel = (id: string | null) => {
    if (id !== value.model) onChange(fit({ ...value, model: id }));
  };

  const pickEffort = (effort: string | null) => {
    close(true);
    if (effort !== value.effort) onChange(fit({ ...value, effort }));
  };

  const optionsIn = (list: HTMLDivElement | null) =>
    Array.from(list?.querySelectorAll<HTMLElement>('[role="option"]') ?? []);

  /** Focus the chosen option in `list`, else its first one. */
  const focusList = (list: HTMLDivElement | null) => {
    const options = optionsIn(list);
    (options.find((o) => o.getAttribute("aria-selected") === "true") ?? options[0])?.focus();
  };

  const onPanelKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      // Stop here, so an enclosing dialog does not also close.
      e.preventDefault();
      e.stopPropagation();
      close(true);
      return;
    }
    const index = shortcutIndex(e);
    if (index === null) return;
    const row = rows.filter((r) => r.shortcut !== null)[index];
    if (!row) return;
    e.preventDefault();
    pickModel(row.id);
  };

  const onSearchKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      optionsIn(modelListRef.current)[0]?.focus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (rows[0]) pickModel(rows[0].id);
    }
  };

  /** Arrow keys within a column and across to the other one. Typing goes to the search box. */
  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>, column: "models" | "efforts") => {
    if (typesCharacter(e)) {
      searchRef.current?.focus();
      return;
    }
    if (column === "models" && e.key === "ArrowRight") {
      e.preventDefault();
      focusList(effortListRef.current);
      return;
    }
    if (column === "efforts" && e.key === "ArrowLeft") {
      e.preventDefault();
      focusList(modelListRef.current);
      return;
    }
    const options = optionsIn(column === "models" ? modelListRef.current : effortListRef.current);
    const current = options.findIndex((o) => o === e.target);
    if (column === "models" && e.key === "ArrowUp" && current === 0) {
      e.preventDefault();
      searchRef.current?.focus();
      return;
    }
    const target = nextOptionIndex(e.key, current, options.length);
    if (target === null) return;
    e.preventDefault();
    options[target]?.focus();
  };

  const optionClass = (selected: boolean) =>
    `flex w-full items-center gap-2 px-2 py-1.5 rounded-md text-left text-[12px] transition-colors focus:outline-none hover:bg-surface-hover focus:bg-surface-hover ${
      selected ? "text-text-base" : "text-text-muted hover:text-text-base focus:text-text-base"
    }`;

  return (
    <div ref={rootRef} className="relative min-w-0">
      <button
        ref={triggerRef}
        type="button"
        aria-label="Model"
        aria-haspopup="dialog"
        aria-expanded={isOpen}
        aria-describedby={valueId}
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={(e) => {
          if (!isOpen && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className={`flex max-w-full min-w-0 items-center gap-1.5 px-1.5 py-1 rounded-md cursor-pointer transition-colors hover:bg-surface-hover hover:text-text-base focus-visible:bg-surface-hover focus-visible:text-text-base disabled:cursor-default ${
          isOpen ? "bg-surface-hover text-text-base" : ""
        }`}
      >
        <span aria-hidden="true" className="flex shrink-0">
          <AgentIcon agentId={agent} size={13} />
        </span>
        <span id={valueId} className="flex min-w-0 items-baseline gap-1.5">
          <span className="sr-only">{agentText}</span>
          <span className="truncate">{modelText}</span>
          {effortText && <span className="shrink-0 opacity-60">{effortText}</span>}
        </span>
        <ChevronDown
          size={12}
          className={`shrink-0 transition-transform ${isOpen ? "rotate-180" : ""}`}
          aria-hidden="true"
        />
      </button>
      {isOpen && (
        <DropdownMenu className="absolute right-0 z-50 w-[34rem] max-w-[calc(100vw-2rem)] rounded-lg bg-bg-input border border-border-strong/40 shadow-lg overflow-hidden">
          <div role="dialog" aria-label="Model and effort" onKeyDown={onPanelKeyDown} className="flex max-h-80">
            {/* ── Agents ── */}
            <div
              role="group"
              aria-label="Agent"
              className="flex w-11 shrink-0 flex-col items-center gap-1 py-2 border-r border-border-strong/40"
            >
              {agents.map((a) => {
                const active = a.agent === agent && a.plan === plan;
                const initial = planInitial(a.label);
                return (
                  <button
                    key={`${a.agent}:${a.plan ?? ""}`}
                    type="button"
                    aria-label={a.label}
                    aria-pressed={active}
                    title={a.label}
                    disabled={!active && agentDisabled}
                    onClick={() => {
                      if (!active) onAgentChange(a.agent, a.plan);
                    }}
                    className={`relative flex h-8 w-8 items-center justify-center rounded-md transition-colors focus:outline-none focus-visible:bg-surface-hover disabled:cursor-default disabled:opacity-30 ${
                      active ? "" : "opacity-60 hover:opacity-100 hover:bg-surface-hover"
                    }`}
                  >
                    <span aria-hidden="true" className="flex">
                      <AgentIcon agentId={a.agent} size={18} />
                    </span>
                    {initial !== "" && (
                      <span
                        aria-hidden="true"
                        className="absolute -bottom-0.5 -right-0.5 rounded-sm bg-bg-base px-0.5 text-[9px] font-semibold leading-tight text-text-base"
                      >
                        {initial}
                      </span>
                    )}
                    {active && (
                      <span
                        aria-hidden="true"
                        className="absolute -right-1.5 top-1.5 bottom-1.5 w-0.5 rounded-full bg-brand"
                      />
                    )}
                  </button>
                );
              })}
            </div>

            {/* ── Models ── */}
            <div className="flex min-w-0 flex-1 flex-col">
              <label className="mx-3 mt-2 mb-1 flex items-center gap-2 border-b border-border-strong/40 pb-1.5 text-text-muted">
                <Search size={13} className="shrink-0" aria-hidden="true" />
                <input
                  ref={searchRef}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={onSearchKeyDown}
                  placeholder="Search models..."
                  aria-label="Search models"
                  spellCheck={false}
                  className="min-w-0 flex-1 bg-transparent text-[12px] text-text-base outline-none placeholder:text-text-muted"
                />
              </label>
              <div
                ref={modelListRef}
                role="listbox"
                aria-label="Model"
                onKeyDown={(e) => onListKeyDown(e, "models")}
                className="flex flex-1 flex-col overflow-y-auto px-1.5 pb-1.5 custom-scrollbar"
              >
                {rows.map((r) => {
                  const selected = r.id === value.model;
                  return (
                    <button
                      key={r.id ?? ""}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      tabIndex={-1}
                      title={r.label}
                      onClick={() => pickModel(r.id)}
                      className={optionClass(selected)}
                    >
                      <span aria-hidden="true" className="flex shrink-0">
                        <AgentIcon agentId={agent} size={13} />
                      </span>
                      <span className="flex-1 truncate">{r.label}</span>
                      {selected && <Check size={12} className="shrink-0 text-brand" aria-hidden="true" />}
                      {r.shortcut !== null && (
                        <kbd aria-hidden="true" className="shrink-0 rounded bg-bg-sidebar px-1 py-0.5 font-sans text-[10px] text-text-muted">
                          {SHORTCUT_PREFIX}
                          {r.shortcut}
                        </kbd>
                      )}
                    </button>
                  );
                })}
                {rows.length === 0 && <p className="px-2 py-1.5 text-[12px] text-text-muted">No models match.</p>}
              </div>
            </div>

            {/* ── Effort ── */}
            {effortRows.length > 0 && (
              <div className="flex w-44 shrink-0 flex-col border-l border-border-strong/40">
                <div className="flex items-baseline justify-between gap-2 px-3 pt-2.5 pb-1.5 text-[11px] text-text-muted">
                  <span className="shrink-0">Effort</span>
                  <span className="truncate">{effortHeading}</span>
                </div>
                <div
                  ref={effortListRef}
                  role="listbox"
                  aria-label="Effort"
                  onKeyDown={(e) => onListKeyDown(e, "efforts")}
                  className="flex flex-1 flex-col overflow-y-auto px-1.5 pb-1.5 custom-scrollbar"
                >
                  {[null, ...effortRows].map((effort) => {
                    const selected = effort === value.effort;
                    return (
                      <button
                        key={effort ?? ""}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        tabIndex={-1}
                        onClick={() => pickEffort(effort)}
                        className={optionClass(selected)}
                      >
                        <span className="flex-1 truncate">{effortRowLabel(effort, defaultEffort)}</span>
                        {selected && <Check size={12} className="shrink-0 text-brand" aria-hidden="true" />}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
        </DropdownMenu>
      )}
    </div>
  );
}

/** The label of an effort row. Null is the default row, named after the CLI's effort when known. */
function effortRowLabel(effort: string | null, defaultEffort: string | null): string {
  if (effort !== null) return effortLabel(effort);
  return defaultEffort ? `Default (${effortLabel(defaultEffort)})` : "Default";
}
