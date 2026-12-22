import { useEffect, useRef } from "react";
import { SESSION_TITLE_MAX } from "../../../lib/agentSessions";

/**
 * A text box for renaming a session, shown in place of its title. It opens
 * with the current title selected. Enter or leaving the box saves, and
 * Escape cancels. An empty or unchanged name saves nothing, so it cancels.
 * Unchanged means the same as when the box opened: a model can name the
 * session while the box is open, and leaving the box must not undo that.
 *
 * `onSave` gets the trimmed name. `onDone` runs once the box should close,
 * whether or not anything was saved.
 */
export default function SessionTitleInput({ title, className = "", onSave, onDone }: {
  /** The current title, or null for a session with none yet. */
  title: string | null;
  className?: string;
  onSave: (title: string) => void;
  onDone: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const opened = useRef(title);
  // Enter saves, then the box unmounts and blurs. This stops a second save.
  const finished = useRef(false);

  useEffect(() => {
    input.current?.select();
  }, []);

  const finish = (save: boolean) => {
    if (finished.current) return;
    finished.current = true;
    const next = input.current?.value.trim() ?? "";
    if (save && next !== "" && next !== opened.current) onSave(next);
    onDone();
  };

  return (
    <input
      ref={input}
      aria-label="Session name"
      defaultValue={title ?? ""}
      maxLength={SESSION_TITLE_MAX}
      autoFocus
      onBlur={() => finish(true)}
      onKeyDown={(event) => {
        // Keys typed here must not reach the row's or page's shortcuts.
        event.stopPropagation();
        if (event.key === "Enter") {
          event.preventDefault();
          finish(true);
        } else if (event.key === "Escape") {
          event.preventDefault();
          finish(false);
        }
      }}
      className={`w-full min-w-0 rounded border border-border-strong/40 bg-bg-input px-1.5 py-0.5 text-[13px] font-medium text-text-base outline-none focus:border-border-strong/80 ${className}`}
    />
  );
}
