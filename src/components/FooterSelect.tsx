// A compact picker: a button that opens Automatic's own list. Used by the
// agent session footer and by settings that need a short choice list.

import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Check, ChevronDown } from "lucide-react";
import { useUi2 } from "../lib/ui2";
import { DropdownMenu } from "./DropdownMenu";

/**
 * A footer picker: an icon, the current value and a chevron. Choosing the
 * value opens an Automatic list, the same kind the other pickers use. The
 * list opens above or below the picker and checks the current choice.
 * `iconOnly` draws just the icon, and the current value shows only in the
 * list. `align="end"` lines the list up with the picker's right edge, which
 * keeps it inside the box for pickers at the right of the footer.
 * `size="heading"` draws the value as part of a heading: it takes the
 * heading's text size, with a dotted underline and a larger chevron. The
 * list keeps its normal size. An option with `group` draws in bold as the
 * start of a group, and one with `indent` sits indented under it. Both
 * stay choices. Options that share a `section` are listed under that
 * section's title, which is not a choice. A section starts where the
 * previous option's section differs, so a value can be listed in more than
 * one section.
 *
 * `size="field"` draws a bordered form field as wide as its container. Its
 * list is at least as wide as the field, and typing a letter moves to the next
 * choice that starts with it, as in a native select.
 *
 * Enter, Space or Arrow Down opens the list with the current choice focused.
 * Arrow keys, Home and End move between choices. Enter or Space picks one.
 * Escape closes the list and returns focus to the picker.
 */
/** One choice in a {@link FooterSelect} list. */
export interface FooterSelectOption<T extends string> {
  value: T;
  label: string;
  /** Draw in bold as the start of a group. Still a choice. */
  group?: boolean;
  /** Sit indented under the option above. */
  indent?: boolean;
  /** The title of the section this option is listed under. */
  section?: string;
  /** Listed, but cannot be picked. */
  disabled?: boolean;
  /** One line under the label that says what the choice does. */
  help?: string;
}

