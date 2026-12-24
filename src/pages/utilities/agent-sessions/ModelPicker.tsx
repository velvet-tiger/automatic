import { uiText } from "../../../lib/i18n";
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Check, ChevronDown, ChevronLeft, ChevronRight, Pin, Search } from "lucide-react";
import { AgentIcon } from "../../../components/AgentIcon";
import { DropdownMenu } from "../../../components/DropdownMenu";
import {
  effortChoiceLabel,
  effortLabel,
  effortsFor,
  fitChoice,
  groupModels,
  listModels,
  modelShortLabel,
  providerLabel,
  savedPins,
  savePins,
  searchModels,
  startingPins,
  togglePin,
  type AgentChoice,
  type AgentId,
  type ModelChoice,
  type ModelOption,
} from "../../../lib/agentSessions";
import { clearAgentDefaultChoice, saveAgentDefaultChoice, useSessionDefaults } from "../../../lib/sessionDefaultsSetting";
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

/** One model row of the main list. `id` null is the default. */
interface ModelRow {
  id: string | null;
  label: string;
  /** Grey text after the label, such as the group in search results. */
  sub: string | null;
  /** The 1-based number of its ⌘ shortcut, or null for none. */
  shortcut: number | null;
}

/** How many models get a ⌘1 to ⌘9 shortcut. */
const SHORTCUT_COUNT = 9;

/** The modifier shown before a shortcut number: ⌘ on macOS, Ctrl+ elsewhere. */
const SHORTCUT_PREFIX = IS_MAC ? "⌘" : "Ctrl+";

/** Where each agent's CLI keeps its own default, for the Default row's note. */
const CLI_SETTINGS: Record<AgentId, string> = {
  claude: "Claude settings",
  codex: "Codex settings",
  cursor: "Cursor CLI settings",
};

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

/** Whether `choice` names a model or an effort. */
function isSet(choice: ModelChoice | undefined): choice is ModelChoice {
  return choice !== undefined && (choice.model !== null || choice.effort !== null);
}

