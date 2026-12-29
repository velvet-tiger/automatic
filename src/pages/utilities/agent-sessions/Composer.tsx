import { useLayoutEffect, useRef, type ReactNode } from "react";
import { AlertCircle, ArrowUp, Loader2, Mic, Paperclip, Pause, Sparkles, Square, X } from "lucide-react";
import { pickAttachmentFiles } from "../../../lib/agentSessions";
import { useUi2 } from "../../../lib/ui2";
import AttachmentImage from "./AttachmentImage";
import type { ComposerAttachment } from "./attachments";

/** Tallest the message box grows before it scrolls, in pixels. */
const MAX_INPUT_HEIGHT = 240;

/**
 * The message box, laid out like Claude Code's: a growing text area with a
 * send button, and a footer of pickers or labels below it. Enter sends and
 * Shift+Enter starts a new line. Attached files show as chips above the
 * text, images with a preview, and an Attach button opens a file picker when `onAttach` is set.
 * A Skills button after it calls `onSkills`, when that is set. A microphone
 * button after that calls `onDictate`, when that is set. While `dictating`,
 * Escape and sending also call it, to stop dictation. UI 2.0 puts the send
 * and stop buttons at the end of the footer.
 *
 * The footer is a size container named `composer`. As it narrows, its controls
 * hide text in steps and keep their icons, so they stay on one line.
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
  onPause,
  left,
  right,
  attachments = [],
  onAttach,
  onRemoveAttachment,
  onSkills,
  onDictate,
  dictating = false,
  dictationNotice = null,
  onDismissDictationNotice,
}: {
  value: string;
  onChange: (value: string) => void;
  /** Called on Enter or the send button, only when `canSend`. */
  onSubmit: () => void;
  placeholder: string;
  /** Turns off typing, for a session that has ended. */
  disabled?: boolean;
  /** Whether a message can be sent now. It also needs non-blank text or a file. */
  canSend: boolean;
  /** Shows a spinner on the send button while a start is in progress. */
  busy?: boolean;
  /**
   * When set, a stop button shows for a running turn. The send button
   * shows next to it only while there is a message to send.
   */
  onStop?: () => void;
  /** When set, a pause button shows before the stop button. */
  onPause?: () => void;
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
  /** Starts or stops dictation. Shows the microphone button. */
  onDictate?: () => void;
  /** Whether dictation is on. Shows the button pressed. */
  dictating?: boolean;
  /** Why dictation failed, shown under the text. */
  dictationNotice?: string | null;
  /** Called when the user closes the dictation notice. */
  onDismissDictationNotice?: () => void;
}) {
  const ui2 = useUi2();
  const input = useRef<HTMLTextAreaElement>(null);
  // Attached files alone make a message.
  const sendable = canSend && !busy && (value.trim() !== "" || attachments.length > 0);

  // Grow with the text, up to MAX_INPUT_HEIGHT.
  useLayoutEffect(() => {
    const el = input.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, MAX_INPUT_HEIGHT)}px`;
  }, [value]);

  const stopDictating = () => {
    if (dictating) onDictate?.();
  };

  const submit = () => {
    if (!sendable) return;
    stopDictating();
    onSubmit();
  };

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

  const hasFooter = Boolean(left || right || onAttach || onSkills || onDictate);
  const sendInFooter = ui2 && hasFooter;
  const sendButtons = (
    <>
      {onPause && (
        <button
          type="button"
          onClick={onPause}
          title="Pause: the agent finishes its step, then waits"
          aria-label="Pause this session"
          className="flex items-center justify-center w-7 h-7 shrink-0 rounded-full border border-border-strong/60 text-text-base hover:bg-surface-hover transition-colors"
        >
          <Pause size={12} fill="currentColor" />
        </button>
      )}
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
    </>
  );

  return (
    <div className="rounded-xl border border-border-strong/40 bg-bg-input shadow-sm focus-within:border-border-strong/80 transition-colors ui2:rounded-[14px] ui2:shadow-lg ui2:shadow-black/10">
      {attachments.length > 0 && (
        <ul aria-label="Attached files" className="flex flex-wrap gap-1.5 px-3 pt-2.5">
          {attachments.map((file) => (
            <li
              key={file.path}
              title={file.path}
              className="flex items-center gap-1 max-w-[240px] pl-2 pr-1 py-0.5 rounded-md border border-border-strong/40 bg-bg-base text-[12px] text-text-base"
            >
              <AttachmentImage
                name={file.name}
                path={file.path}
                className="w-12 h-12 my-0.5 shrink-0 rounded object-cover"
              />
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
            } else if (e.key === "Escape" && dictating && onDictate) {
              e.preventDefault();
              onDictate();
            }
          }}
          placeholder={placeholder}
          className="flex-1 min-h-[24px] bg-transparent text-[14px] leading-6 text-text-base resize-none focus:outline-none placeholder:text-text-muted/70 custom-scrollbar disabled:opacity-50"
        />
        {!sendInFooter && sendButtons}
      </div>
      {dictationNotice && (
        <div role="alert" className="flex items-start gap-1.5 mx-3.5 mb-1.5 text-[12px] text-danger">
          <AlertCircle size={13} className="mt-0.5 shrink-0" />
          <span className="flex-1 break-words">{dictationNotice}</span>
          {onDismissDictationNotice && (
            <button
              type="button"
              onClick={onDismissDictationNotice}
              title="Close"
              aria-label="Close dictation message"
              className="flex items-center justify-center w-4 h-4 shrink-0 rounded hover:bg-surface-hover"
            >
              <X size={11} />
            </button>
          )}
        </div>
      )}
      {hasFooter && (
        <div className="@container/composer flex items-center gap-1 px-2.5 pb-2 text-[12px] text-text-muted">
          {/* `contents` puts every control in one row, so only those that can truncate shrink. */}
          <div className="contents">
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
                aria-label="Skills"
                className="flex items-center gap-1.5 h-7 px-1.5 shrink-0 rounded-md hover:bg-surface-hover hover:text-text-base transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
              >
                <Sparkles size={13} />
                <span className="@max-[560px]/composer:hidden">Skills</span>
              </button>
            )}
            {onDictate && (
              <button
                type="button"
                onClick={onDictate}
                disabled={disabled}
                aria-pressed={dictating}
                title={dictating ? "Stop dictation" : "Dictate a message"}
                aria-label={dictating ? "Stop dictation" : "Dictate a message"}
                className={`flex items-center justify-center w-7 h-7 shrink-0 rounded-md transition-colors disabled:opacity-40 disabled:cursor-not-allowed ${
                  dictating
                    ? "bg-danger/15 text-danger hover:bg-danger/25"
                    : "hover:bg-surface-hover hover:text-text-base"
                }`}
              >
                <Mic size={14} className={dictating ? "animate-pulse" : undefined} />
              </button>
            )}
            {left}
          </div>
          <div aria-hidden="true" className="ml-auto" />
          <div className="contents">{right}</div>
          {sendInFooter && <div className="ml-1 flex shrink-0 items-center gap-1.5">{sendButtons}</div>}
        </div>
      )}
    </div>
  );
}

/** A fixed footer value, for a session whose project and agent are set. Hidden when the message box is narrow. */
export function FooterLabel({ icon, title, children }: { icon?: ReactNode; title?: string; children: ReactNode }) {
  return (
    <span title={title} className="flex items-center gap-1.5 px-1.5 py-1 min-w-0 @max-[560px]/composer:hidden">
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