export function FooterSelect<T extends string>({
  label,
  icon,
  value,
  options,
  onChange,
  onRepick,
  disabled = false,
  iconOnly = false,
  display,
  prefix,
  className = "",
  valueClassName,
  align = "start",
  size = "default",
  overPage = false,
  id,
}: {
  /** Accessible name, such as "Project". Also the tooltip when `iconOnly`. */
  label: string;
  icon?: ReactNode;
  value: T;
  options: FooterSelectOption<T>[];
  onChange: (value: T) => void;
  /** Called instead of `onChange` when the user picks the value already shown. */
  onRepick?: () => void;
  disabled?: boolean;
  /** Show only the icon. Needs `icon`. */
  iconOnly?: boolean;
  /** The text shown for the current value, when shorter than its option
   * label. The list still shows the option labels. */
  display?: string;
  /** Names the picker beside its value, such as "Work type". */
  prefix?: string;
  /** Extra classes, such as a text colour. */
  className?: string;
  /** Extra classes for the value text, such as one that hides it when narrow. Also adds a tooltip with the value. */
  valueClassName?: string;
  /** The edge of the picker the list lines up with. */
  align?: "start" | "end";
  /** "heading" fits the picker into a line of heading text. "field" draws a form field. */
  size?: "default" | "heading" | "field";
  /** Draw the list over the page in either look, for a picker in a dialog that could cut it off. */
  overPage?: boolean;
  /** Id of the button, so a `<label htmlFor>` can point at it. */
  id?: string;
}) {
  const heading = size === "heading";
  const field = size === "field";
  // UI 2.0 draws the list over the page, so a card or pane around the picker cannot cut it off.
  const floating = useUi2() || overPage;
  const [open, setOpen] = useState(false);
  const isOpen = open && !disabled;
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const typed = useRef({ text: "", at: 0 });
  const valueId = useId();
  const hasHelp = options.some((o) => o.help !== undefined);
  const current = display ?? options.find((o) => o.value === value)?.label ?? value;

  // A press outside must close the list even when nothing has focus. Safari
  // does not focus a button on click, so a focus check would miss the press.
  useEffect(() => {
    if (!isOpen) return;
    const closeOnOutsidePress = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePress);
    return () => document.removeEventListener("mousedown", closeOnOutsidePress);
  }, [isOpen]);

  // Focus can leave the list while it is open, such as after a press on a
  // choice that is off. Escape must still close only the list, so catch it
  // before the drawer or dialog around the picker does.
  useEffect(() => {
    if (!isOpen || !floating) return;
    const closeOnEscape = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      setOpen(false);
      triggerRef.current?.focus();
    };
    window.addEventListener("keydown", closeOnEscape, true);
    return () => window.removeEventListener("keydown", closeOnEscape, true);
  }, [isOpen, floating]);

  // Focus the current choice when the list opens, so arrow keys work at once.
  useEffect(() => {
    if (!isOpen || !listRef.current) return;
    const selected = listRef.current.querySelector<HTMLElement>('[aria-selected="true"]');
    (selected ?? listRef.current.querySelector<HTMLElement>('[role="option"]:not(:disabled)'))?.focus();
  }, [isOpen]);

  const close = (returnFocus: boolean) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus();
  };

  const pick = (next: T) => {
    close(true);
    if (next !== value) onChange(next);
    else onRepick?.();
  };

  const onTriggerKeyDown = (e: KeyboardEvent<HTMLButtonElement>) => {
    if (!isOpen && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      setOpen(true);
    }
  };

  const onListKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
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
    const items = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[role="option"]:not(:disabled)') ?? []);
    const current = items.findIndex((item) => item === e.target);
    let next = nextOptionIndex(e.key, current, items.length);
    if (field && next === null && isTypedCharacter(e)) {
      const continued = e.timeStamp - typed.current.at < TYPE_AHEAD_MS;
      typed.current = { text: (continued ? typed.current.text : "") + e.key, at: e.timeStamp };
      next = typedOptionIndex(typed.current.text, current, items.map((item) => item.textContent ?? ""));
    }
    if (next === null) return;
    e.preventDefault();
    items[next]?.focus();
  };

  return (
    <div ref={rootRef} className={`relative min-w-0 ${className}`}>
      <button
        ref={triggerRef}
        id={id}
        type="button"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-describedby={iconOnly ? undefined : valueId}
        title={iconOnly ? label : valueClassName ? `${label}: ${current}` : undefined}
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={onTriggerKeyDown}
        className={`flex max-w-full min-w-0 items-center ${TRIGGER_SIZE[size]} cursor-pointer transition-colors hover:bg-surface-hover hover:text-text-base focus-visible:bg-surface-hover focus-visible:text-text-base disabled:cursor-default ${
          isOpen ? "bg-surface-hover text-text-base" : ""
        }`}
      >
        {icon}
        {!iconOnly && (
          <>
            <span
              id={valueId}
              className={`truncate ${valueClassName ?? ""} ${field ? "min-w-0 flex-1" : ""} ${heading ? "underline decoration-dotted decoration-2 decoration-text-muted/50 underline-offset-[6px]" : ""}`}
            >
              {prefix ? (
                <>
                  {prefix}: <span className="font-medium text-text-base">{current}</span>
                </>
              ) : (
                current
              )}
            </span>
            <ChevronDown
              size={heading ? 18 : 12}
              className={`shrink-0 transition-transform ${heading ? "text-text-muted" : ""} ${isOpen ? "rotate-180" : ""}`}
              aria-hidden="true"
            />
          </>
        )}
      </button>
      {isOpen && (
        <DropdownMenu
          floating={floating ? { matchWidth: field, onAnchorHidden: () => setOpen(false) } : undefined}
          className={`absolute ${align === "end" ? "right-0" : "left-0"} z-50 ${field ? "min-w-full w-max" : "min-w-44"} ${hasHelp ? "w-96 max-w-[calc(100vw-2rem)] max-h-[28rem]" : "max-w-72 max-h-72"} overflow-y-auto py-1 rounded-md font-normal tracking-normal leading-normal bg-bg-input border border-border-strong/40 shadow-lg custom-scrollbar`}
        >
          <div ref={listRef} role="listbox" aria-label={label} onKeyDown={onListKeyDown} className="flex flex-col">
            {sectionRuns(options).map((run, runIndex) => (
              <div
                key={runIndex}
                role={run.section === undefined ? "presentation" : "group"}
                aria-label={run.section}
                className="flex flex-col"
              >
                {run.section !== undefined && (
                  <div
                    aria-hidden="true"
                    className={`px-3 pb-1 text-[10px] font-semibold uppercase tracking-wider text-text-muted/70 ${runIndex === 0 ? "pt-1" : "pt-2.5"}`}
                  >
                    {run.section}
                  </div>
                )}
                {run.options.map((o, i) => {
                  const selected = o.value === value;
                  return (
                    <button
                      key={`${o.value}:${i}`}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      tabIndex={-1}
                      disabled={o.disabled}
                      title={o.label}
                      onClick={() => pick(o.value)}
                      className={`flex w-full ${o.help ? "items-start" : "items-center"} gap-2 ${o.indent ? "pl-6 pr-3" : "px-3"} py-1.5 text-left text-[12px] transition-colors focus:outline-none disabled:cursor-default disabled:opacity-50 ${
                        o.group ? "font-semibold" : ""
                      } ${
                        selected
                          ? "text-text-base bg-bg-sidebar"
                          : "text-text-muted hover:bg-bg-sidebar hover:text-text-base focus:bg-bg-sidebar focus:text-text-base"
                      }`}
                    >
                      <Check
                        size={11}
                        className={`shrink-0 ${o.help ? "mt-1" : ""} ${selected ? "opacity-100 text-brand" : "opacity-0"}`}
                        aria-hidden="true"
                      />
                      {o.help ? (
                        <span className="min-w-0">
                          <span className="block truncate text-text-base">{o.label}</span>
                          <span className="block text-[11px] text-text-muted ui2:text-text-subtle">{o.help}</span>
                        </span>
                      ) : (
                        <span className="truncate">{o.label}</span>
                      )}
                    </button>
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

const TRIGGER_SIZE: Record<"default" | "heading" | "field", string> = {
  default: "gap-1.5 px-1.5 py-1 rounded-md",
  heading: "gap-1 px-1 rounded-lg",
  field:
    "h-[30px] w-full gap-1.5 rounded-lg border border-line px-2.5 text-left text-[12px] text-text-base disabled:text-text-muted disabled:hover:bg-transparent disabled:hover:text-text-muted disabled:[&>svg]:opacity-40",
};

/** How long after a key the next one still adds to the typed text. */
const TYPE_AHEAD_MS = 700;

/** Whether a key press types a character. Space is left out, because it picks the focused choice. */
function isTypedCharacter(e: KeyboardEvent): boolean {
  return e.key.length === 1 && e.key !== " " && !e.metaKey && !e.ctrlKey && !e.altKey;
}

/**
 * The index of the next label that starts with `typed`, or null when none
 * does. One letter moves past `current`, so repeating it steps through the
 * matches. Longer text may keep the current choice.
 */
export function typedOptionIndex(typed: string, current: number, labels: readonly string[]): number | null {
  const text = typed.toLowerCase();
  const start = text.length === 1 ? current + 1 : Math.max(current, 0);
  for (let step = 0; step < labels.length; step++) {
    const index = (start + step) % labels.length;
    if (labels[index]!.trim().toLowerCase().startsWith(text)) return index;
  }
  return null;
}

/**
 * `options` split into runs of neighbours that share a section. Options
 * without a section form runs with an undefined section, which draw no title.
 */
export function sectionRuns<T extends string>(
  options: readonly FooterSelectOption<T>[],
): { section: string | undefined; options: FooterSelectOption<T>[] }[] {
  const runs: { section: string | undefined; options: FooterSelectOption<T>[] }[] = [];
  for (const option of options) {
    const last = runs[runs.length - 1];
    if (last && last.section === option.section) last.options.push(option);
    else runs.push({ section: option.section, options: [option] });
  }
  return runs;
}

/**
 * The index of the list choice that `key` moves focus to. `current` is the
 * focused choice's index, or -1 when none has focus. Returns null when `key`
 * does not move focus.
 */
export function nextOptionIndex(key: string, current: number, count: number): number | null {
  if (count === 0) return null;
  switch (key) {
    case "ArrowDown":
      return Math.min(current + 1, count - 1);
    case "ArrowUp":
      return Math.max(current - 1, 0);
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}
