import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { ArrowUp, Check, ChevronDown, FileText, Loader2, Paperclip, Sparkles, Square, X } from "lucide-react";
import { DropdownMenu } from "../../../components/DropdownMenu";
import { pickAttachmentFiles } from "../../../lib/agentSessions";
import type { ComposerAttachment } from "./attachments";

/** Tallest the message box grows before it scrolls, in pixels. */
const MAX_INPUT_HEIGHT = 240;

/**
 * The message box, laid out like Claude Code's: a growing text area with a
 * send button, and a footer of pickers or labels below it. Enter sends and
 * Shift+Enter starts a new line. Attached files show as chips above the
 * text, and an Attach button opens a file picker when `onAttach` is set.
 * A Skills button after it calls `onSkills`, when that is set.
 */
export default function Composer({
  value,
  onChange,
  onSubmit,
  placeholder,
  disabled = false,
  canSend,
  busy = false,
  onStop,
  left,
  right,
  attachments = [],
  onAttach,
  onRemoveAttachment,
  onSkills,
  onEmptySubmit,
  focusRequest = 0,
}: {
  value: string;
  onChange: (value: string) => void;
  /** Called on Enter or the send button, only when `canSend`. */
  onSubmit: () => void;
  placeholder: string;
  /** Turns off typing, for a session that has ended. */
  disabled?: boolean;
  /** Whether a message can be sent now. The text must also be non-blank. */
  canSend: boolean;
  /** Shows a spinner on the send button while a start is in progress. */
  busy?: boolean;
  /**
   * When set, a stop button shows for a running turn. The send button
   * shows next to it only while there is a message to send.
   */
  onStop?: () => void;
  left?: ReactNode;
  right?: ReactNode;
  /** Files attached to the message, shown as chips. */
  attachments?: ComposerAttachment[];
  /** Called with the paths the user picked. Shows the Attach button. */
  onAttach?: (paths: string[]) => void;
  /** Called when the user removes a chip. Shows its remove button. */
  onRemoveAttachment?: (path: string) => void;
  /** Called when the user presses Skills. Shows the Skills button. */
  onSkills?: () => void;
  /** Called on Enter in an empty box when `canSend`, for a default action. */
  onEmptySubmit?: () => void;
  /** Each change focuses the box with the cursor at the end. 0 does nothing. */
  focusRequest?: number;
}) {
  const input = useRef<HTMLTextAreaElement>(null);
  const sendable = canSend && !busy && value.trim() !== "";

  // Grow with the text, up to MAX_INPUT_HEIGHT.
  useLayoutEffect(() => {
    const el = input.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, MAX_INPUT_HEIGHT)}px`;
  }, [value]);

  const submit = () => {
    if (sendable) onSubmit();
    else if (onEmptySubmit && canSend && !busy && value.trim() === "" && attachments.length === 0) onEmptySubmit();
  };

  useEffect(() => {
    const el = input.current;
    if (focusRequest === 0 || !el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, [focusRequest]);

  const pickFiles = async () => {
    if (!onAttach) return;
    try {
      const picked = await pickAttachmentFiles();
      if (picked.length > 0) onAttach(picked);
    } catch (e: unknown) {
      // The picker failed to open. Dropping files still works.
      console.warn("[agent-sessions] could not open the file picker", e);
    }
  };

  return (
    <div className="rounded-xl border border-border-strong/40 bg-bg-input shadow-sm focus-within:border-border-strong/80 transition-colors">
      {attachments.length > 0 && (
        <ul aria-label="Attached files" className="flex flex-wrap gap-1.5 px-3 pt-2.5">
          {attachments.map((file) => (
            <li
              key={file.path}
              title={file.path}
              className="flex items-center gap-1 max-w-[240px] pl-2 pr-1 py-0.5 rounded-md border border-border-strong/40 bg-bg-base text-[12px] text-text-base"
            >
              <FileText size={12} className="shrink-0 text-text-muted" />
              <span className="truncate">{file.name}</span>
              {onRemoveAttachment && (
                <button
                  type="button"
                  onClick={() => onRemoveAttachment(file.path)}
                  title={`Remove ${file.name}`}
                  aria-label={`Remove ${file.name}`}
                  className="flex items-center justify-center w-4 h-4 shrink-0 rounded text-text-muted hover:bg-surface-hover hover:text-text-base"
                >
                  <X size={11} />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      <div className="flex items-end gap-2 px-3.5 pt-3 pb-2">
        <textarea
          ref={input}
          value={value}
          disabled={disabled}
          rows={1}
          aria-label="Message"
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={(e) => {
            // isComposing: Enter that confirms an IME candidate is not a send.
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              submit();
            }
          }}
          placeholder={placeholder}
          className="flex-1 min-h-[24px] bg-transparent text-[14px] leading-6 text-text-base resize-none focus:outline-none placeholder:text-text-muted/70 custom-scrollbar disabled:opacity-50"
        />
        {onStop && (
          <button
            onClick={onStop}
            title="Stop this turn"
            aria-label="Stop this turn"
            className="flex items-center justify-center w-7 h-7 shrink-0 rounded-full bg-text-base text-bg-base hover:opacity-80 transition-opacity"
          >
            <Square size={11} fill="currentColor" />
          </button>
        )}
        {(!onStop || sendable) && (
          <button
            onClick={submit}
            disabled={!sendable}
            title="Send"
            aria-label="Send"
            className="flex items-center justify-center w-7 h-7 shrink-0 rounded-full bg-brand hover:bg-brand-hover text-white transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
          >
            {busy ? <Loader2 size={14} className="animate-spin" /> : <ArrowUp size={15} />}
          </button>
        )}
      </div>
      {(left || right || onAttach || onSkills) && (
        <div className="flex items-center gap-3 px-2.5 pb-2 text-[12px] text-text-muted">
          <div className="flex items-center gap-1 min-w-0">
            {onAttach && (
              <button
                type="button"
                onClick={() => void pickFiles()}
                disabled={disabled}
                title="Attach files"
                aria-label="Attach files"
                className="flex items-center justify-center w-7 h-7 shrink-0 rounded-md hover:bg-surface-hover hover:text-text-base transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
              >
                <Paperclip size={14} />
              </button>
            )}
            {onSkills && (
              <button
                type="button"
                onClick={onSkills}
                disabled={disabled}
                title="Run one of the project's skills"
                className="flex items-center gap-1.5 h-7 px-1.5 shrink-0 rounded-md hover:bg-surface-hover hover:text-text-base transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
              >
                <Sparkles size={13} />
                Skills
              </button>
            )}
            {left}
          </div>
          <div className="ml-auto flex items-center gap-1 min-w-0">{right}</div>
        </div>
      )}
    </div>
  );
}

/**
 * A footer picker: an icon, the current value and a chevron. Choosing the
 * value opens an Automatic list, the same kind the other pickers use. The
 * list opens above or below the picker and checks the current choice.
 * `iconOnly` draws just the icon, and the current value shows only in the
 * list. `align="end"` lines the list up with the picker's right edge, which
 * keeps it inside the box for pickers at the right of the footer.
 *
 * Enter, Space or Arrow Down opens the list with the current choice focused.
 * Arrow keys, Home and End move between choices. Enter or Space picks one.
 * Escape closes the list and returns focus to the picker.
 */
export function FooterSelect<T extends string>({
  label,
  icon,
  value,
  options,
  onChange,
  disabled = false,
  iconOnly = false,
  display,
  className = "",
  align = "start",
}: {
  /** Accessible name, such as "Project". Also the tooltip when `iconOnly`. */
  label: string;
  icon?: ReactNode;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
  disabled?: boolean;
  /** Show only the icon. Needs `icon`. */
  iconOnly?: boolean;
  /** The text shown for the current value, when shorter than its option
   * label. The list still shows the option labels. */
  display?: string;
  /** Extra classes, such as a text colour. */
  className?: string;
  /** The edge of the picker the list lines up with. */
  align?: "start" | "end";
}) {
  const [open, setOpen] = useState(false);
  const isOpen = open && !disabled;
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const valueId = useId();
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

  // Focus the current choice when the list opens, so arrow keys work at once.
  useEffect(() => {
    if (!isOpen || !listRef.current) return;
    const selected = listRef.current.querySelector<HTMLElement>('[aria-selected="true"]');
    (selected ?? listRef.current.querySelector<HTMLElement>('[role="option"]'))?.focus();
  }, [isOpen]);

  const close = (returnFocus: boolean) => {
    setOpen(false);
    if (returnFocus) triggerRef.current?.focus();
  };

  const pick = (next: T) => {
    close(true);
    if (next !== value) onChange(next);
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
    const items = Array.from(listRef.current?.querySelectorAll<HTMLElement>('[role="option"]') ?? []);
    const next = nextOptionIndex(e.key, items.findIndex((item) => item === e.target), items.length);
    if (next === null) return;
    e.preventDefault();
    items[next]?.focus();
  };

  return (
    <div ref={rootRef} className={`relative min-w-0 ${className}`}>
      <button
        ref={triggerRef}
        type="button"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={isOpen}
        aria-describedby={iconOnly ? undefined : valueId}
        title={iconOnly ? label : undefined}
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={onTriggerKeyDown}
        className={`flex max-w-full min-w-0 items-center gap-1.5 px-1.5 py-1 rounded-md cursor-pointer transition-colors hover:bg-surface-hover hover:text-text-base focus-visible:bg-surface-hover focus-visible:text-text-base disabled:cursor-default ${
          isOpen ? "bg-surface-hover text-text-base" : ""
        }`}
      >
        {icon}
        {!iconOnly && (
          <>
            <span id={valueId} className="truncate">
              {current}
            </span>
            <ChevronDown
              size={12}
              className={`shrink-0 transition-transform ${isOpen ? "rotate-180" : ""}`}
              aria-hidden="true"
            />
          </>
        )}
      </button>
      {isOpen && (
        <DropdownMenu
          className={`absolute ${align === "end" ? "right-0" : "left-0"} z-50 min-w-44 max-w-72 max-h-72 overflow-y-auto py-1 rounded-md bg-bg-input border border-border-strong/40 shadow-lg custom-scrollbar`}
        >
          <div ref={listRef} role="listbox" aria-label={label} onKeyDown={onListKeyDown} className="flex flex-col">
            {options.map((o) => {
              const selected = o.value === value;
              return (
                <button
                  key={o.value}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  tabIndex={-1}
                  title={o.label}
                  onClick={() => pick(o.value)}
                  className={`flex w-full items-center gap-2 px-3 py-1.5 text-left text-[12px] transition-colors focus:outline-none ${
                    selected
                      ? "text-text-base bg-bg-sidebar"
                      : "text-text-muted hover:bg-bg-sidebar hover:text-text-base focus:bg-bg-sidebar focus:text-text-base"
                  }`}
                >
                  <Check
                    size={11}
                    className={`shrink-0 ${selected ? "opacity-100 text-brand" : "opacity-0"}`}
                    aria-hidden="true"
                  />
                  <span className="truncate">{o.label}</span>
                </button>
              );
            })}
          </div>
        </DropdownMenu>
      )}
    </div>
  );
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

/** A fixed footer value, for a session whose project and agent are set. */
export function FooterLabel({ icon, children }: { icon?: ReactNode; children: ReactNode }) {
  return (
    <span className="flex items-center gap-1.5 px-1.5 py-1 min-w-0">
      {icon}
      <span className="truncate">{children}</span>
    </span>
  );
}

/**
 * The highlight over a drop zone while files are dragged over it. Place
 * it inside a `relative` container.
 */
export function DropOverlay({ active }: { active: boolean }) {
  if (!active) return null;
  return (
    <div className="pointer-events-none absolute inset-2 z-10 flex items-center justify-center rounded-xl border-2 border-dashed border-brand bg-brand/10">
      <p className="flex items-center gap-2 rounded-md bg-bg-base px-3 py-1.5 text-[13px] text-text-base shadow-sm">
        <Paperclip size={14} />
        Drop files to attach them
      </p>
    </div>
  );
}
