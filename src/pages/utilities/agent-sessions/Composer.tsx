import { useLayoutEffect, useRef, type ReactNode } from "react";
import { ArrowUp, ChevronDown, FileText, Loader2, Paperclip, Square, X } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import type { ComposerAttachment } from "./attachments";

/** Tallest the message box grows before it scrolls, in pixels. */
const MAX_INPUT_HEIGHT = 240;

/**
 * The message box, laid out like Claude Code's: a growing text area with a
 * send button, and a footer of pickers or labels below it. Enter sends and
 * Shift+Enter starts a new line. Attached files show as chips above the
 * text, and an Attach button opens a file picker when `onAttach` is set.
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
  /** When set, a stop button replaces the send button, for a running turn. */
  onStop?: () => void;
  left?: ReactNode;
  right?: ReactNode;
  /** Files attached to the message, shown as chips. */
  attachments?: ComposerAttachment[];
  /** Called with the paths the user picked. Shows the Attach button. */
  onAttach?: (paths: string[]) => void;
  /** Called when the user removes a chip. Shows its remove button. */
  onRemoveAttachment?: (path: string) => void;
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
  };

  const pickFiles = async () => {
    if (!onAttach) return;
    try {
      const picked = await open({ multiple: true, directory: false, title: "Attach files" });
      if (picked && picked.length > 0) onAttach(picked);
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
        {onStop ? (
          <button
            onClick={onStop}
            title="Stop this turn"
            aria-label="Stop this turn"
            className="flex items-center justify-center w-7 h-7 shrink-0 rounded-full bg-text-base text-bg-base hover:opacity-80 transition-opacity"
          >
            <Square size={11} fill="currentColor" />
          </button>
        ) : (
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
      {(left || right || onAttach) && (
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
            {left}
          </div>
          <div className="ml-auto flex items-center gap-1 min-w-0">{right}</div>
        </div>
      )}
    </div>
  );
}

/**
 * A footer picker: an icon, the current value and a chevron. The value is
 * drawn as text, with a transparent select laid over the whole control. A
 * plain select takes the width of its longest option; this one takes the
 * width of the value it shows. `iconOnly` draws just the icon, and the
 * current value shows only in the menu.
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
   * label. The menu still shows the option labels. */
  display?: string;
  /** Extra classes, such as a text colour. */
  className?: string;
}) {
  const current = display ?? options.find((o) => o.value === value)?.label ?? value;
  return (
    <label
      title={iconOnly ? label : undefined}
      className={`relative flex items-center gap-1.5 px-1.5 py-1 rounded-md hover:bg-surface-hover hover:text-text-base focus-within:bg-surface-hover focus-within:text-text-base transition-colors min-w-0 ${className}`}
    >
      {icon}
      {!iconOnly && (
        <>
          <span className="truncate" aria-hidden="true">
            {current}
          </span>
          <ChevronDown size={12} className="shrink-0" aria-hidden="true" />
        </>
      )}
      <select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(e) => {
          const picked = options.find((o) => o.value === e.target.value);
          if (picked) onChange(picked.value);
        }}
        className="absolute inset-0 w-full h-full opacity-0 appearance-none cursor-pointer disabled:cursor-default"
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </label>
  );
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