/**
 * The agent, model and effort picker for the message box footer. The
 * trigger shows the agent's icon, the model and the effort. It opens a
 * panel with the agents on the left, a searchable model list, and the
 * efforts the chosen model accepts on the right.
 *
 * The model list starts with Default: the model and effort used when none
 * is chosen, with a note naming where that comes from. With `defaults`
 * "resolved", for a caller that starts new sessions from Automatic's own
 * default (Settings > Workspace), that default wins over the CLI's
 * settings; elsewhere Default is the CLI's, since a run with no model
 * chosen uses it. Below it are the pinned models, numbered ⌘1 to ⌘9,
 * and "All models", which opens a second column with every model under its
 * group. A pin button on each row adds or removes it from the main list;
 * the pins are kept per agent on this machine. Typing searches every model
 * and shows one flat list with each model's group.
 *
 * Picking an agent or a model keeps the panel open, so the effort can be
 * set next. Picking an effort closes it. The effort column is titled
 * "Thinking" for a model whose effort turns thinking on or off, and is
 * hidden when the model accepts no effort. A value the list does not hold,
 * such as a saved model the list has not loaded yet, still shows as itself.
 *
 * A bar under the lists makes the current choice Automatic's default for
 * new sessions of the agent, or resets that default. It is hidden with
 * `defaults` "edited", for the Settings screen whose value is that default.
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
  defaults = "cli",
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
  /**
   * How Automatic's own new-session default relates to this picker.
   * "resolved": the caller starts from it, so Default is that default.
   * "edited": the value is that default, so Default is the CLI's and the
   * bar is hidden. "cli": Default is the CLI's, which is what a run with no
   * model chosen uses.
   */
  defaults?: "resolved" | "edited" | "cli";
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [allOpen, setAllOpen] = useState(false);
  const [pinsByAgent, setPinsByAgent] = useState<Partial<Record<AgentId, string[]>>>({});
  const [barError, setBarError] = useState<string | null>(null);
  const isOpen = open && !disabled;
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const modelListRef = useRef<HTMLDivElement>(null);
  const allListRef = useRef<HTMLDivElement>(null);
  const effortListRef = useRef<HTMLDivElement>(null);
  const allRowRef = useRef<HTMLButtonElement>(null);
  const valueId = useId();

  const sessionDefaults = useSessionDefaults();
  const ownDefault = defaults === "edited" ? undefined : sessionDefaults?.[agent];
  /** Automatic's default for new sessions of this agent, when one is set. */
  const own = isSet(ownDefault) ? ownDefault : null;
  /** Automatic's default stands for Default only where the caller starts from it. */
  const ownOnRow = defaults === "resolved" ? own : null;

  const modelOf = (id: string | null) => (id === null ? undefined : models.find((m) => m.id === id));
  const labelOf = (id: string) => modelOf(id)?.label ?? modelShortLabel(id);
  /** "Opus 5.5 · High", with a missing effort shown as the model's own default. */
  const choiceText = (choice: ModelChoice): string | null => {
    if (choice.model === null) return null;
    const effort = choice.effort ?? modelOf(choice.model)?.defaultEffort ?? null;
    const label = labelOf(choice.model);
    return effort ? `${label} · ${effortChoiceLabel(effort, modelOf(choice.model))}` : label;
  };

  /** What Default uses: Automatic's default where it applies, else the CLI's. */
  const cliDefault: ModelChoice = { model: reportedModel, effort: defaultEffort };
  const defaultChoice: ModelChoice = ownOnRow ?? cliDefault;
  const defaultSource = ownOnRow ? "Automatic" : CLI_SETTINGS[agent];
  /** What a new session uses with no model chosen, which the bar compares against. */
  const newSessionDefault: ModelChoice = own ?? cliDefault;
  const defaultText = choiceText(defaultChoice);
  const defaultModel = defaultChoice.model;

  /** The model the session runs, and its option when the list holds it. */
  const effectiveModel = value.model ?? defaultModel;
  const effectiveOption = modelOf(effectiveModel);
  // The column and `fit` read the same model's efforts, so an effort picked on Default is kept.
  const efforts = effortsFor(models, value.model, defaultModel);
  const effortRows = [...efforts];
  if (value.effort !== null && !efforts.includes(value.effort)) effortRows.push(value.effort);
  // With no list, nothing can be checked, so the choice passes as it is.
  const fit = (next: ModelChoice) => (models.length === 0 ? next : fitChoice(next, models, defaultModel));

  const pins = pinsByAgent[agent] ?? savedPins(agent) ?? startingPins(agent, models, reportedModel);
  const pinned = pins.map((id) => modelOf(id)).filter((m): m is ModelOption => m !== undefined);
  const isPinned = (id: string) => pins.includes(id);
  const flipPin = (id: string) => {
    const next = togglePin(pins, id);
    savePins(agent, next);
    setPinsByAgent((p) => ({ ...p, [agent]: next }));
  };

  // The Default row stands for Automatic's default when one is set, so a
  // value equal to it is the Default row, not a pinned one.
  const defaultSelected =
    value.model === null || (ownOnRow !== null && value.model === ownOnRow.model && value.effort === ownOnRow.effort);
  const searching = query.trim() !== "";
  const defaultLabel = defaultText ? `Default (${defaultText})` : "Default model";
  let rows: ModelRow[];
  if (searching) {
    rows = searchModels(models, query).map((m) => ({ id: m.id, label: m.label, sub: m.group, shortcut: null }));
  } else {
    rows = [{ id: null, label: defaultLabel, sub: null, shortcut: null }, ...pinned.map((m) => ({ id: m.id, label: m.label, sub: null, shortcut: null }))];
    if (value.model !== null && modelOf(value.model) === undefined) {
      rows.push({ id: value.model, label: modelShortLabel(value.model), sub: null, shortcut: null });
    }
  }
  let nextShortcut = 1;
  rows = rows.map((r) => (r.id !== null && nextShortcut <= SHORTCUT_COUNT ? { ...r, shortcut: nextShortcut++ } : r));
  const rowSelected = (id: string | null) => (id === null ? defaultSelected : !defaultSelected && id === value.model);
  /** A chosen model the main list does not show, named on the All models row. */
  const hiddenChoice = !defaultSelected && value.model !== null && modelOf(value.model) !== undefined && !isPinned(value.model) ? value.model : null;
  const showAll = allOpen && !searching;

  const agentText = agents.find((a) => a.agent === agent && a.plan === plan)?.label ?? agent;
  const modelText = value.model
    ? compact
      ? modelShortLabel(value.model)
      : labelOf(value.model)
    : reportedModel
      ? labelOf(reportedModel)
      : "Default";
  const shownEffort = value.effort ?? (value.model === null ? defaultChoice.effort : null) ?? defaultEffort;
  const effortText = shownEffort !== null && effortRows.length > 0 ? effortChoiceLabel(shownEffort, effectiveOption) : null;
  const effortHeading = effectiveModel ? labelOf(effectiveModel) : "Default";
  const effortTitle = effectiveOption?.effortKind === "thinking" ? "Thinking" : "Effort";
  // The caller's `defaultEffort` is the CLI's effort for the chosen model, so it comes before the list's.
  const modelDefaultEffort =
    (value.model === null ? defaultChoice.effort : null) ?? defaultEffort ?? effectiveOption?.defaultEffort ?? null;

  // The bar: the choice a new session would save, against the default.
  const chosen: ModelChoice = {
    model: effectiveModel,
    effort: value.effort ?? (value.model === null ? defaultChoice.effort : null),
  };
  const shownEffortOf = (c: ModelChoice) => c.effort ?? modelOf(c.model)?.defaultEffort ?? null;
  const differs = chosen.model !== newSessionDefault.model || shownEffortOf(chosen) !== shownEffortOf(newSessionDefault);
  const showBar = defaults !== "edited" && (differs || own !== null);
  const newSessionText = choiceText(newSessionDefault);
  const agentName = providerLabel(agent);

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

  // Start each opening with an empty search and only the main list, ready to type into.
  useEffect(() => {
    if (!isOpen) return;
    setQuery("");
    setAllOpen(false);
    setBarError(null);
    searchRef.current?.focus();
  }, [isOpen]);

  const close = (returnFocus: boolean) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus();
  };

  const pickModel = (id: string | null) => {
    if (id === null) {
      // Default is Automatic's default when one is set.
      const next = ownOnRow ?? { model: null, effort: null };
      if (next.model !== value.model || next.effort !== value.effort) onChange(fit(next));
      return;
    }
    if (id !== value.model) onChange(fit({ ...value, model: id }));
  };

  const pickEffort = (effort: string | null) => {
    close(true);
    if (effort !== value.effort) onChange(fit({ ...value, effort }));
  };

  const makeDefault = () => {
    setBarError(null);
    saveAgentDefaultChoice(agent, chosen).catch((e: unknown) => {
      console.warn(`[agent-sessions] could not save the ${agent} default`, e);
      setBarError(uiText("Automatic could not save the default. Try again."));
    });
  };

  const resetDefault = () => {
    setBarError(null);
    clearAgentDefaultChoice(agent).catch((e: unknown) => {
      console.warn(`[agent-sessions] could not reset the ${agent} default`, e);
      setBarError(uiText("Automatic could not reset the default. Try again."));
    });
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

  const openAll = () => {
    setAllOpen(true);
    // The column renders on the next paint.
    requestAnimationFrame(() => focusList(allListRef.current));
  };

  /** Arrow keys within a column and across to the next one. Typing goes to the search box. */
  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>, column: "models" | "all" | "efforts") => {
    if (typesCharacter(e)) {
      searchRef.current?.focus();
      return;
    }
    if (column === "models" && e.key === "ArrowRight") {
      e.preventDefault();
      if (e.target === allRowRef.current) openAll();
      else focusList(effortListRef.current);
      return;
    }
    if (column === "all" && e.key === "ArrowLeft") {
      e.preventDefault();
      setAllOpen(false);
      allRowRef.current?.focus();
      return;
    }
    if (column === "all" && e.key === "ArrowRight") {
      e.preventDefault();
      focusList(effortListRef.current);
      return;
    }
    if (column === "efforts" && e.key === "ArrowLeft") {
      e.preventDefault();
      focusList(showAll ? allListRef.current : modelListRef.current);
      return;
    }
    const list = column === "models" ? modelListRef.current : column === "all" ? allListRef.current : effortListRef.current;
    const options = optionsIn(list);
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

  const optionClass = (selected: boolean, grow = true) =>
    `flex min-w-0 ${grow ? "flex-1" : "shrink-0"} items-center gap-2 px-2 py-1.5 rounded-md text-left text-[12px] transition-colors focus:outline-none hover:bg-surface-hover focus:bg-surface-hover ${
      selected ? "text-text-base" : "text-text-muted hover:text-text-base focus:text-text-base"
    }`;

  const pinButton = (m: ModelOption, alwaysShown: boolean) => {
    const on = isPinned(m.id);
    return (
      <button
        type="button"
        tabIndex={-1}
        aria-label={on ? uiText("Unpin {0}", m.label) : uiText("Pin {0}", m.label)}
        aria-pressed={on}
        title={on ? uiText("Unpin") : uiText("Pin to the list")}
        onClick={() => flipPin(m.id)}
        className={`flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded transition-opacity hover:bg-bg-sidebar hover:text-text-base focus-visible:opacity-100 group-hover:opacity-100 ${
          on ? "text-brand" : "text-text-muted"
        } ${on && alwaysShown ? "opacity-100" : "opacity-0"}`}
      >
        <Pin size={11} aria-hidden="true" />
      </button>
    );
  };

  /** One model row: the option, then its pin button beside it. */
  const modelRow = (
    key: string,
    m: ModelOption | undefined,
    row: { id: string | null; label: string; sub: string | null; shortcut: number | null; note?: string },
    pinAlwaysShown: boolean,
  ): ReactNode => {
    const selected = rowSelected(row.id);
    return (
      <div key={key} className="group flex items-center gap-1 pr-1">
        <button
          type="button"
          role="option"
          aria-selected={selected}
          tabIndex={-1}
          title={row.label}
          onClick={() => pickModel(row.id)}
          className={optionClass(selected)}
        >
          <span aria-hidden="true" className="flex shrink-0">
            <AgentIcon agentId={agent} size={13} />
          </span>
          <span className="min-w-0 flex-1">
            <span className="block truncate">{row.label}</span>
            {row.note && <span className="block truncate text-[10.5px] text-text-muted opacity-80">{row.note}</span>}
          </span>
          {row.sub && <span className="max-w-[7rem] shrink-0 truncate text-[11px] text-text-muted opacity-80">{row.sub}</span>}
          {selected && <Check size={12} className="shrink-0 text-brand" aria-hidden="true" />}
          {row.shortcut !== null && (
            <kbd aria-hidden="true" className="shrink-0 rounded bg-bg-sidebar px-1 py-0.5 font-sans text-[10px] text-text-muted">
              {SHORTCUT_PREFIX}
              {row.shortcut}
            </kbd>
          )}
        </button>
        {m && pinButton(m, pinAlwaysShown)}
      </div>
    );
  };

  return (
    <div ref={rootRef} className="relative min-w-0">
      <button
        ref={triggerRef}
        type="button"
        aria-label={uiText("Model")}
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
        <DropdownMenu className="absolute right-0 z-50 flex w-max max-w-[calc(100vw-2rem)] flex-col rounded-lg bg-bg-input border border-border-strong/40 shadow-lg overflow-hidden">
          <div role="dialog" aria-label={uiText("Model and effort")} onKeyDown={onPanelKeyDown} className="flex flex-col">
            <div className="flex max-h-80 min-h-0">
              {/* ── Agents ── */}
              <div
                role="group"
                aria-label={uiText("Agent")}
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

              {/* ── Models: Default, the pinned models and All models, or search results ── */}
              <div className="flex w-72 min-w-0 shrink-0 flex-col">
                <label className="mx-3 mt-2 mb-1 flex items-center gap-2 border-b border-border-strong/40 pb-1.5 text-text-muted">
                  <Search size={13} className="shrink-0" aria-hidden="true" />
                  <input
                    ref={searchRef}
                    value={query}
                    onChange={(e) => {
                      setQuery(e.target.value);
                      setAllOpen(false);
                    }}
                    onKeyDown={onSearchKeyDown}
                    placeholder={uiText("Search models...")}
                    aria-label={uiText("Search models")}
                    spellCheck={false}
                    className="min-w-0 flex-1 bg-transparent text-[12px] text-text-base outline-none placeholder:text-text-muted"
                  />
                </label>
                <div
                  ref={modelListRef}
                  role="listbox"
                  aria-label={uiText("Model")}
                  onKeyDown={(e) => onListKeyDown(e, "models")}
                  className="flex flex-1 flex-col overflow-y-auto px-1.5 pb-1.5 custom-scrollbar"
                >
                  {rows.map((r) =>
                    modelRow(
                      r.id ?? "",
                      modelOf(r.id),
                      r.id === null ? { ...r, note: `Set in ${defaultSource}` } : r,
                      false,
                    ),
                  )}
                  {searching && rows.length === 0 && <p className="px-2 py-1.5 text-[12px] text-text-muted">{uiText("No models match.")}</p>}
                  {!searching && models.length > 0 && (
                    <>
                      <div aria-hidden="true" className="mx-2 my-1 h-px bg-border-strong/40" />
                      <button
                        ref={allRowRef}
                        type="button"
                        role="option"
                        aria-selected={hiddenChoice !== null}
                        tabIndex={-1}
                        onClick={() => setAllOpen((v) => !v)}
                        className={`${optionClass(hiddenChoice !== null)} ${showAll ? "bg-surface-hover text-text-base" : ""}`}
                      >
                        <span aria-hidden="true" className="w-[13px] shrink-0" />
                        <span className="flex-1 truncate">{uiText("All models")}</span>
                        <span className="max-w-[7rem] shrink-0 truncate text-[11px] text-text-muted opacity-80">
                          {hiddenChoice !== null ? labelOf(hiddenChoice) : models.length}
                        </span>
                        {hiddenChoice !== null && <Check size={12} className="shrink-0 text-brand" aria-hidden="true" />}
                        <ChevronRight size={12} className="shrink-0 text-text-muted" aria-hidden="true" />
                      </button>
                    </>
                  )}
                </div>
              </div>

              {/* ── All models, by group ── */}
              {showAll && (
                <div className="flex w-64 min-w-0 shrink-0 flex-col border-l border-border-strong/40">
                  <div className="flex items-baseline justify-between gap-2 px-3 pt-2.5 pb-1.5 text-[11px] text-text-muted">
                    <button
                      type="button"
                      tabIndex={-1}
                      onClick={() => setAllOpen(false)}
                      className="flex shrink-0 items-center gap-0.5 hover:text-text-base"
                    >
                      <ChevronLeft size={11} aria-hidden="true" />
                      {uiText("All models")}
                    </button>
                    <span className="truncate">{uiText("Pin to add to the list")}</span>
                  </div>
                  <div
                    ref={allListRef}
                    role="listbox"
                    aria-label={uiText("All models")}
                    onKeyDown={(e) => onListKeyDown(e, "all")}
                    className="flex flex-1 flex-col overflow-y-auto px-1.5 pb-1.5 custom-scrollbar"
                  >
                    {groupModels(models).map((g) => (
                      <div key={g.group ?? ""} role="group" aria-label={g.group ?? undefined}>
                        {g.group !== null && (
                          <div aria-hidden="true" className="px-2 pt-2 pb-1 text-[10px] uppercase tracking-wider text-text-muted opacity-80">
                            {g.group}
                          </div>
                        )}
                        {g.models.map((m) => modelRow(m.id, m, { id: m.id, label: m.label, sub: null, shortcut: null }, true))}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* ── Effort ── */}
              {effortRows.length > 0 && (
                <div className="flex w-44 shrink-0 flex-col border-l border-border-strong/40">
                  <div className="flex items-baseline justify-between gap-2 px-3 pt-2.5 pb-1.5 text-[11px] text-text-muted">
                    <span className="shrink-0">{effortTitle}</span>
                    <span className="truncate">{effortHeading}</span>
                  </div>
                  <div
                    ref={effortListRef}
                    role="listbox"
                    aria-label={effortTitle}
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
                          className={optionClass(selected, false)}
                        >
                          <span className="flex-1 truncate">{effortRowLabel(effort, modelDefaultEffort)}</span>
                          {selected && <Check size={12} className="shrink-0 text-brand" aria-hidden="true" />}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>

            {/* ── Default bar. width 0 + min-width 100%: the lists set the panel's width, and the bar wraps inside it. ── */}
            {showBar && (
              <div
                role="group"
                aria-label={uiText("Default for new sessions")}
                className="flex w-0 min-w-full flex-wrap items-center gap-2 border-t border-border-strong/40 bg-bg-sidebar px-3 py-2 text-[11.5px]"
              >
                <span className="min-w-0 flex-[1_1_10rem] text-text-muted">
                  {barError ??
                    (differs
                      ? uiText("New {0} sessions use {1}.", agentName, newSessionText ?? "the CLI's default")
                      : uiText("{0} is your default for new {1} sessions.", newSessionText ?? "This", agentName))}
                </span>
                {differs && (
                  <button
                    type="button"
                    onClick={makeDefault}
                    className="whitespace-nowrap rounded-md border border-brand bg-brand px-2.5 py-1 text-white hover:opacity-90"
                  >
                    {uiText("Make")} {choiceText(chosen) ?? uiText("this")} {uiText("the default")}
                  </button>
                )}
                {own !== null && (
                  <button
                    type="button"
                    onClick={resetDefault}
                    className="whitespace-nowrap rounded-md border border-border-strong/40 bg-bg-input px-2.5 py-1 text-text-base hover:bg-surface-hover"
                  >
                    {uiText("Reset to")} {CLI_SETTINGS[agent]}
                  </button>
                )}
              </div>
            )}
          </div>
        </DropdownMenu>
      )}
    </div>
  );
}

/** The label of an effort row. Null is the default row, named after the model's default effort when known. */
function effortRowLabel(effort: string | null, defaultEffort: string | null): string {
  if (effort !== null) return effortLabel(effort);
  return defaultEffort ? `Default (${effortLabel(defaultEffort)})` : "Default";
}
